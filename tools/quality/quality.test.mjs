import test from 'node:test';
import assert from 'node:assert/strict';
import {functionsOf,introduced} from './clones.mjs';
import {introducedNear,similarity,checkExceptions} from './near.mjs';
import {validateSeeds} from './agent.mjs';
import {uncovered} from './coverage.mjs';
import {scoreOutput,studioLeafSnapshot,studioLeafSnapshotMatches} from './mutation.mjs';
import {mutationPlan} from './mutation_queue.mjs';
import {harnessCommand,verifyHarness} from './harness.mjs';
import {simpleFunctions,cleanCases,checkCases,casesReport} from './cases.mjs';
import {pickModel,planDraft,timeoutFor,noteDraft,noteResult,ROUTINE,COMPLEX} from './routing.mjs';
import {hitsIn,runRecipe} from './recipe.mjs';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

test('registered harness targets are narrow and require the exact passing test',()=>{
  const lib={package:'engine',testName:'a::tests::contract',testTarget:{kind:'lib'}};
  const integration={package:'leaf',testName:'boundary',testTarget:{kind:'integration',name:'quality_fuzz'}};
  assert.deepEqual(harnessCommand(lib),['cargo','test','-p','engine','--lib','a::tests::contract','--','--exact','--nocapture']);
  assert.deepEqual(harnessCommand(integration),['cargo','test','-p','leaf','--test','quality_fuzz','boundary','--','--exact','--nocapture']);
  assert.doesNotThrow(()=>verifyHarness(lib,'test a::tests::contract ... ok'));
  assert.throws(()=>verifyHarness(lib,'test another ... ok\ntest result: ok. 1 passed'));
  assert.throws(()=>verifyHarness(lib,'test a::tests::contract ... ignored'));
  assert.throws(()=>harnessCommand({package:'engine',testName:'contract'}));
});

test('Studio mutation snapshot copies exact source, fixture and dependency profile without game assets',t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'studio-leaf-'));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const file=(name,bytes)=>{
    const dest=path.join(root,name);
    fs.mkdirSync(path.dirname(dest),{recursive:true});
    fs.writeFileSync(dest,bytes);
  };
  file('Cargo.toml','[workspace]\nresolver = "2"\n[profile.dev.package."*"]\nopt-level = 2\n[profile.dev.package.engine]\nopt-level = 1\n');
  file('Cargo.lock','locked');
  file('.cargo/config.toml','config');
  file('crates/studio_package/Cargo.toml','leaf');
  file('crates/studio_package/src/lib.rs','fn source() {}');
  file('crates/studio_package/tests/boundary.rs','fn test() {}');
  file('assets/configs/buildings/studio_package_limits_v1.json','fixture');
  file('assets/unrelated.png','unrelated');
  const snapshot=studioLeafSnapshot(root,path.join(root,'out'));
  assert.equal(fs.readFileSync(path.join(snapshot,'crates/studio_package/src/lib.rs'),'utf8'),'fn source() {}');
  assert.equal(fs.readFileSync(path.join(snapshot,'assets/configs/buildings/studio_package_limits_v1.json'),'utf8'),'fixture');
  assert.match(fs.readFileSync(path.join(snapshot,'Cargo.toml'),'utf8'),/opt-level = 2/);
  assert.doesNotMatch(fs.readFileSync(path.join(snapshot,'Cargo.toml'),'utf8'),/package.engine/);
  assert.equal(fs.existsSync(path.join(snapshot,'assets/unrelated.png')),false);
  assert.equal(studioLeafSnapshotMatches(root,path.join(root,'out')),true);
  file('crates/studio_package/tests/new.rs','#[test] fn changed() {}');
  assert.equal(studioLeafSnapshotMatches(root,path.join(root,'out')),false);
});

test('model input is bounded UTF-8 data',()=>{
  assert.deepEqual(validateSeeds(['a','a','\0']),['a','\0']);
  for(const x of [[],[{}],['油'.repeat(100)],Array(65).fill('a')]) assert.throws(()=>validateSeeds(x));
});
test('coverage merges repeated regions and ignores non-entry segments',()=>{
  const file=count=>({filename:'src/lib.rs',segments:[
    [1,1,count,true,true,false],[2,1,0,true,true,false],[3,1,0,true,false,false],[4,1,0,true,true,true]]});
  const rows=uncovered({data:[{files:[file(0),file(1)]}]});
  assert.deepEqual(rows.get('src/lib.rs'),{regions:2,uncovered:['2:1']});
});
test('mutation excludes build failures and rejects timeouts and empty scores',t=>{
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'score-'));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  const put=(name,s)=>fs.writeFileSync(path.join(dir,name+'.txt'),s);
  put('timeout',''); put('unviable','invalid'); put('caught',''); put('missed','');
  assert.equal(scoreOutput(dir).score,null);
  put('caught','a\nb\nc\nd\n'); put('missed','e\n');
  assert.equal(scoreOutput(dir).score,80);
  put('timeout','hung');
  assert.throws(()=>scoreOutput(dir));
});

test('mutation queue is risk-ordered, deterministic and separates measured/review states',()=>{
  const rows=[
    {file:'src/render/a.rs',mutation:'pending',fuzz:'pass'},
    {file:'src/io/save/a.rs',mutation:'pending',fuzz:'missing'},
    {file:'crates/studio_package/src/check.rs',mutation:'pending',fuzz:'pass'},
    {file:'crates/studio_package/src/bays.rs',mutation:'pending',fuzz:'pass'},
    {file:'src/construction/b.rs',mutation:'failed',fuzz:'pass',result:{killed:[1],survivors:[2]}},
    {file:'build.rs',mutation:'outside-scope',fuzz:'outside-scope'},
  ];
  const plan=mutationPlan(rows);
  assert.deepEqual(plan.queue,['crates/studio_package/src/bays.rs','crates/studio_package/src/check.rs',
    'src/io/save/a.rs','src/render/a.rs']);
  assert.deepEqual(mutationPlan([...rows].reverse()),plan);
  assert.equal(plan.pending,4);
  assert.equal(plan.pilotMeasured,false);
  assert.deepEqual(plan.review,[{file:'src/construction/b.rs',status:'failed'}]);
  rows[3].mutation='failed'; rows[3].result={killed:[1],survivors:[2]};
  assert.equal(mutationPlan(rows).pilotMeasured,true);
  assert.equal(mutationPlan(rows,'src/io/').pending,1);
});

test('auto escalates after two failed repairs, per check, and resets on a pass',()=>{
  const s={key:'v1',fuzz:'error',mutation:'pass'};
  const model=()=>pickModel(s,'auto',64);
  noteResult(s,'fuzz',false); noteDraft(s);
  assert.equal(model(),ROUTINE);
  noteResult(s,'fuzz',false); noteResult(s,'fuzz',false);
  assert.equal(s.repair.fuzz.failed,0,'rerunning unchanged content is not a repair');
  s.key='v2'; noteResult(s,'fuzz',false); noteDraft(s);
  assert.equal(model(),ROUTINE);
  s.key='v3'; noteResult(s,'fuzz',false); noteDraft(s);
  assert.equal(model(),COMPLEX);
  noteResult(s,'mutation',true);
  assert.equal(model(),COMPLEX);
  noteResult(s,'fuzz',true);
  assert.equal(model(),ROUTINE);
});
test('surviving mutants escalate while the fuzz check keeps passing',()=>{
  const s={key:'v1',fuzz:'pass',mutation:'failed'};
  noteDraft(s);
  for(const key of ['v2','v3']){ s.key=key; noteResult(s,'fuzz',true); noteResult(s,'mutation',false); noteDraft(s); }
  assert.equal(pickModel(s,'auto',64),COMPLEX);
});
test('model choice respects explicit settings and free memory',()=>{
  const s={repair:{fuzz:{failed:2}}};
  assert.equal(pickModel(s,undefined,64),undefined);
  assert.equal(pickModel(s,ROUTINE,64),ROUTINE);
  assert.equal(pickModel({},COMPLEX,1),COMPLEX);
  assert.equal(pickModel(s,'auto',8),ROUTINE);
  assert.ok(timeoutFor(COMPLEX)>130000&&timeoutFor(COMPLEX)<300000);
});

const subject=`#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Doc, with a comma.
    Pump,
    Tank,
}
impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s { "pump" => Some(Self::Pump), "tank" => Some(Self::Tank), _ => None }
    }
    pub fn label(self) -> &'static str { "x" }
}
pub fn divide(a: i32, b: i32) -> i32 { a / b }
pub fn ratio(a: f32) -> f32 { a }
#[cfg(test)]
mod tests { pub fn hidden(a: u8) -> u8 { a } }
`;
test('only public functions with plain arguments and results are offered',()=>{
  assert.deepEqual(simpleFunctions(subject).map(f=>f.name),['divide','Kind::parse']);
});
test('model cases become checked literals, never code',()=>{
  const clean=cases=>cleanCases({cases},simpleFunctions(subject)).map(r=>r.call+' => '+r.expected);
  const parse=(input,expected)=>({fn:'Kind::parse',args:[input],expected});
  assert.deepEqual(clean([parse('pump','Kind::Pump'),parse('pump','Tank'),parse('"); evil(); ("',null)]),
    ['Kind::parse("pump") => Some(Kind::Pump)','Kind::parse("\\"); evil(); (\\"") => None']);
  assert.deepEqual(clean([parse('"pump"','Pump'),parse('"tank"','Some(Kind::Tank)')]),
    ['Kind::parse("pump") => Some(Kind::Pump)','Kind::parse("tank") => Some(Kind::Tank)'],'extra quotes on every input');
  assert.deepEqual(clean([parse('a','panic!()'),parse('\ud800',null),{fn:'evil',args:[],expected:1},{fn:'divide',args:[1],expected:1},
    {fn:'divide',args:[2**31,1],expected:1},{fn:'divide',args:['1',1],expected:1},{fn:'divide',args:[1.5,1],expected:1},null]),[]);
  assert.deepEqual(cleanCases(null,[]),[]);
});
test('cases run against the real function and disagreements are reported, not kept',()=>{
  const rows=cleanCases({cases:[{fn:'Kind::parse',args:['pump'],expected:'Pump'},{fn:'Kind::parse',args:['油'],expected:'Tank'},
    {fn:'divide',args:[6,-2],expected:-3},{fn:'divide',args:[1,0],expected:0}]},simpleFunctions(subject));
  const checked=checkCases(subject,rows);
  assert.deepEqual(checked.map(r=>r.status),['ok','mismatch','ok','panic']);
  const {text,summary}=casesReport('src/kind.rs',checked);
  assert.deepEqual(summary,{total:4,agree:2,review:2,unchecked:0});
  const code=text.split('```rust')[1];
  assert.ok(code.includes('divide(6, -2), -3')&&!code.includes('divide(1, 0)'));
});
test('files that need their crate are checked one function at a time, and outside effects are never run',()=>{
  const source='use crate::missing::Thing;\nconst LIMIT: u32 = 9;\n'+subject+'pub fn over(n: u32) -> bool { n > LIMIT }\n'.replace('{ n > LIMIT }','{\n    n > LIMIT\n}')
    +'pub fn gone(p: &str) -> bool {\n    std::fs::remove_file(p).is_ok()\n}\npub fn far(n: u32) -> bool {\n    crate::missing::far(n)\n}\n';
  const top=source.replace(/#\[cfg\(test\)\]\nmod tests[^\n]*\n/,'');
  const rows=cleanCases({cases:[{fn:'over',args:[10],expected:true},{fn:'over',args:[9],expected:true},{fn:'Kind::parse',args:['tank'],expected:'Tank'},
    {fn:'gone',args:['x'],expected:false},{fn:'far',args:[1],expected:true}]},simpleFunctions(top));
  const checked=checkCases(top,rows);
  assert.deepEqual(checked.map(r=>r.status),['ok','mismatch','ok','unchecked','unchecked']);
  const [safe,open]=casesReport('a.rs',checked).text.split('## Unchecked');
  assert.ok(safe.includes('over(10)')&&!safe.includes('gone(')&&open.includes('gone(')&&open.includes('far('));
});
test('draft plan gives 9B cases, 30B whole harnesses, and waits when memory is short',()=>{
  const mode=(state,o,setting,free)=>{const p=planDraft(state,o,setting,free); return p.mode+' '+(p.model??'');};
  const stuck={repair:{mutation:{failed:2}}};
  assert.equal(mode({},{harness:'',simple:true},undefined,64),'prompt ');
  assert.equal(mode({},{harness:'',simple:true},'auto',8),'cases '+ROUTINE);
  assert.equal(mode({},{harness:'',simple:false},'auto',64),'draft '+COMPLEX);
  assert.equal(mode({},{harness:'',simple:false},'auto',8),'prompt ');
  assert.equal(mode({},{harness:'x',simple:true},'auto',64),'draft '+ROUTINE);
  assert.equal(mode(stuck,{harness:'',simple:true},'auto',64),'draft '+COMPLEX);
  assert.equal(mode({},{harness:'',simple:true},COMPLEX,8),'draft '+COMPLEX);
});

const code=name=>'fn '+name+'(x:u32){'+('if x > 42 { record(x); }'.repeat(12))+'}';
const rows=s=>functionsOf(s,'example.rs');

test('renamed local variables, comments and whitespace do not hide duplicates',()=>{
  const a=rows(code('first'));
  const b=rows(code('second').replaceAll('x','candidate /* } */'));
  assert.equal(introduced(a,[...a,...b]).length,1);
  assert.equal(introduced([...a,...b],[...a,...b]).length,0);
  assert.equal(introduced([...a,...b],[...a,...b,...b]).length,1);
});
const long=(name,edit=s=>s)=>'fn '+name+'(xs:&[f32],cap:f32)->f32{let mut total=0.0;'+edit(['alpha','beta','gamma','delta','kappa'].map(f=>`for x in xs { if x.${f}() > cap.max_${f}() { total += x.${f}() * ${f}_gain(2.0); } else { total -= cap.${f}(); } }`).join(' '))+' total }';
const at=(file,s)=>functionsOf(s,file);
test('small edits to a copied function are still caught',()=>{
  const old=at('src/a.rs',long('first'));
  const near=edit=>introducedNear(old,[...old,...at('src/b.rs',long('second',edit))]).map(m=>m.block);
  assert.deepEqual(near(s=>s.replace('2.0','3.0')),[true]);
  assert.deepEqual(near(s=>'let extra=1; '+s),[true]);
  assert.deepEqual(near(s=>s.replace('x.beta()','x.other()').replace('x.delta()','x.last()')),[false]);
  assert.deepEqual(near(s=>s.replaceAll('for x in xs','while go').replaceAll('+=','=').replaceAll('cap.','cap.y.')),[]);
  assert.ok(similarity(old[0],old[0])===1);
});
test('existing pairs, moves, tests and approved pairs do not block',()=>{
  const a=at('src/a.rs',long('first')), b=at('src/b.rs',long('second',s=>s.replace('2.0','3.0')));
  const edited=at('src/b.rs',long('second',s=>s.replace('2.0','4.0'))), moved=at('src/c.rs',long('second',s=>s.replace('2.0','3.0')));
  assert.deepEqual(introducedNear([...a,...b],[...a,...edited]),[]);
  assert.deepEqual(introducedNear([...a,...b],[...a,...moved]),[]);
  assert.deepEqual(introducedNear(a,[...a,...at('src/b.rs','#[cfg(test)]\n'+long('second',s=>s.replace('2.0','3.0')))]),[]);
  const reason=[{a:'src/b.rs::second',b:'src/a.rs::first',reason:'separate physics'}];
  assert.deepEqual(introducedNear(a,[...a,...b],checkExceptions(reason)).map(m=>m.block),[false]);
  assert.throws(()=>checkExceptions([{a:'src/b.rs::second',b:'src/a.rs::first',reason:' '}]));
});
test('a recipe leaves comments and strings, refuses a wrong count, and a second run is idle',t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'recipe-'));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  fs.mkdirSync(path.join(root,'src'),{recursive:true});
  const file=path.join(root,'src','a.rs');
  const source='fn path_fraction(){}\n// path_fraction stays\nlet s = "path_fraction";\nfn use_it(){ path_fraction(); }\n';
  fs.writeFileSync(file,source);
  assert.equal(hitsIn(source,'path_fraction').length,2);
  const recipe={pattern:'path_fraction',replacement:'path_share',globs:['src/**/*.rs'],expected_hits:2};
  const dry=runRecipe(root,recipe,false);
  assert.equal(dry.hits,2);
  assert.equal(fs.readFileSync(file,'utf8'),source);
  const refused=runRecipe(root,{...recipe,expected_hits:3},true);
  assert.equal(refused.ok,false);
  assert.equal(fs.readFileSync(file,'utf8'),source);
  const applied=runRecipe(root,recipe,true);
  assert.equal(applied.wrote,true);
  const after=fs.readFileSync(file,'utf8');
  assert.match(after,/fn path_share/);
  assert.match(after,/\/\/ path_fraction stays/);
  assert.match(after,/"path_fraction"/);
  const again=runRecipe(root,recipe,true);
  assert.equal(again.wrote,false);
  assert.equal(fs.readFileSync(file,'utf8'),after);
});
test('different operators, short helpers and string braces',()=>{
  assert.equal(introduced([],rows(code('a')+code('b').replaceAll('>','<'))).length,0);
  assert.equal(introduced([],rows('fn a(){f()} fn b(){f()}')).length,0);
  assert.equal(rows('fn a(){ let x = r#" } "#; } fn b(){ f(); }').length,2);
});
