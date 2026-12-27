// PQI is an evidence index, not an inferred coverage percentage.
import fs from 'node:fs';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {uncovered,reportedSummaries} from './coverage.mjs';

const pct=(n,d)=>d?100*n/d:null;
const tally=(rows,key)=>Object.fromEntries(Object.entries(Object.groupBy(rows,r=>r[key])).map(([k,v])=>[k,v.length]));

export function buildPqi({rows, regions=null, summaries=null, rust=null, python=null, probe=null}) {
  const eligible=rows.filter(r=>r.fuzz!=='outside-scope');
  const registered=eligible.filter(r=>r.fuzz!=='missing');
  const passed=registered.filter(r=>r.fuzz==='pass');
  const mutationEligible=rows.filter(r=>r.mutation!=='outside-scope');
  // Only completed, viable checkpoint results qualify. Failed scores are valid evidence; errors/timeouts are not.
  const measured=mutationEligible.filter(r=>['pass','failed'].includes(r.mutation)&&Array.isArray(r.result?.killed)&&Array.isArray(r.result?.survivors)&&(r.result.killed.length+r.result.survivors.length)>0);
  const sum=(key)=>measured.reduce((n,r)=>n+(r.result[key]?.length??0),0);
  const caught=sum('killed'), missed=sum('survivors');
  const coverageRows=regions?eligible.map(r=>regions.get(r.file)).filter(r=>r?.regions>0):[];
  const regionCount=coverageRows.reduce((n,r)=>n+r.regions,0);
  const missedRegions=coverageRows.reduce((n,r)=>n+r.uncovered.length,0);
  const measuredSummary=key=>{
    const samples=summaries?eligible.map(r=>summaries.get(r.file)?.[key]).filter(r=>
      Number.isSafeInteger(r?.count)&&Number.isSafeInteger(r?.covered)&&r.count>0&&r.covered>=0&&r.covered<=r.count):[];
    const total=samples.reduce((n,r)=>n+r.count,0), covered=samples.reduce((n,r)=>n+r.covered,0);
    return {filesMeasured:samples.length,total,covered,percent:pct(covered,total)};
  };
  const rustGate=rust?{base:rust.base,newDuplicateGroups:rust.groups.length,blockingNearCopies:rust.near.filter(r=>r.block).length,nonblockingNearCopies:rust.near.filter(r=>!r.block).length}:null;
  const pythonGate=python?{newDuplicateGroups:python.groups.length,parseSkips:python.skipped.length,skippedFiles:python.skipped.map(([file])=>file)}:null;
  return {
    schemaVersion:1, scope:'Rust sweep inventory; coverage and mutation measured subsets only; clone reports are change-relative',
    inventory:{files:rows.length,eligible:eligible.length,fuzz:tally(rows,'fuzz'),mutation:tally(rows,'mutation'),prepared:rows.filter(r=>r.prepared).length},
    harnessRegistration:{registered:registered.length,eligible:eligible.length,percent:pct(registered.length,eligible.length),passing:passed.length,registeredPassPercent:pct(passed.length,registered.length)},
    coverage:{kind:'LLVM region entries',filesMeasured:coverageRows.length,filesEligible:eligible.length,measuredFilePercent:pct(coverageRows.length,eligible.length),regions:regionCount,covered:regionCount-missedRegions,measuredRegionPercent:pct(regionCount-missedRegions,regionCount),
      llvmReported:summaries?{regions:measuredSummary('regions'),lines:measuredSummary('lines'),functions:measuredSummary('functions'),branches:measuredSummary('branches')}:null},
    mutation:{filesMeasured:measured.length,filesEligible:mutationEligible.length,measuredFilePercent:pct(measured.length,mutationEligible.length),caught,missed,unviable:sum('invalid'),measuredScore:pct(caught,caught+missed),belowThresholdFiles:measured.filter(r=>r.mutation==='failed').length},
    isolatedProbe:probe?{target:probe.target,score:probe.score,mutants:probe.mutants.length,excludedFromWorkspaceMutation:true}:null,
    codeQuality:{rust:rustGate,python:pythonGate,knownBlockingClones:rustGate&&pythonGate?rustGate.newDuplicateGroups+rustGate.blockingNearCopies+pythonGate.newDuplicateGroups:null},
    // A score formula and verified same-revision scope must be adopted before ranking the whole project.
    overall:{score:null,status:'unrated',reason:'No adopted composite formula or verified same-revision full-scope evidence. Subset scores are not project scores.'}
  };
}

function main() {
  const root=process.cwd(), out=path.join(root,'debug_runs/quality');
  const read=(file,required=false)=>{try{return JSON.parse(fs.readFileSync(file,'utf8').replace(/^\uFEFF/,''));}catch(e){if(required||e.code!=='ENOENT')throw e;return null;}};
  const args=process.argv.slice(2);
  if(args.length!==0&&!(args.length===2&&args[0]==='--coverage')) throw Error('Usage: node tools/quality/pqi.mjs [--coverage LLVM_EXPORT.json]');
  const paths={inventory:path.join(out,'sweep/index.json'),rust:path.join(out,'clones.json'),python:path.join(out,'python_clones.json'),probe:path.join(out,'round.json'),coverage:args[1]?path.resolve(args[1]):null};
  const rows=read(paths.inventory,true);
  const data=paths.coverage?read(paths.coverage,true):null;
  const regions=data?uncovered(data,root):null;
  const report=buildPqi({rows,regions,summaries:data?reportedSummaries(data,root):null,rust:read(paths.rust),python:read(paths.python),probe:read(paths.probe)});
  report.evidence=Object.fromEntries(Object.entries(paths).map(([k,file])=>[k,file&&fs.existsSync(file)?{path:path.relative(root,file),modifiedUtc:fs.statSync(file).mtime.toISOString()}:null]));
  report.freshness='Snapshot timestamps only; regenerate evidence after code/dependency changes. No freshness or scope equivalence inferred.';
  fs.writeFileSync(path.join(out,'pqi.json'),JSON.stringify(report,null,2));
  console.log(JSON.stringify(report,null,2));
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href) main();
