import fs from 'node:fs';
import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';
import {introducedNear,allNear,indexOf,closest,checkExceptions} from './near.mjs';

const fixed = new Set('if else let mut match for while in loop return break continue true false as ref move self Self Some None Ok Err await async unsafe'.split(' '));
export function functionsOf(source,file) {
  const tokens = [...source.matchAll(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|r(#{0,16})"[\s\S]*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|[A-Za-z_]\w*|\d[\w.]*|::|=>|->|&&|\|\||\S/g)]
    .filter(m=>!m[0].startsWith('//')&&!m[0].startsWith('/*'));
  const rows=[], tests=source.indexOf('#[cfg(test)]');
  const testFile=/(^|\/)(tests?|benches)(\/|\.rs$)|_tests?\.rs$/.test(file);
  for(let i=0;i<tokens.length;i++){
    if(tokens[i][0]!=='fn' || !/^\w/.test(tokens[i+1]?.[0]??'')) continue;
    let start=i+2;
    while(start<tokens.length && !['{',';'].includes(tokens[start][0])) start++;
    if(tokens[start]?.[0]!=='{') continue;
    const ids=new Map(), body=[];
    let depth=1;
    for(let j=start+1;j<tokens.length;j++){
      let t=tokens[j][0];
      if(t==='{') depth++;
      if(t==='}' && --depth===0) break;
      if(/^[a-z_]\w*$/.test(t) && !fixed.has(t) && !['.', '::'].includes(tokens[j-1][0])){
        if(!ids.has(t)) ids.set(t,ids.size);
        t='$'+ids.get(t);
      }
      body.push(t);
    }
    if(depth===0) rows.push({file,name:tokens[i+1][0],line:source.slice(0,tokens[i].index).split('\n').length,
      size:body.length,body,test:testFile||(tests>=0&&tokens[i].index>tests),key:createHash('sha256').update(body.join(' ')).digest('hex')});
  }
  return rows;
}
const brief=({file,name,line,size})=>({file,name,line,size});
const place=r=>r.file+':'+r.line+' '+r.name;
const percent=s=>Math.floor(s*100)+'%';
const git=(...args)=>execFileSync('git',args,{encoding:'utf8',maxBuffer:64<<20});
const files=s=>s.split('\0').filter(Boolean);
export function introduced(before,after){
  const counts=new Map();
  for(const r of before) counts.set(r.key,(counts.get(r.key)??0)+1);
  const groups=Map.groupBy(after,r=>r.key);
  return [...groups.values()].filter(g=>g[0].size>=100 && g.length>Math.max(1,counts.get(g[0].key)??0));
}
if(import.meta.url===pathToFileURL(process.argv[1]).href){
  const paths=['*.rs',':!docs/archive/**'];
  const full=process.argv[2]==='all';
  const base=process.env.QUALITY_BASE||'HEAD';
  const changed=new Set(files(git('diff','--no-renames','--name-only','-z',base,'--',...paths)));
  const tracked=files(git('ls-files','-z','--',...paths));
  const extra=files(git('ls-files','--others','--exclude-standard','-z','--',...paths));
  const current=[], prior=[];
  for(const file of [...tracked,...extra]){
    if(!fs.existsSync(file)) continue;
    const rows=functionsOf(fs.readFileSync(file,'utf8'),file);
    current.push(...rows);
    if(!changed.has(file)&&!extra.includes(file)) prior.push(...rows);
  }
  if(process.argv[2]==='find'){
    const term=new RegExp(process.argv[3]||'.','i');
    for(const r of current) if(term.test(r.name)) console.log(r.file+':'+r.line,r.name);
  } else if(process.argv[2]==='similar'){
    // Path of a draft .rs file, or - for stdin.
    const drafts=functionsOf(fs.readFileSync(process.argv[3]==='-'?0:process.argv[3],'utf8'),'draft');
    if(!drafts.length) throw Error('No Rust function with a body in the draft');
    const index=indexOf(current.filter(r=>!r.test));
    for(const d of drafts){
      const best=closest(d,index,0.3).slice(0,5);
      console.log(d.name,best.length?'':'has no similar function');
      for(const m of best) console.log('  '+percent(m.score),place(m.other));
    }
  } else {
    const original=new Set(files(git('ls-tree','-r','--name-only','-z',base)));
    if(!full) for(const file of changed) if(original.has(file)) prior.push(...functionsOf(git('show',base+':'+file),file));
    const groups=introduced(full?[]:prior,current).sort((a,b)=>b[0].size*(b.length-1)-a[0].size*(a.length-1));
    const near=full?allNear(current):introducedNear(prior,current,checkExceptions(JSON.parse(fs.readFileSync('tools/quality/clone_exceptions.json','utf8'))));
    fs.mkdirSync('debug_runs/quality',{recursive:true});
    fs.writeFileSync('debug_runs/quality/'+(full?'inventory':'clones')+'.json',JSON.stringify({base,groups:groups.map(g=>g.map(brief)),
      near:near.map(m=>({score:+m.score.toFixed(3),...(full?{}:{block:m.block}),a:brief(m.row),b:brief(m.other)}))},null,2));
    console.log(current.length,'Rust functions,',groups.length,full?'existing duplicate groups':'new duplicate groups');
    for(const g of groups.slice(0,10)) console.log(g.map(place).join(' ~ '));
    const blocked=near.filter(m=>m.block);
    console.log(near.length,full?'existing near copies':`new near copies, ${blocked.length} blocking`);
    for(const m of near.slice(0,full?10:30)) console.log(m.block?'BLOCK':full?'':'warn',percent(m.score),place(m.row),'~',place(m.other));
    if(blocked.length) console.log('Reuse the existing function, or record a deliberate pair with its reason in tools/quality/clone_exceptions.json.');
    if(!full && (groups.length||blocked.length)) process.exitCode=1;
  }
}
