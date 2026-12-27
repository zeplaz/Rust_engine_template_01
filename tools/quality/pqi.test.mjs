import test from 'node:test';
import assert from 'node:assert/strict';
import {buildPqi} from './pqi.mjs';
import {reportedSummaries} from './coverage.mjs';

test('missing registration and pending mutation never become coverage or score',()=>{
  const r=buildPqi({rows:[{file:'src/a.rs',fuzz:'missing',mutation:'pending'},{file:'build.rs',fuzz:'outside-scope',mutation:'outside-scope'}]});
  assert.equal(r.harnessRegistration.percent,0);
  assert.equal(r.coverage.measuredRegionPercent,null);
  assert.equal(r.mutation.measuredScore,null);
  assert.equal(r.overall.score,null);
});
test('aggregate mutation by viable mutants, not file average; ignore errors and isolated probe',()=>{
  const r=buildPqi({rows:[{file:'a',fuzz:'pass',mutation:'pass',result:{killed:[1,2,3],survivors:[],invalid:[1]}},{file:'b',fuzz:'missing',mutation:'failed',result:{killed:[],survivors:[1]}},{file:'c',fuzz:'missing',mutation:'error',result:{killed:[1,2,3,4],survivors:[]}}],probe:{target:'role',score:100,mutants:[1,2,3,4,5,6]}});
  assert.equal(r.mutation.measuredScore,75);
  assert.equal(r.mutation.filesMeasured,2);
  assert.equal(r.mutation.unviable,1);
  assert.equal(r.isolatedProbe.excludedFromWorkspaceMutation,true);
});
test('coverage is restricted to measured eligible files; clone skips remain visible',()=>{
  const r=buildPqi({rows:[{file:'a',fuzz:'missing',mutation:'pending'},{file:'b',fuzz:'pass',mutation:'pending'},{file:'test',fuzz:'outside-scope',mutation:'outside-scope'}],regions:new Map([['a',{regions:4,uncovered:['1:1']}],['test',{regions:100,uncovered:[]}]]),rust:{base:'HEAD',groups:[],near:[{block:true}]},python:{groups:[],skipped:[['old.py','parse']]}});
  assert.equal(r.coverage.measuredRegionPercent,75);
  assert.equal(r.coverage.measuredFilePercent,50);
  assert.equal(r.codeQuality.knownBlockingClones,1);
  assert.equal(r.codeQuality.python.parseSkips,1);
  assert.equal(r.overall.score,null);
});
test('LLVM reported totals exclude outside scope and overlapping file summaries',()=>{
  const entry=(filename,count,covered)=>({filename,summary:{regions:{count,covered},lines:{count,covered}}});
  const data={data:[{files:[entry('src/a.rs',10,7),entry('src/b.rs',20,10),entry('tests/c.rs',99,99)]},
    {files:[entry('src/b.rs',20,15)]}]};
  const rows=[{file:'src/a.rs',fuzz:'pass',mutation:'pending'},{file:'src/b.rs',fuzz:'missing',mutation:'pending'},
    {file:'tests/c.rs',fuzz:'outside-scope',mutation:'outside-scope'}];
  const pqi=buildPqi({rows,summaries:reportedSummaries(data)});
  assert.deepEqual(pqi.coverage.llvmReported.regions,{filesMeasured:1,total:10,covered:7,percent:70});
  assert.equal(pqi.coverage.llvmReported.branches.percent,null);
});
