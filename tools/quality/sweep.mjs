import fs from 'node:fs';
import {execFileSync,spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {draft} from './agent.mjs';
import {noteDraft,noteResult} from './routing.mjs';
import {mutate} from './mutation.mjs';
import {uncovered} from './coverage.mjs';

const [action='status',count='1',prefix='']=process.argv.slice(2);
if(!['status','prepare','fuzz','mutate','retry','round'].includes(action)||!Number.isSafeInteger(+count)||+count<1)
  throw Error('sweep.mjs status|prepare|fuzz|mutate|retry|round [file count] [path prefix]');
const out='debug_runs/quality/sweep';
fs.mkdirSync(out,{recursive:true});
const read=p=>fs.readFileSync(p,'utf8');
const targets=JSON.parse(read('tools/quality/targets.json'));
const coverage=process.env.QUALITY_COVERAGE?uncovered(JSON.parse(read(process.env.QUALITY_COVERAGE))):new Map();
const hash=s=>createHash('sha256').update(s).digest('hex');
const files=execFileSync('git',['ls-files','--cached','--others','--exclude-standard','-z','*.rs',':!docs/archive/**'],{encoding:'utf8'})
  .split('\0').filter(f=>f&&fs.existsSync(f));
const inventory=files.map(file=>{
  const target=targets[file];
  const dir=out+'/'+hash(file).slice(0,20);
  const key=hash(read(file)+JSON.stringify(target)+(target?.probe?read('tools/quality/roles.rs')+read('tools/quality/round.mjs'):target?read(target.harness):''));
  const old=fs.existsSync(dir+'/result.json')?JSON.parse(read(dir+'/result.json')):{};
  const eligible=/^(src|crates\/[^/]+\/src|experiments\/[^/]+\/src)\//.test(file);
  const state=old.key===key?old:{file,key,fuzz:target?'pending':eligible?'missing':'outside-scope',mutation:eligible?'pending':'outside-scope',
    ...(old.repair?{repair:old.repair}:{})};
  if(coverage.has(file)){
    const next=coverage.get(file);
    if(JSON.stringify(next)!==JSON.stringify(state.coverage)) delete state.prepared;
    state.coverage=next;
  }
  return {file,target,dir,state};
});
for(const file of Object.keys(targets)) if(!files.includes(file)) throw Error('Missing target '+file);
function save({dir,state}){
  fs.writeFileSync(dir+'/result.tmp',JSON.stringify(state,null,2));
  fs.renameSync(dir+'/result.tmp',dir+'/result.json');
}
function fuzz(target,dir) {
  const args=target.probe?['node','tools/quality/round.mjs']:
    ['cargo','test','-p',target.package,target.filter,'--','--nocapture'];
  const r=spawnSync(args[0],args.slice(1),{encoding:'utf8',maxBuffer:16<<20});
  if(r.error) throw r.error;
  const log=r.stdout+r.stderr;
  fs.writeFileSync(dir+'/fuzz.log',log);
  if(r.status!==0) throw Error(log.slice(-6000)||'Harness process failed');
  if(!/\b[1-9]\d* passed/.test(log)) throw Error('No passing test matched the registered filter.\n'+log.slice(-2000));
  if(target.probe) return JSON.parse(read('debug_runs/quality/round.json')).score;
}
async function prepare({file,dir,state,target}){
  state.prepared=await draft(file,state,dir,harnessFor(target));
  if(state.prepared!=='prompt') noteDraft(state);
  if(state.prepared==='cases') state.cases=JSON.parse(read(dir+'/cases.json'));
  else delete state.cases;
}
const harnessFor=t=>t?.probe?read('tools/quality/roles.rs'):t?read(t.harness):'';
const queue=inventory.filter(({file,state:s})=>file.startsWith(prefix)&&({
  status:false,round:!!targets[file],
  prepare:(!s.prepared||(process.env.QUALITY_MODEL&&s.prepared==='prompt'))&&
    (s.fuzz!=='pass'||s.mutation==='failed'||s.coverage?.uncovered.length)&&s.mutation!=='outside-scope',
  fuzz:s.fuzz==='pending',mutate:s.mutation==='pending',
  retry:['failed','error','empty'].includes(s.mutation)||['failed','error'].includes(s.fuzz)
})[action]).sort((a,b)=>!!a.state.prepared-!!b.state.prepared||(b.state.coverage?.uncovered.length??0)-(a.state.coverage?.uncovered.length??0))
  .slice(0,action==='round'?Infinity:+count);
for(const row of queue){
  const {file,dir,state:s,target}=row;
  fs.mkdirSync(dir,{recursive:true});
  console.log(action,file,dir);
  try {
    if(action==='retry'){
      if(s.fuzz!=='pass'&&target) s.fuzz='pending';
      if(s.mutation!=='pass'&&s.mutation!=='outside-scope') s.mutation='pending';
      delete s.prepared;
    } else if(action==='prepare'){
      await prepare(row);
    } else if(action==='fuzz'||action==='round'){
      s.probeScore=fuzz(target,dir);
      s.fuzz='pass';
      noteResult(s,'fuzz',true);
      delete s.fuzzError;
    } else {
      const pkg=file.startsWith('src/')?'proc_A_dine01':file.split('/')[1];
      const result=mutate(['--package',pkg,'--file',file]);
      s.result=result;
      delete s.mutationError;
      s.mutation=result.score===null?'empty':result.score>=result.threshold?'pass':'failed';
      noteResult(s,'mutation',s.mutation==='pass');
      if(s.mutation!=='pass'){
        delete s.prepared;
        process.exitCode=1;
      }
    }
  } catch(e){
    if(action==='mutate'){
      s.mutation='error';
      s.mutationError=String(e);
      noteResult(s,'mutation',false);
    }
    if(action==='fuzz'||action==='round'){
      s.fuzz='error';
      s.fuzzError=String(e);
      noteResult(s,'fuzz',false);
      delete s.probeScore;
    }
    delete s.prepared;
    console.error(String(e));
    process.exitCode=1;
    save(row);
    if(action!=='prepare'){
      await prepare(row);
      save(row);
    }
    break;
  }
  save(row);
}
const rows=inventory.map(({state,dir})=>({...state,dir}));
fs.writeFileSync(out+'/index.json',JSON.stringify(rows,null,2));
const summary={};
for(const field of ['fuzz','mutation']) {
  summary[field]=Object.fromEntries(Object.entries(Object.groupBy(rows,r=>r[field])).map(([k,v])=>[k,v.length]));
  console.log(field,summary[field]);
}
summary.prepared=rows.filter(r=>r.prepared).length;
summary.attention=rows.filter(r=>r.fuzz==='error'||['failed','empty','error'].includes(r.mutation)).map(r=>r.file);
summary.caseReviews=rows.filter(r=>r.cases?.review).map(r=>r.file);
summary.probes=rows.filter(r=>r.probeScore!=null).map(r=>({file:r.file,score:r.probeScore}));
console.log('Prepared requests',summary.prepared,'files needing review',summary.attention.length,'case mismatches',summary.caseReviews.length,'probes',summary.probes);
fs.writeFileSync(out+'/summary.json',JSON.stringify(summary,null,2));
