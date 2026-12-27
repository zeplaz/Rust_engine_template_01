// Bounded backlog ranking, independent of coverage percentages and model output.
const PILOT=['crates/studio_package/src/bays.rs','crates/studio_package/src/check.rs',
  'crates/studio_package/src/manifest.rs'];
const LANES=['studio pilot','studio package','save/import','construction','grid',
  'transport/logistics','economy','other simulation','presentation/tools'];

export function mutationLane(file) {
  if(PILOT.includes(file)) return 0;
  if(file.startsWith('crates/studio_package/src/')) return 1;
  if(/^src\/(io\/save\/|save\/)/.test(file)) return 2;
  if(/^src\/(construction\/|strategic\/site\/)/.test(file)) return 3;
  if(/^src\/(infrastructure\/utility\/|entities\/production\/power\/)/.test(file)) return 4;
  if(/^src\/(economy\/logistics\/|systems\/navigation\/|transport\/)/.test(file)) return 5;
  if(/^src\/economy\//.test(file)) return 6;
  if(/^src\/(render\/|gui\/|presentation\/|dev\/|io\/)/.test(file)) return 8;
  return 7;
}

export function compareMutation(a,b) {
  return mutationLane(a.file)-mutationLane(b.file) ||
    (mutationLane(a.file)===0?PILOT.indexOf(a.file)-PILOT.indexOf(b.file):0) ||
    Number(b.fuzz==='pass')-Number(a.fuzz==='pass') ||
    (a.file<b.file?-1:a.file>b.file?1:0);
}

export function mutationPlan(rows,prefix='') {
  const eligible=rows.filter(r=>r.mutation!=='outside-scope'&&r.file.startsWith(prefix));
  const pending=eligible.filter(r=>r.mutation==='pending').sort(compareMutation);
  const summary=LANES.map((lane,index)=>{
    const files=eligible.filter(r=>mutationLane(r.file)===index);
    return {lane,eligible:files.length,pending:files.filter(r=>r.mutation==='pending').length,
      passing:files.filter(r=>r.mutation==='pass').length,
      review:files.filter(r=>['failed','empty','error'].includes(r.mutation)).length};
  });
  return {scope:prefix||'all eligible files',eligible:eligible.length,pending:pending.length,
    lanes:summary,queue:pending.map(r=>r.file),
    review:eligible.filter(r=>['failed','empty','error'].includes(r.mutation)).sort(compareMutation).map(r=>({file:r.file,status:r.mutation})),
    pilotMeasured:rows.some(r=>PILOT.includes(r.file)&&['pass','failed'].includes(r.mutation)
      &&(r.result?.killed?.length??0)+(r.result?.survivors?.length??0)>0)};
}
