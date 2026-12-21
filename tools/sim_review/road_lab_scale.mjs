// Versioned, one-case/process Road Lab scale report. The legacy parser is independent.
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';

const COUNT_KEYS = ['nodes','edges','directed_edges','depots','sites','fleet','orders','tiles'];
const ID_KEYS = ['run','revision','seed','tier','mode','case'];
const KINDS = new Set(['manifest','window','event','failure','complete']);
const object = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const count = v => Number.isSafeInteger(v) && v >= 0;
const string = v => typeof v === 'string' && v.trim().length > 0;

export function decodeLog(bytes) {
    return bytes.toString(bytes[1] === 0 || bytes[0] === 255 ? 'utf16le' : 'utf8').replace(/^\uFEFF/, '');
}

// Invalid or truncated runs still produce a report, with accepted records preserved.
export function parseLog(log, {exitCode} = {}) {
    const rows = [], errors = [], seen = new Set();
    let manifest, complete, identity, lastWindowTick = -1;
    const windows = [], events = [], failures = [];
    const err = msg => errors.push(msg);
    for (const [index,line] of log.split(/\r?\n/).entries()) {
        const marker = line.indexOf('ROAD_LAB_SCALE ');
        if (marker < 0) continue;
        // Rust's test harness prefixes the first record with its test name; panic
        // prose may mention the marker without being a protocol record.
        const prefix = line.slice(0, marker);
        if (prefix.trim() && !/^test .+ \.\.\. $/.test(prefix)) continue;
        const at = `line ${index+1}`;
        let row;
        try { row = JSON.parse(line.slice(marker + 'ROAD_LAB_SCALE '.length)); }
        catch { err(`${at}: invalid or truncated JSON`); continue; }
        if (!object(row) || row.version !== 1 || !KINDS.has(row.kind) || !count(row.tick) ||
            !object(row.data) || !count(row.seed) || !ID_KEYS.filter(k => k !== 'seed').every(k => string(row[k]))) {
            err(`${at}: invalid v1 envelope`); continue;
        }
        const key = ID_KEYS.map(k => row[k]);
        if (!identity) identity = key;
        if (JSON.stringify(identity) !== JSON.stringify(key)) { err(`${at}: mixed run, revision or case`); continue; }
        const recordKey = `${row.kind}/${row.tick}`;
        if (seen.has(recordKey)) { err(`${at}: duplicate ${recordKey}`); continue; }
        seen.add(recordKey);
        if (complete) { err(`${at}: record after completion`); continue; }
        rows.push(row);
        if (row.kind !== 'manifest' && !manifest) err(`${at}: ${row.kind} before manifest`);
        if (row.kind === 'manifest') {
            if (manifest || row.tick !== 0) { err(`${at}: manifest must occur once at tick zero`); continue; }
            manifest = row;
            const {expected_windows,actual,targets,window_ticks} = row.data;
            if (!count(expected_windows) || expected_windows === 0) err(`${at}: expected_windows must be a positive integer`);
            if (!object(actual) || !COUNT_KEYS.every(k => count(actual[k]))) err(`${at}: missing/invalid actual fixture counts`);
            if (!object(targets) || !Object.keys(targets).length) err(`${at}: missing target counts`);
            else for (const [k,min] of Object.entries(targets)) {
                if (!COUNT_KEYS.includes(k) || !count(min) || !count(actual?.[k])) err(`${at}: invalid target ${k}`);
                else if (actual[k] < min) err(`${at}: undersized ${k}: ${actual[k]} < ${min}`);
            }
            if (!Array.isArray(window_ticks) || window_ticks.length !== expected_windows ||
                !window_ticks.every((n,i) => count(n) && n > (window_ticks[i-1] ?? 0))) err(`${at}: invalid or missing window_ticks`);
        } else if (row.kind === 'window') {
            if (row.tick <= Math.max(0,lastWindowTick)) err(`${at}: window ticks must strictly increase`);
            lastWindowTick = row.tick;
            windows.push(row);
        } else if (row.kind === 'event') events.push(row);
        else if (row.kind === 'failure') failures.push(row);
        else if (row.kind === 'complete') complete = row;
    }
    const cargoResults = [...log.matchAll(/test result:\s*(ok|FAILED)\.\s*(\d+) passed;\s*(\d+) failed/g)];
    const cargoPassed = cargoResults.some(m => m[1] === 'ok' && Number(m[2]) > 0 && Number(m[3]) === 0);
    const cargoFailed = cargoResults.some(m => m[1] === 'FAILED' || Number(m[3]) > 0);
    if (exitCode !== undefined && (!count(exitCode) || exitCode !== 0)) err(`Cargo exited with ${exitCode}`);
    if (cargoFailed) err('Cargo reported a failed test');
    if (!cargoPassed && (exitCode !== 0 || /test result:/.test(log))) err('No successful Cargo exit or passing nonzero test result');
    if (!manifest) err('Missing manifest');
    if (!complete) err('Missing explicit completion');
    else if (complete.data.status !== 'pass') err(`Completion status: ${String(complete.data.status)}`);
    if (manifest && windows.length !== manifest.data.expected_windows)
        err(`Missing/excess windows: ${windows.length}/${manifest.data.expected_windows}`);
    if (Array.isArray(manifest?.data.window_ticks) && JSON.stringify(windows.map(w => w.tick)) !== JSON.stringify(manifest.data.window_ticks))
        err('Observed windows do not match declared window_ticks');
    if (complete && complete.tick !== lastWindowTick) err('Completion tick must match the final window');
    if (failures.length) err(`${failures.length} failure record(s)`);
    const firstFailure = failures[0] ?? null;
    return {version:1,status:errors.length ? 'failed_or_incomplete' : 'pass',errors,
        identity:identity ? Object.fromEntries(ID_KEYS.map((k,i) => [k,identity[i]])) : null,
        cargo:{exit_code:exitCode ?? null,passing_result:cargoPassed,failed_result:cargoFailed},
        manifest:manifest ?? null,windows,events,first_failure:firstFailure,failures,complete:complete ?? null,
        accepted_records:rows.length};
}

// Exclude host-only measurements while retaining simulation tick, route outcomes and counts.
const hostOnly = k => /(^|_)(wall|elapsed|host|working_set|peak_memory|memory|rss)(_|$)|(_ms|_millis|_ns|_us)$/.test(k.toLowerCase()) && !/(sim|tick)/.test(k.toLowerCase());
function canonical(value,key='') {
    if (Array.isArray(value)) {
        const entries=value.map(v=>canonical(v));
        return /^(outcomes|samples|nodes|edges|districts)$/.test(key) ? entries.sort((a,b)=>JSON.stringify(a).localeCompare(JSON.stringify(b))) : entries;
    }
    if (!object(value)) return value;
    return Object.fromEntries(Object.keys(value).filter(k => !hostOnly(k)).sort().map(k => [k,canonical(value[k],k)]));
}
export function compareReports(a,b) {
    const comparable = a.status === 'pass' && b.status === 'pass' &&
        ['revision','seed','tier','mode','case'].every(k => a.identity[k] === b.identity[k]);
    if (!comparable) return {comparable:false,match:null,reason:'Require two passing cases with matching revision, seed, tier, mode and case'};
    const stable = r => [r.manifest,...r.windows,...r.events,r.complete].map(({kind,tick,data}) =>
        ({kind,tick,data:canonical(Object.fromEntries(Object.entries(data).filter(([k]) => !['replay_command','replay'].includes(k))))}))
        .sort((x,y) => x.tick-y.tick || x.kind.localeCompare(y.kind));
    const digest = r => createHash('sha256').update(JSON.stringify(stable(r))).digest('hex');
    const left = digest(a), right = digest(b);
    return {comparable:true,match:left === right,left,right};
}

const esc = value => String(value ?? '').replace(/[&<>"']/g,c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt = v => typeof v === 'number' ? new Intl.NumberFormat('en-CA',{maximumFractionDigits:4}).format(v) :
    object(v) || Array.isArray(v) ? JSON.stringify(v) : String(v ?? 'Not measured');
const code = v => `<pre>${esc(JSON.stringify(v,null,2))}</pre>`;
const table = (head,rows) => `<div class="table"><table><thead><tr>${head.map(h=>`<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map(row=>`<tr>${row.map(v=>`<td>${esc(fmt(v))}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
const pretty = field => field.replaceAll('_',' ');

function mapSvg(map,district) {
    if (!Array.isArray(map?.nodes) || !Array.isArray(map?.edges)) return '';
    // Bounded report geometry only. Region-scale writers should supply district aggregates.
    const nodes = map.nodes.filter(n => object(n) && (typeof n.id === 'string' || count(n.id)) && Number.isFinite(n.x) && Number.isFinite(n.y) && (!district || n.district === district)).slice(0,5000);
    if (!nodes.length) return '';
    const byId = new Map(nodes.map(n=>[n.id,n]));
    const xs=nodes.map(n=>n.x),ys=nodes.map(n=>n.y);
    const x0=Math.min(...xs),y0=Math.min(...ys),w=Math.max(1,Math.max(...xs)-x0),h=Math.max(1,Math.max(...ys)-y0);
    const lines = map.edges.filter(e=>object(e)&&byId.has(e.from)&&byId.has(e.to)).slice(0,10000).map(e=>{
        const a=byId.get(e.from),b=byId.get(e.to);
        return `<line x1="${a.x}" y1="${a.y}" x2="${b.x}" y2="${b.y}" stroke="${e.closed===true?'#da6548':'#5e777f'}" vector-effect="non-scaling-stroke"/>`;
    });
    return `<svg role="img" aria-label="${esc(district ?? 'Network overview')}" viewBox="${x0-w*.04} ${y0-h*.04} ${w*1.08} ${h*1.08}">${lines.join('')}${nodes.length<=600?nodes.map(n=>`<circle cx="${n.x}" cy="${n.y}" r="${Math.max(w,h)*.003}" fill="#b6d9ca"/>`).join(''):''}</svg><p class="muted">Displayed sample: ${nodes.length} nodes, ${lines.length} links (not full network totals).</p>`;
}

function pathDetail(window) {
    const points=window.data.route_points;
    if (!Array.isArray(points) || !points.length) return '';
    const sampled=points.filter(p=>Array.isArray(p)&&Number.isFinite(p[0])&&Number.isFinite(p[1]));
    if (!sampled.length) return '';
    // Bound path rendering without sampling out an endpoint; original points remain in JSON.
    const stride=Math.max(1,Math.ceil(sampled.length/5000));
    const bounded=sampled.filter((_,i)=>i%stride===0 || i===sampled.length-1);
    const xs=bounded.map(p=>p[0]),ys=bounded.map(p=>p[1]);
    const x0=Math.min(...xs),y0=Math.min(...ys),w=Math.max(1,Math.max(...xs)-x0),h=Math.max(1,Math.max(...ys)-y0);
    return `<details><summary>Tick ${esc(window.tick)} · ${esc(window.data.phase ?? 'route')} (${esc(points.length)} points)</summary><svg role="img" aria-label="Reported route at tick ${esc(window.tick)}" viewBox="${x0-w*.05} ${y0-h*.05} ${w*1.1} ${h*1.1}"><polyline fill="none" stroke="#a9d9c5" stroke-width="2" vector-effect="non-scaling-stroke" points="${bounded.map(p=>`${p[0]},${p[1]}`).join(' ')}"/></svg><p class="muted">${bounded.length} logged path points displayed; no unreported road or terrain geometry inferred.</p></details>`;
}

const replayOf = data => data?.replay_command ?? data?.replay;
function summarizeWindow(data) {
    return Object.fromEntries(Object.entries(data).map(([k,v])=>[k,k==='route_points'&&Array.isArray(v)?`${v.length} points — open route detail`:v]));
}

const metricGroups = [
    ['Traffic and deliveries',['flow_per_edge','throughput_per_sim_minute','throughput_per_simulated_minute','trips_per_simulated_minute','trips','district_trips','delivered','delivered_units','reroutes','stranded_trucks','recovery_ticks']],
    ['Queue and stock',['backlog','backlog_peak','backlog_by_reason','oldest_waiting_order','oldest_waiting_ticks','reservations','stock','in_transit']],
    ['Latency and memory',['trip_latency_p50_ticks','trip_latency_p95_ticks','trip_latency_p99_ticks','route_latency_p50_ms','route_latency_p95_ms','route_latency_p99_ms','peak_memory_bytes','peak_working_set_bytes','host_elapsed_ms','elapsed_ms']],
    ['Graph and samples',['samples','sampled_pairs','position_samples','reachable_pairs','unreachable_pairs','bridges','articulation_points','components']]
];

export function renderHtml(report) {
    const m=report.manifest?.data ?? {}, id=report.identity ?? {}, map=m.map;
    const districts=Array.isArray(map?.districts)?map.districts.filter(d=>object(d)&&string(d.id)).slice(0,100):[];
    const geometry=mapSvg(map);
    const groups=metricGroups.map(([label,keys])=>{
        const present=keys.filter(k=>report.windows.some(w=>k in w.data) || k in m || k in (report.complete?.data ?? {}));
        const latest=present.map(k=>[pretty(k),report.windows.filter(w=>k in w.data).at(-1)?.data[k] ?? report.complete?.data[k] ?? m[k]]);
        return `<section><h3>${esc(label)}</h3>${latest.length?table(['Last reported metric','Value'],latest):'<p class="muted">Not measured in this mode.</p>'}<p class="muted">Unreported: ${esc(keys.filter(k=>!present.includes(k)).map(pretty).join(', ') || 'none')}</p></section>`;
    });
    return `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Road Lab · Scale report</title><style>
    :root{color-scheme:dark;--bg:#121d21;--panel:#1b292d;--ink:#e1e9e4;--muted:#9bb1b2;--line:#3e5357;--teal:#a9d9c5;--fail:#ffac84}*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 system-ui}main{max-width:1280px;margin:auto;padding:34px clamp(14px,4vw,56px)}h1{font-size:clamp(32px,5vw,52px);line-height:1.1;margin:0 0 12px;letter-spacing:-.035em}h2{margin:0 0 14px;font-size:21px}h3{margin:0 0 10px;font-size:16px}.eyebrow{font-size:12px;letter-spacing:.14em;text-transform:uppercase;color:var(--teal)}.muted{color:var(--muted)}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr));gap:12px}section,.panel{background:var(--panel);border:1px solid var(--line);padding:20px;border-radius:7px;margin:12px 0;min-width:0}.grid section{margin:0}.status{font-weight:650;color:${report.status==='pass'?'var(--teal)':'var(--fail)'}}.table{overflow:auto}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}th,td{text-align:left;border-bottom:1px solid var(--line);padding:9px 7px;vertical-align:top;overflow-wrap:anywhere}th{color:var(--muted);font-weight:500}td:last-child{font-variant-numeric:tabular-nums}pre{overflow:auto;padding:12px;background:#101a1d;border-radius:5px;font:12px/1.6 ui-monospace,monospace;white-space:pre-wrap;overflow-wrap:anywhere}a{color:var(--teal)}svg{display:block;width:100%;height:auto;max-height:520px;background:#142024;border:1px solid var(--line)}details{margin:8px 0}summary{cursor:pointer}ul{padding-left:20px}nav{display:flex;gap:14px;flex-wrap:wrap}nav a{white-space:nowrap}
    </style><main><div class="eyebrow">Road Lab / ${esc(id.mode ?? 'unknown mode')}</div><h1>Scale verification</h1><p class="status">${esc(report.status === 'pass' ? 'PASS · complete evidence' : 'FAILED OR INCOMPLETE · partial evidence only')}</p><p>${esc(id.tier)} · seed ${esc(id.seed)} · ${esc(id.case)}<br><span class="muted">Revision ${esc(id.revision)} · run ${esc(id.run)}</span></p><nav><a href="#fixture">Fixture</a><a href="#map">Network</a><a href="#timeline">Events</a><a href="#metrics">Metrics</a><a href="#replay">Replay</a></nav>
    ${report.errors.length?`<section><h2>Validation findings</h2><ul>${report.errors.map(e=>`<li>${esc(e)}</li>`).join('')}</ul>${report.first_failure?`<h3>First divergence</h3>${code(report.first_failure)}`:''}</section>`:''}
    <section id="fixture"><h2>Actual fixture and target</h2>${table(['Count','Actual','Target'],COUNT_KEYS.map(k=>[pretty(k),m.actual?.[k],m.targets?.[k] ?? 'Not set']))}<p>${report.windows.length} / ${esc(m.expected_windows ?? '?')} windows · ${report.accepted_records} accepted records. No equivalence between graph, order-clock, and physical-motion modes is implied.</p></section>
    <section id="map"><h2>Network overview</h2>${geometry || '<p class="muted">No bounded network geometry emitted by this case.</p>'}${districts.map(d=>`<p><a href="#district-${esc(d.id)}">${esc(d.name ?? d.id)}</a></p>`).join('')}${districts.map(d=>`<details id="district-${esc(d.id)}"><summary>District ${esc(d.name ?? d.id)}</summary>${mapSvg(map,d.id)||'<p>No sampled geometry.</p>'}</details>`).join('')}${report.windows.map(pathDetail).join('')}</section>
    <section id="timeline"><h2>Event timeline</h2>${report.events.length?table(['Simulation tick','Event / observation'],report.events.map(e=>[e.tick,e.data])):'<p class="muted">No event records emitted.</p>'}</section>
    <h2 id="metrics">Reported measurements</h2><p class="muted">Simulation ticks and host milliseconds are separate units. Missing metrics are not inferred.</p><div class="grid">${groups.join('')}</div>
    <section><h2>Window observations</h2>${report.windows.length?table(['Simulation tick / observation index','Aggregates with original field names'],report.windows.map(w=>[w.tick,summarizeWindow(w.data)])):'<p class="muted">No complete windows.</p>'}</section>
    <section id="replay"><h2>Replay and provenance</h2>${replayOf(m)?`<pre>${esc(replayOf(m))}</pre>`:'<p class="muted">Exact replay command not emitted.</p>'}${report.comparison?`<h3>Same-seed comparison</h3>${code(report.comparison)}`:''}<details><summary>Manifest and completion records</summary>${code({manifest:report.manifest,complete:report.complete,cargo:report.cargo})}</details><p><a href="road_lab_scale.json">Machine-readable evidence</a></p></section></main></html>`;
}

function main(args) {
    let input, compare, exitCode, outDir='debug_runs/sim_review';
    for (let i=0;i<args.length;i++) {
        const a=args[i];
        if (a==='--exit-code') { const value=args[++i]; if (!/^\d+$/.test(value ?? '')) throw Error('Invalid --exit-code'); exitCode=Number(value); }
        else if (a==='--compare') { compare=args[++i]; if (!compare) throw Error('Missing --compare path'); }
        else if (a==='--out-dir') { outDir=args[++i]; if (!outDir) throw Error('Missing --out-dir path'); }
        else if (a.startsWith('--') || input !== undefined) throw Error(`Unexpected argument: ${a}`);
        else input=a;
    }
    const report=parseLog(decodeLog(readFileSync(input && input!=='-'?input:0)),{exitCode});
    if (compare) report.comparison=compareReports(report,parseLog(decodeLog(readFileSync(compare))));
    mkdirSync(outDir,{recursive:true});
    writeFileSync(join(outDir,'road_lab_scale.json'),JSON.stringify(report,null,2)+'\n');
    writeFileSync(join(outDir,'road_lab_scale.html'),renderHtml(report));
    console.log(`${report.status}: ${report.windows.length} window(s), ${report.errors.length} findings; ${join(outDir,'road_lab_scale.html')}`);
    if (replayOf(report.manifest?.data)) console.log(`Replay: ${replayOf(report.manifest.data)}`);
    for (const e of report.errors) console.error(e);
    if (report.status !== 'pass' || report.comparison?.match === false) process.exitCode=1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
    try { main(process.argv.slice(2)); }
    catch (error) { console.error(error.message); process.exitCode=2; }
}
