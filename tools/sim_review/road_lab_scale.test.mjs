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

test('order-only report prioritizes workload, exact backlog and sampled drain without empty map',()=>{
    const report=parseLog(log(records()));
    report.identity.mode='orders';
    report.manifest.data.actual.orders=16384;
    report.windows[0].data={backlog:14748,active_orders:16479,fleet_busy:2048};
    report.windows[1].data={backlog:0,active_orders:0};
    report.complete.data={peak_concurrent_orders:16479,peak_backlog:14748,drained_at:40,mass_balanced:true,remaining_inbound:0};
    const html=renderHtml(report);
    assert.match(html,/Peak concurrent orders[\s\S]*16,479/);
    assert.match(html,/First sampled drain[\s\S]*40/);
    assert.match(html,/Stock conservation[\s\S]*Confirmed/);
    assert.match(html,/Tick 20: 14748 orders/);
    assert.match(html,/Tick 40: 0 orders/);
    assert.match(html,/Remaining inbound<\/td><td>0/);
    assert.match(html,/Remaining reserved out<\/td><td>Not measured/);
    assert.doesNotMatch(html,/href="#map"|id="map"|<td>nodes<\/td>/);
});

test('historical motion failure leads with recorded divergence, not cargo diagnostics or invented path',()=>{
    const report=parseLog(log([manifest({expected_windows:1,window_ticks:[600]}),row('failure',54,{vehicle:1,phase:'hauling',before_m:[320.888916015625,200],after_m:[72,200],movement_m:248.888916015625,reason:'blocked route'})]));
    report.identity.mode='motion_fixture';
    const html=renderHtml(report);
    assert.match(html,/0\/1 windows/);
    assert.match(html,/Displacement \(m\)<\/td><td>248\.8889/);
    assert.match(html,/Before pose \(m\)<\/td><td>x 320\.8889, y 200</);
    assert.match(html,/After pose \(m\)<\/td><td>x 72, y 200</);
    assert.match(html,/Incomplete: 0 of 1 windows completed/);
    assert.match(html,/href="#replay">How to replay this run/);
    assert.match(html,/<pre>cargo wrapped &lt;test&gt;<\/pre>/);
    assert.match(html,/<details><summary>Raw first failure/);
    assert.ok(html.indexOf('First recorded divergence')<html.indexOf('Validation findings'));
    assert.doesNotMatch(html,/<polyline|href="#map"/);
});

test('city motion aligns event and observation ticks, retains missing values and separates planner geometry',()=>{
    const report=parseLog(log(records()));
    report.identity.mode='motion_fixture';
    report.manifest.data.actual.dense_obstacles=true;
    report.events=[row('event',10,{event:'both crossings closed',position_m:[320,296]})];
    report.windows=[row('window',20,{phase:'total cut',held:16,east_delivered:0}),row('window',30,{phase:'changed geometry',east_delivered:0,route_points:[[2,3],[5,8]]}),row('window',40,{phase:'original restored',east_delivered:160,trucks_observed_on_restored_bridge:16,source_reserved:0,sink_inbound:0})];
    const html=renderHtml(report);
    assert.match(html,/observation-1"><td[^>]*>10<\/td><td[^>]*>event<\/td>/);
    assert.match(html,/total cut<\/td><td[^>]*>16<\/td><td[^>]*>0<\/td>/);
    assert.match(html,/changed geometry<\/td><td[^>]*>Not measured<\/td><td[^>]*>0/);
    assert.match(html,/original restored<\/td><td[^>]*>Not measured<\/td><td[^>]*>160/);
    assert.match(html,/href="#observation-1">Tick 10<\/a>: both crossings recorded closed/);
    assert.match(html,/href="#observation-4">Tick 40<\/a>: original restored\. Held vehicles: Not measured\. East delivered \(units\): 160/);
    assert.match(html,/Exact reopening tick: Not measured\. The restored phase is first sampled at tick 40/);
    assert.match(html,/data-label="Sample gap \(ticks\)">10</);
    assert.match(html,/x 320, y 296/);
    assert.match(html,/Planner path, not a truck trajectory/);
    assert.match(html,/No exact reopening or individual crossing tick/);
    assert.match(html,/dense obstacles<\/td><td>true/);
    assert.doesNotMatch(html,/href="#map"/);
});

test('missing order fields read as not measured while recorded empties and zeros stay distinct',()=>{
    const report=parseLog(log(records()));
    report.identity.mode='orders';
    report.manifest.data.actual={};
    report.windows[0].data={backlog_by_reason:{'no route':1,'source empty':127}};
    report.windows[1].data={backlog:0,backlog_by_reason:{}};
    report.complete.data={};
    report.events=[row('event',5,{event:'cancel',orders:[40,14]})];
    const html=renderHtml(report);
    assert.match(html,/Peak backlog<\/div><strong>Not measured<\/strong><\/div>/);
    assert.match(html,/Stock conservation<\/div><strong>Not measured/);
    assert.match(html,/data-label="Waiting by reason">no route: 1; source empty: 127</);
    assert.match(html,/data-label="Waiting by reason">None</);
    assert.match(html,/data-label="Backlog \(orders\)">Not measured</);
    assert.match(html,/data-label="Backlog \(orders\)">0</);
    assert.match(html,/id="event-1"[\s\S]*data-label="Details">orders: 40, 14</);
});

test('closure without closure event, pose or replay command says so',()=>{
    const report=parseLog(log([manifest({replay_command:undefined}),first]));
    report.identity.mode='motion_fixture';
    report.windows[0].data={phase:'total cut'};
    const html=renderHtml(report);
    assert.match(html,/1\/2 windows \(incomplete\)/);
    assert.match(html,/Closure tick: Not measured/);
    assert.match(html,/No restored-phase window was recorded/);
    assert.match(html,/East delivered<\/div><strong>Not measured<\/strong><\/div>/);
    assert.match(html,/Exact replay command not emitted/);
    assert.doesNotMatch(html,/<polyline/);
});

test('failure with absent fields stays not measured and keeps its own replay command',()=>{
    const report=parseLog(log([row('failure',54,{replay:'replay from failure',movement_m:0})]));
    const html=renderHtml(report);
    assert.match(html,/Before pose \(m\)<\/td><td>Not measured/);
    assert.match(html,/Displacement \(m\)<\/td><td>0</);
    assert.match(html,/<pre>replay from failure<\/pre>/);
    assert.match(html,/0\/\? windows \(incomplete\)/);
});
