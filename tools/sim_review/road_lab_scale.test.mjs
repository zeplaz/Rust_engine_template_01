import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync,writeFileSync,readFileSync,unlinkSync,rmdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {parseLog,decodeLog,compareReports,renderHtml} from './road_lab_scale.mjs';

const id={version:1,run:'run-A',revision:'abc',seed:77,tier:'small',mode:'graph',case:'test'};
const row=(kind,tick,data,override={})=>({...id,kind,tick,data,...override});
const log=(records,footer='test result: ok. 1 passed; 0 failed; 0 ignored')=>[...records.map(r=>`ROAD_LAB_SCALE ${JSON.stringify(r)}`),footer].join('\n');
const actual={nodes:2000,edges:2200,directed_edges:4400,depots:3,sites:24,fleet:0,orders:0,tiles:256};
const manifest=(overrides={})=>row('manifest',0,{expected_windows:2,actual,targets:{nodes:2000,tiles:256},window_ticks:[20,40],replay_command:'cargo wrapped <test>',...overrides});
const first=row('window',20,{samples:30,route_latency_p95_ms:12,reachable_pairs:15,sim_seconds:20});
const last=row('window',40,{samples:15,route_latency_p95_ms:8,reachable_pairs:7,sim_seconds:40});
const complete=row('complete',40,{status:'pass',peak_working_set_bytes:123456});
const records=()=>[manifest(),first,last,complete];

test('valid and UTF16LE logs accept and preserve actual denominators',()=>{
    const text=log(records());
    const report=parseLog(decodeLog(Buffer.from('\uFEFF'+text,'utf16le')));
    assert.equal(report.status,'pass');
    assert.equal(report.windows.length,2);
    assert.equal(report.manifest.data.actual.nodes,2000);
    assert.equal(report.windows[0].data.samples,30);
    const html=renderHtml(report);
    assert.match(html,/cargo wrapped &lt;test&gt;/);
    assert.match(html,/123,456/);
    assert.match(html,/Not measured in this mode/);
});
test('a corrupt line preserves prior and following evidence but fails',()=>{
    const report=parseLog(log([manifest(),first]).replace('test result: ok. 1 passed; 0 failed; 0 ignored','ROAD_LAB_SCALE {bad JSON')+'\n'+log([last,complete]));
    assert.equal(report.status,'failed_or_incomplete');
    assert.equal(report.windows.length,2);
    assert.match(report.errors.join(),/invalid or truncated JSON/);
});
test('truncated run cannot pass even with a successful test footer',()=>{
    const report=parseLog(log([manifest(),first]));
    assert.equal(report.status,'failed_or_incomplete');
    assert.match(report.errors.join(),/Missing explicit completion/);
    assert.match(report.errors.join(),/1\/2/);
});
test('duplicate and mixed case, run or revision are rejected',()=>{
    assert.match(parseLog(log([manifest(),first,first,last,complete])).errors.join(),/duplicate window/);
    for (const [k,v] of [['case','other'],['revision','def'],['run','run-B'],['mode','order']]) {
        const report=parseLog(log([manifest(),first,{...last,[k]:v},complete]));
        assert.equal(report.status,'failed_or_incomplete');
        assert.match(report.errors.join(),/mixed run, revision or case/);
    }
});
test('failed cases retain the bounded divergence and do not trust cargo success',()=>{
    const failure=row('failure',21,{truck:3,last_edge:9,reason:'<script>bad</script>'});
    const report=parseLog(log([manifest(),first,failure,last,complete]));
    assert.equal(report.status,'failed_or_incomplete');
    assert.deepEqual(report.first_failure,failure);
    assert.match(renderHtml(report),/&lt;script&gt;bad&lt;\/script&gt;/);
    assert.doesNotMatch(renderHtml(report),/<script>/);
});
test('undersized fixtures and invalid/missing window slots fail',()=>{
    const a=parseLog(log([manifest({actual:{...actual,nodes:1999}}),first,last,complete]));
    assert.match(a.errors.join(),/undersized nodes/);
    const b=parseLog(log([manifest(),first,{...last,tick:39},{...complete,tick:39}]));
    assert.match(b.errors.join(),/declared window_ticks/);
    const c=parseLog(log([manifest(),last,first,{...complete,tick:20}]));
    assert.match(c.errors.join(),/strictly increase/);
    const d=parseLog(log([manifest({window_ticks:undefined}),first,last,complete]));
    assert.match(d.errors.join(),/missing window_ticks/);
});
test('Cargo evidence required and any reported failure takes precedence',()=>{
    assert.equal(parseLog(log(records(),'')).status,'failed_or_incomplete');
    assert.equal(parseLog(log(records(),''),{exitCode:0}).status,'pass');
    assert.equal(parseLog(log(records()),{exitCode:1}).status,'failed_or_incomplete');
    assert.equal(parseLog(log(records(),'test result: FAILED. 0 passed; 1 failed; 0 ignored'),{exitCode:0}).status,'failed_or_incomplete');
    assert.equal(parseLog(log(records(),'test result: ok. 0 passed; 0 failed; 1 ignored')).status,'failed_or_incomplete');
    assert.equal(parseLog(log(records(),'test result: ok. 0 passed; 0 failed; 1 ignored'),{exitCode:0}).status,'failed_or_incomplete');
});
test('CLI fails incomplete logs while writing both evidence artifacts',()=>{
    const dir=mkdtempSync(join(tmpdir(),'roadlab-report-'));
    const input=join(dir,'test.log'),json=join(dir,'road_lab_scale.json'),html=join(dir,'road_lab_scale.html');
    try {
        writeFileSync(input,log([manifest(),first]));
        const result=spawnSync(process.execPath,[fileURLToPath(new URL('./road_lab_scale.mjs',import.meta.url)),input,'--out-dir',dir],{encoding:'utf8'});
        assert.equal(result.status,1,result.stderr);
        assert.equal(JSON.parse(readFileSync(json,'utf8')).windows.length,1);
        assert.match(readFileSync(html,'utf8'),/FAILED OR INCOMPLETE/);
    } finally {
        for (const path of [input,json,html]) { try { unlinkSync(path); } catch (e) { if (e.code !== 'ENOENT') throw e; } }
        rmdirSync(dir);
    }
});
test('compare deterministic evidence ignoring host measurement but not simulation result',()=>{
    const a=parseLog(log(records()));
    const b=parseLog(log([manifest(),{...first,data:{...first.data,route_latency_p95_ms:99}},last,{...complete,data:{...complete.data,peak_working_set_bytes:12}}]));
    assert.equal(compareReports(a,b).match,true);
    const c=parseLog(log([manifest(),{...first,data:{...first.data,reachable_pairs:16}},last,complete]));
    assert.equal(compareReports(a,c).match,false);
    const d=parseLog(log([manifest(),{...first,data:{...first.data,sim_seconds:21}},last,complete]));
    assert.equal(compareReports(a,d).match,false);
});
test('network overview and district detail only use bounded logged geometry',()=>{
    const map={nodes:[{id:1,x:0,y:1,district:'A'},{id:2,x:5,y:1,district:'A'}],edges:[{from:1,to:2,closed:true}],districts:[{id:'A',name:'District A'}]};
    const html=renderHtml(parseLog(log([manifest({map}),first,last,complete])));
    assert.match(html,/href="#district-A"/);
    assert.match(html,/2 nodes, 1 links/);
    assert.match(html,/stroke="#da6548"/);
});

test('test-harness prefixes are accepted and panic prose is not a protocol record',()=>{
    const report=parseLog(log(records()).replace('ROAD_LAB_SCALE ', 'test road_lab_scale_dummy ... ROAD_LAB_SCALE ')+'\nsee ROAD_LAB_SCALE failure');
    assert.equal(report.status,'pass');
    assert.equal(report.accepted_records,4);
});
