import fs from 'node:fs';
import {execFileSync,spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {draft} from './agent.mjs';
import {noteDraft,noteResult} from './routing.mjs';
import {mutate,studioLeafSnapshotMatches} from './mutation.mjs';
import {uncovered} from './coverage.mjs';
import {compareMutation,mutationLane,mutationPlan} from './mutation_queue.mjs';
import {harnessCommand,verifyHarness} from './harness.mjs';

const [action='status',count='1',prefix='']=process.argv.slice(2);
if(!['status','plan-mutation','prepare','fuzz','mutate','retry','recheck-mutation','round'].includes(action)||!Number.isSafeInteger(+count)||+count<1)
  throw Error('sweep.mjs status|plan-mutation|prepare|fuzz|mutate|retry|recheck-mutation|round [file count] [path prefix]');
if(action==='recheck-mutation'&&!prefix) throw Error('Explicit path prefix required to recheck measured mutations.');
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
  if(state.result?.scopeMode==='isolated-studio-leaf' &&
      !studioLeafSnapshotMatches(process.cwd(),state.result.artifactDir)) {
    state.previousMutation=state.result;
    delete state.result;
    delete state.prepared;
    state.mutation='pending';
  }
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
  const args=harnessCommand(target);
  const start=performance.now();
  const r=spawnSync(args[0],args.slice(1),{encoding:'utf8',maxBuffer:16<<20});
  if(r.error) throw r.error;
  const log=r.stdout+r.stderr;
  fs.writeFileSync(dir+'/fuzz.log',log);
  if(r.status!==0) throw Error(log.slice(-6000)||'Harness process failed');
  verifyHarness(target,r.stdout,r.stderr);
  fs.writeFileSync(dir+'/fuzz-timing.json',JSON.stringify({command:args,elapsedSeconds:(performance.now()-start)/1000},null,2));
  if(target.probe) return JSON.parse(read('debug_runs/quality/round.json')).score;
}
async function prepare({file,dir,state,target}){
  // Historical checkpoint coverage is not evidence for this preparation.
  const feedback={...state};
  if(!coverage.has(file)) delete feedback.coverage;
  state.prepared=await draft(file,feedback,dir,harnessFor(target));
  if(state.prepared!=='prompt') noteDraft(state);
  if(state.prepared==='cases') state.cases=JSON.parse(read(dir+'/cases.json'));
  else delete state.cases;
}
const harnessFor=t=>t?.probe?read('tools/quality/roles.rs'):t?read(t.harness):'';
const plan=mutationPlan(inventory.map(r=>r.state),prefix);
if(action==='mutate' && plan.pending>0 && !plan.pilotMeasured && (+count!==1 || mutationLane(plan.queue[0])!==0))
  throw Error('Run one Studio package mutation pilot and review its evidence before expanding scope.');
const queue=inventory.filter(({file,state:s})=>file.startsWith(prefix)&&({
  status:false,'plan-mutation':false,round:!!targets[file],
  prepare:(!s.prepared||(process.env.QUALITY_MODEL&&s.prepared==='prompt'))&&
    (s.fuzz!=='pass'||s.mutation==='failed'||coverage.get(file)?.uncovered.length)&&s.mutation!=='outside-scope',
  fuzz:s.fuzz==='pending',mutate:s.mutation==='pending',
  'recheck-mutation':['pass','failed','empty','error'].includes(s.mutation),
  retry:['failed','error','empty'].includes(s.mutation)||['failed','error'].includes(s.fuzz)
})[action]).sort((a,b)=>action==='mutate'?compareMutation(a.state,b.state):!!a.state.prepared-!!b.state.prepared||
  (coverage.get(b.file)?.uncovered.length??0)-(coverage.get(a.file)?.uncovered.length??0)||
  (a.file<b.file?-1:a.file>b.file?1:0))
  .slice(0,action==='round'?Infinity:+count);
if(action==='mutate'&&queue.length) {
  // Missing tooling is a run-level blocker, not a failed source checkpoint.
  const installed=spawnSync('cargo',['mutants','--version'],{encoding:'utf8'});
  if(installed.status!==0) throw Error('cargo-mutants unavailable; install it before advancing the mutation queue.');
}
for(const row of queue){
  const {file,dir,state:s,target}=row;
  fs.mkdirSync(dir,{recursive:true});
  console.log(action,file,dir);
  try {
    if(action==='recheck-mutation'){
      if(s.result) s.previousMutation=s.result;
      delete s.result;
      s.mutation='pending';
      delete s.mutationError;
      delete s.prepared;
    } else if(action==='retry'){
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
const currentPlan=mutationPlan(rows,prefix);
fs.writeFileSync(out+'/mutation-plan.json',JSON.stringify(currentPlan,null,2));
if(action==='plan-mutation') console.log(JSON.stringify({...currentPlan,queue:currentPlan.queue.slice(0,+count)},null,2));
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
