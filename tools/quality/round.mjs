import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {roleSeeds,validateSeeds} from './agent.mjs';

const out = 'debug_runs/quality';
fs.mkdirSync(out,{recursive:true});
const work = fs.mkdtempSync(path.resolve(out,'run-'));
const report = {target:'src/construction/supply_chain_role.rs', mutants:[]};
const read = file => fs.readFileSync(file,'utf8');
function run(cmd,args,cwd=work) {
  const r = spawnSync(cmd,args,{cwd,encoding:'utf8',timeout:60000,maxBuffer:8<<20});
  if (r.error || r.signal) throw r.error ?? Error(r.signal);
  return {code:r.status,log:r.stdout+r.stderr};
}
function test(source) {
  fs.writeFileSync(path.join(work,'production.rs'),source);
  const exe = path.join(work,process.platform==='win32'?'probe.exe':'probe');
  const args = ['--edition=2021','--test','probe.rs','-o',exe];
  if (process.platform==='win32') args.push('-C','linker=rust-lld.exe');
  const build = run('rustc',args);
  if (build.code) throw Error('Harness compile failure\n'+build.log);
  return run(exe,['--nocapture']);
}
try {
  const source = read(report.target);
  const harness = read('tools/quality/roles.rs');
  report.seeds=process.env.QUALITY_REPLAY?validateSeeds(JSON.parse(read(process.env.QUALITY_REPLAY)).seeds):
    process.env.QUALITY_MODEL?await roleSeeds(source):[];
  // Generate only byte arrays. Model output cannot supply Rust expressions.
  fs.writeFileSync(path.join(work,'generated.rs'),'&['+report.seeds.map(s=>
    'std::str::from_utf8(&['+[...Buffer.from(s)].join(',')+']).unwrap()').join(',')+']');
  fs.writeFileSync(path.join(work,'roles.rs'),harness);
  fs.writeFileSync(path.join(work,'probe.rs'),`
    mod production;
    use production::IndustrialSupplyChainRole;
    mod roles;
    #[test]
    fn quality_fuzz_industrial_roles() {
        roles::check_inputs(include!("generated.rs"));
    }
  `);
  const baseline = test(source);
  report.fuzz = baseline;
  if (baseline.code || !baseline.log.includes('1 passed')) throw Error('Baseline failed\n'+baseline.log);
  report.unseeded = [...source.matchAll(/"([a-z0-9_]+)"(?=\s*(?:\||=>))/g)]
    .map(m=>m[1]).filter(id=>!new RegExp('\\b'+id+'\\b').test(harness));
  const changes = [
    ['ignore explicit role','json_role.or_else(|| Self::from_catalog_id(base_catalog_id))','Self::from_catalog_id(base_catalog_id)'],
    ['drop fallback','json_role.or_else(|| Self::from_catalog_id(base_catalog_id))','json_role'],
    ['invalid catalog accepted','_ => None','_ => Some(Self::OilWell)'],
    ['wrong refinery','Some(Self::FuelRefinery)','Some(Self::OilWell)'],
    ['drop alias',' | "battery_cell_line"',''],
    ['wrong JSON role','"cement_kiln" => Some(Self::CementKiln)','"cement_kiln" => None']
  ];
  for (const [name,from,to] of changes) {
    if (!source.includes(from)) throw Error('Stale mutation: '+name);
    const r = test(source.replace(from,to));
    if (r.code && !(r.code===101 && r.log.includes('1 failed') && r.log.includes('assertion'))) throw Error(r.log);
    report.mutants.push({name,killed:r.code!==0});
  }
  report.score = 100*report.mutants.filter(m=>m.killed).length/changes.length;
  console.log(baseline.log,report.mutants,'score',report.score);
  if (report.score<80 || report.unseeded.length) throw Error('Review surviving mutants or missing seeds');
} catch(e) {
  report.error=String(e);
  console.error(report.error);
  process.exitCode=1;
} finally {
  report.agentTask = 'Review failures against production and roles.rs. Repair compile errors in the harness. Add independent assertions and inputs for missing aliases or survivors. Reproduce panics on unmodified code before assigning severity. Rerun the round.';
  fs.writeFileSync(out+'/round.json',JSON.stringify(report,null,2));
  fs.rmSync(work,{recursive:true,force:true});
}
