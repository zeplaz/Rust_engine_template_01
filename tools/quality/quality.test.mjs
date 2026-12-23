import test from 'node:test';
import assert from 'node:assert/strict';
import {functionsOf,introduced} from './clones.mjs';
import {validateSeeds} from './agent.mjs';
import {uncovered} from './coverage.mjs';
import {scoreOutput} from './mutation.mjs';
import {pickModel,timeoutFor,noteDraft,noteResult,ROUTINE,COMPLEX} from './routing.mjs';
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

const code=name=>'fn '+name+'(x:u32){'+('if x > 42 { record(x); }'.repeat(12))+'}';
const rows=s=>functionsOf(s,'example.rs');

test('renamed local variables, comments and whitespace do not hide duplicates',()=>{
  const a=rows(code('first'));
  const b=rows(code('second').replaceAll('x','candidate /* } */'));
  assert.equal(introduced(a,[...a,...b]).length,1);
  assert.equal(introduced([...a,...b],[...a,...b]).length,0);
  assert.equal(introduced([...a,...b],[...a,...b,...b]).length,1);
});
test('different operators, short helpers and string braces',()=>{
  assert.equal(introduced([],rows(code('a')+code('b').replaceAll('>','<'))).length,0);
  assert.equal(introduced([],rows('fn a(){f()} fn b(){f()}')).length,0);
  assert.equal(rows('fn a(){ let x = r#" } "#; } fn b(){ f(); }').length,2);
});
