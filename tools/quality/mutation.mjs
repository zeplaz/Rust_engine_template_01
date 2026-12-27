import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {createHash} from 'node:crypto';

const out='debug_runs/quality';
fs.mkdirSync(out,{recursive:true});

// This Bevy-free leaf has no workspace dependencies; preserve its entire source,
// integration tests, lock and shared limits fixture in a separate scratch workspace.
// Never run mutations in-place on the canonical engine tree.
function studioLeafFiles(root) {
  const files=['crates/studio_package/Cargo.toml','Cargo.lock','.cargo/config.toml',
    'assets/configs/buildings/studio_package_limits_v1.json'];
  for(const sub of ['src','tests']) {
    const base=path.join(root,'crates/studio_package',sub);
    for(const entry of fs.readdirSync(base,{recursive:true,withFileTypes:true})) {
      if(entry.isFile()) files.push(path.relative(root,path.join(entry.parentPath,entry.name)).replaceAll('\\','/'));
      else if(!entry.isDirectory()) throw Error('Unexpected non-file in Studio leaf snapshot');
    }
  }
  return files.sort();
}

function studioLeafHashes(root) {
  return Object.fromEntries(studioLeafFiles(root).map(file=>[file,createHash('sha256').update(fs.readFileSync(path.join(root,file))).digest('hex')]));
}

export function studioLeafSnapshot(root,dir) {
  const leaf=path.join(dir,'source');
  fs.mkdirSync(leaf,{recursive:true});
  const hashes={};
  for(const file of studioLeafFiles(root)) {
    const bytes=fs.readFileSync(path.join(root,file));
    const dest=path.join(leaf,file);
    fs.mkdirSync(path.dirname(dest),{recursive:true});
    fs.writeFileSync(dest,bytes);
    hashes[file]=createHash('sha256').update(bytes).digest('hex');
  }
  fs.writeFileSync(path.join(leaf,'Cargo.toml'),studioLeafManifest(root));
  fs.writeFileSync(path.join(dir,'source-hashes.json'),JSON.stringify(hashes,null,2));
  return leaf;
}

function studioLeafManifest(root) {
  const workspace=fs.readFileSync(path.join(root,'Cargo.toml'),'utf8');
  const lines=workspace.split(/\r?\n/);
  const header=lines.indexOf('[profile.dev.package."*"]');
  if(header<0) throw Error('Workspace dependency build profile changed; review leaf snapshot');
  const nextHeader=lines.findIndex((line,index)=>index>header&&line.startsWith('['));
  const profile=lines.slice(header,nextHeader<0?lines.length:nextHeader).join('\n');
  // Keep the same resolution and dependency build profile, without unrelated Bevy members.
  return '[workspace]\nmembers = ["crates/studio_package"]\nresolver = "2"\n\n'+profile+'\n';
}

// Compare the exact inputs of the measured leaf, including all integration tests.
// A missing artifact cannot certify the current source.
export function studioLeafSnapshotMatches(root,dir) {
  try {
    const old=JSON.parse(fs.readFileSync(path.join(dir,'source-hashes.json'),'utf8'));
    return JSON.stringify(old)===JSON.stringify(studioLeafHashes(root)) &&
      fs.readFileSync(path.join(dir,'source/Cargo.toml'),'utf8')===studioLeafManifest(root);
  } catch { return false; }
}

export function mutate(scope) {
  const start=performance.now();
  const dir=fs.mkdtempSync(path.resolve(out,'mutation-'));
  const leaf=scope[0]==='--package'&&scope[1]==='studio_package'&&scope[2]==='--file'
    &&scope[3]?.startsWith('crates/studio_package/src/');
  const source=leaf?studioLeafSnapshot(process.cwd(),dir):process.cwd();
  const args=['mutants',...scope,'--output',dir,'--jobs','1','--no-shuffle',
    ...(leaf?['--test-package','studio_package']:[])];
  const result=spawnSync('cargo',args,{stdio:'inherit',cwd:source});
  if(result.error) throw result.error;
  if(![0,2].includes(result.status)) throw Error('Mutation infrastructure, baseline or timeout failure: '+result.status);
  return {...scoreOutput(path.join(dir,'mutants.out')),
    elapsedSeconds:(performance.now()-start)/1000,
    artifactDir:path.relative(process.cwd(),dir).replaceAll('\\','/'),scope,
    scopeMode:leaf?'isolated-studio-leaf':'workspace'};
}

export function scoreOutput(dir) {
  const lines=name=>fs.readFileSync(path.join(dir,name+'.txt'),'utf8').split(/\r?\n/).filter(Boolean);
  if(lines('timeout').length) throw Error('Incomplete mutation run with timeouts');
  const killed=lines('caught'), survivors=lines('missed'), invalid=lines('unviable');
  const total=killed.length+survivors.length;
  const score=total?100*killed.length/total:null;
  const threshold=process.env.QUALITY_INTEGRITY==='1'?90:80;

  return {killed,survivors,invalid,score,threshold};
}
