import test from 'node:test';
import assert from 'node:assert/strict';
import {functionsOf,introduced} from './clones.mjs';
import {introducedNear,similarity,checkExceptions} from './near.mjs';
import {validateSeeds} from './agent.mjs';
import {uncovered} from './coverage.mjs';
import {scoreOutput} from './mutation.mjs';
import {simpleFunctions,cleanCases,checkCases,casesReport} from './cases.mjs';
import {pickModel,planDraft,timeoutFor,noteDraft,noteResult,ROUTINE,COMPLEX} from './routing.mjs';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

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
test('different operators, short helpers and string braces',()=>{
  assert.equal(introduced([],rows(code('a')+code('b').replaceAll('>','<'))).length,0);
  assert.equal(introduced([],rows('fn a(){f()} fn b(){f()}')).length,0);
  assert.equal(rows('fn a(){ let x = r#" } "#; } fn b(){ f(); }').length,2);
});
