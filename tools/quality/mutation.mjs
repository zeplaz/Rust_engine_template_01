import {execFileSync,spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const out='debug_runs/quality';
fs.mkdirSync(out,{recursive:true});
export function mutate(scope) {
  const dir=fs.mkdtempSync(path.resolve(out,'mutation-'));
  const result=spawnSync('cargo',['mutants',...scope,'--output',dir,'--jobs','1'],{stdio:'inherit'});
  if(result.error) throw result.error;
  if(![0,2].includes(result.status)) throw Error('Mutation infrastructure, baseline or timeout failure: '+result.status);
  return scoreOutput(path.join(dir,'mutants.out'));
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
