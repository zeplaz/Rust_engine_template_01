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
const table = (head,rows) => `<div class="table" tabindex="0" role="region" aria-label="Scrollable data table"><table><thead><tr>${head.map(h=>`<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map(row=>`<tr>${row.map(v=>`<td>${esc(fmt(v))}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
const pretty = field => field.replaceAll('_',' ');
// Observation rows stack into labelled blocks on narrow screens so no column is squeezed or hidden.
const rowsTable = (head,rows,anchor='observation') => `<div class="table stack" tabindex="0" role="region" aria-label="Scrollable data table"><table><thead><tr>${head.map(h=>`<th scope="col">${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map((row,i)=>`<tr id="${anchor}-${i+1}">${row.map((v,j)=>`<td data-label="${esc(head[j])}">${esc(fmt(v))}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
// Plain-language cell text. Absent stays "Not measured"; a recorded empty collection is "None".
function describe(v) {
    if (Array.isArray(v)) return v.length ? v.map(describe).join(', ') : 'None';
    if (!object(v)) return fmt(v);
    const entries=Object.entries(v);
    return entries.length ? entries.map(([k,x])=>`${pretty(k)}: ${describe(x)}`).join('; ') : 'None';
}
const pose = v => Array.isArray(v) && v.length===2 && v.every(Number.isFinite) ? `x ${fmt(v[0])}, y ${fmt(v[1])}` : v === undefined || v === null ? v : describe(v);
const cards = entries => `<div class="metrics">${entries.map(([label,value,unit])=>`<div class="metric"><div class="muted">${esc(label)}</div><strong>${esc(fmt(value))}</strong>${unit && value !== undefined && value !== null?`<span>${esc(unit)}</span>`:''}</div>`).join('')}</div>`;
const show = v => v === true ? 'Confirmed' : v === false ? 'Failed' : 'Not measured';

function backlogChart(windows) {
    const points=windows.filter(w=>count(w.tick)&&count(w.data.backlog));
    if (!points.length) return '<p class="muted">Backlog not measured.</p>';
    const maxTick=Math.max(1,...points.map(w=>w.tick)), maxValue=Math.max(1,...points.map(w=>w.data.backlog));
    const x=t=>58+t/maxTick*276, y=v=>184-v/maxValue*144;
    return `<div class="plot" tabindex="0" role="region" aria-label="Scrollable backlog plot"><svg role="img" aria-label="Sampled backlog in orders versus simulation tick. Exact observations follow in the table." viewBox="0 0 360 232"><text x="8" y="18">Backlog (orders)</text>${[0,.5,1].map(f=>`<line x1="58" x2="334" y1="${y(f*maxValue)}" y2="${y(f*maxValue)}" stroke="#3e5357"/><text x="52" y="${y(f*maxValue)+4}" text-anchor="end">${esc(fmt(Math.round(f*maxValue)))}</text>`).join('')}${[0,.25,.5,.75,1].map(f=>`<text x="${x(maxTick*f)}" y="204" text-anchor="middle">${esc(fmt(Math.round(maxTick*f)))}</text>`).join('')}<text x="196" y="224" text-anchor="middle">Simulation tick</text>${points.map(w=>`<circle cx="${x(w.tick)}" cy="${y(w.data.backlog)}" r="5" fill="#a9d9c5" stroke="#121d21"><title>Tick ${w.tick}: ${w.data.backlog} orders</title></circle>`).join('')}</svg></div><p class="muted">● Recorded window sample. No interpolation between windows; peak may occur between plotted points.</p>`;
}

function orderOverview(report,m,c) {
    return `<section id="outcome"><h2>Order workload outcome</h2>${cards([['Initial orders',m.actual?.orders],['Fleet',m.actual?.fleet,'vehicles'],['Peak concurrent orders',c.peak_concurrent_orders],['Peak backlog',c.peak_backlog,'orders'],['First sampled drain',c.drained_at,'simulation tick'],['Stock conservation',show(c.mass_balanced)]])}${table(['Completion accounting','Value'],[['Total orders',c.total_orders],['Completed',c.completed],['Cancelled',c.cancelled],['Remaining inbound',c.remaining_inbound],['Remaining reserved out',c.remaining_reserved_out],['Host elapsed (ms)',c.host_elapsed_ms],['Latency p95 (simulation ticks)',c.order_latency_ticks?.p95]])}<p class="muted">Sampling: ${esc(c.audit_and_metrics_sampling ?? 'cadence not reported')}. Order-clock host timing is not game FPS or physical road performance.</p></section><section id="observations"><h2>Backlog and allocation</h2>${backlogChart(report.windows)}${report.windows.length?rowsTable(['Simulation tick','Backlog (orders)','Active orders','Busy vehicles','Oldest wait (ticks)','Waiting by reason'],report.windows.map(w=>[w.tick,w.data.backlog,w.data.active_orders,w.data.fleet_busy,w.data.oldest_waiting_ticks,object(w.data.backlog_by_reason)?describe(w.data.backlog_by_reason):w.data.backlog_by_reason])):'<p>No complete windows.</p>'}<p class="muted">${esc(m.units ?? 'Tick duration not reported.')}</p></section>`;
}

function failureOverview(failure) {
    if (!failure) return '';
    const d=failure.data;
    return `<section id="failure"><h2>First recorded divergence</h2><p class="status">${esc(d.reason ?? 'Failure record emitted')}</p>${table(['Observation','Value'],[['Simulation tick',failure.tick],['Vehicle',d.vehicle ?? d.truck],['Phase',d.phase],['Before pose (m)',pose(d.before_m)],['After pose (m)',pose(d.after_m)],['Displacement (m)',d.movement_m],['Route revision',d.route_revision],['East delivered (units)',d.east_delivered],['Sink inbound (units)',d.sink_inbound],['Source reserved (units)',d.source_reserved],['Source stock (units)',d.source_stock]])}<p class="muted">Recorded divergence, not a reconstructed trajectory. This result belongs to the revision above.</p><p><a href="#replay">How to replay this run</a></p><details><summary>Raw first failure</summary>${code(failure)}</details></section>`;
}

// One line per recorded closure observation, each linked to its row. Ticks are never interpolated.
function closureFindings(observations) {
    const link=(w,text)=>`<li><a href="#observation-${observations.indexOf(w)+1}">Tick ${esc(fmt(w.tick))}</a>: ${esc(text)}</li>`;
    const closed=observations.find(w=>w.data.event==='both crossings closed');
    const restored=observations.find(w=>w.data.phase==='original restored');
    const lines=[closed?link(closed,'both crossings recorded closed.'):'<li>Closure tick: Not measured.</li>'];
    for (const w of observations.filter(w=>w.kind==='window'))
        lines.push(link(w,`${w.data.phase ?? 'window'}. Held vehicles: ${fmt(w.data.held)}. East delivered (units): ${fmt(w.data.east_delivered)}. Trucks on restored bridge: ${fmt(w.data.trucks_observed_on_restored_bridge)}.`));
    lines.push(`<li>Exact reopening tick: Not measured. ${restored?`The restored phase is first sampled at tick ${esc(fmt(restored.tick))}.`:'No restored-phase window was recorded.'}</li>`);
    return `<h3>Findings</h3><ul>${lines.join('')}</ul>`;
}

function motionOverview(report,m) {
    const last=report.windows.at(-1), d=last?.data ?? {};
    const observations=[...report.events,...report.windows].sort((a,b)=>a.tick-b.tick);
    const closure=observations.some(w=>w.data.phase==='total cut'||w.data.phase==='original restored'||w.data.event==='both crossings closed');
    const fields=closure?['held','east_delivered','position_m','trucks_observed_on_restored_bridge']:['delivered','delivery_tick','max_projected_step_m','trucks_crossed','trucks_turned'];
    const headings=closure?['Held vehicles','East delivered (units)','Reported pose (m)','Crossed restored bridge']:['Delivered (units)','Delivery tick','Max projected step (m)','Trucks crossed','Trucks turned'];
    const metrics=closure?[['Managed vehicles',m.actual?.fleet],['East delivered',d.east_delivered,'units'],['Trucks observed on restored bridge',d.trucks_observed_on_restored_bridge],['Source reserved',d.source_reserved,'units'],['Sink inbound',d.sink_inbound,'units']]:[['Managed vehicles',m.actual?.fleet],['Delivered',d.delivered,'units'],['Delivery tick',d.delivery_tick],['Max projected step',d.max_projected_step_m,'m']];
    const summary=last?`${cards(metrics)}<p>Summary from <a href="#observation-${observations.indexOf(last)+1}">tick ${esc(last.tick)}</a>.</p>`:
        `${cards(metrics.slice(0,1))}<p class="status">Incomplete: 0 of ${esc(m.expected_windows ?? '?')} windows completed. No end-of-phase outcome was measured.</p>${report.first_failure?'<p>Values recorded at the failure are under <a href="#failure">First recorded divergence</a>.</p>':''}`;
    const rows=observations.map((w,i)=>[w.tick,w.kind,w.data.phase ?? w.data.event,...fields.map(k=>k==='position_m'?pose(w.data[k]):w.data[k]),i?w.tick-observations[i-1].tick:'First record']);
    return `<section id="outcome"><h2>${closure?'Crossing closure and recovery':'Motion observations'}</h2>${summary}${closure?`${closureFindings(observations)}<p>This report can show counts and poses at the listed ticks, for East delivery and the managed fleet only. It cannot show movement between samples, and route availability does not prove movement. No exact reopening or individual crossing tick is inferred from the end-of-phase windows. District boundaries and names are not emitted by these closure windows.</p>`:''}</section><section id="observations"><h2>Observed phases and events</h2>${rows.length?rowsTable(['Simulation tick','Record','Phase / event',...headings,'Sample gap (ticks)'],rows):'<p>No complete windows or events.</p>'}<p class="muted">Separate rows are discrete observations; gaps are not continuous motion evidence. Not measured ≠ zero.</p>${report.windows.map(pathDetail).join('')}</section>`;
}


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
    return `<details><summary>Tick ${esc(window.tick)} · ${esc(window.data.phase ?? 'route')} (${esc(points.length)} points)</summary><svg role="img" aria-label="Reported route at tick ${esc(window.tick)}" viewBox="${x0-w*.05} ${y0-h*.05} ${w*1.1} ${h*1.1}"><polyline fill="none" stroke="#a9d9c5" stroke-width="2" vector-effect="non-scaling-stroke" points="${bounded.map(p=>`${p[0]},${p[1]}`).join(' ')}"/></svg><p class="muted">${bounded.length} logged path points displayed (route coordinates as logged; units not declared in record). Planner path, not a truck trajectory. No unreported road or terrain geometry inferred.</p></details>`;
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
    const m=report.manifest?.data ?? {}, id=report.identity ?? {}, map=m.map, c=report.complete?.data ?? {};
    const orders=id.mode==='orders', motion=id.mode==='motion_fixture';
    const fixtureKeys=orders?['orders','fleet','depots','sites']:COUNT_KEYS.filter(k=>k in (m.actual??{})||k in (m.targets??{}));
    const extraKeys=Object.keys(m.actual??{}).filter(k=>!COUNT_KEYS.includes(k));
    const districts=Array.isArray(map?.districts)?map.districts.filter(d=>object(d)&&string(d.id)).slice(0,100):[];
    const geometry=mapSvg(map), events=report.events.length&&!motion;
    const replay=replayOf(m) ?? replayOf(report.first_failure?.data);
    const incomplete=!count(m.expected_windows) || report.windows.length<m.expected_windows;
    const groups=metricGroups.map(([label,keys])=>{
        const present=keys.filter(k=>report.windows.some(w=>k in w.data) || k in m || k in c);
        const latest=present.map(k=>[pretty(k),report.windows.filter(w=>k in w.data).at(-1)?.data[k] ?? c[k] ?? m[k]]);
        return latest.length?`<section><h3>${esc(label)}</h3>${table(['Last reported metric','Value'],latest)}</section>`:'';
    }).filter(Boolean);
    const chartLimits=[...(Array.isArray(m.limitations)?m.limitations:[]),...(Array.isArray(m.unsupported)?m.unsupported.map(k=>`Not measured in this mode: ${pretty(k)}`):[])];
    return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Road Lab - Scale report</title><style>
:root{color-scheme:dark;--bg:#121d21;--panel:#1b292d;--ink:#e1e9e4;--muted:#9bb1b2;--line:#3e5357;--teal:#a9d9c5;--fail:#ffac84}*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 system-ui}main{max-width:1280px;margin:auto;padding:34px clamp(14px,4vw,56px)}h1{font-size:clamp(32px,5vw,52px);line-height:1.1;margin:0 0 12px;letter-spacing:-.035em}h2{margin:0 0 14px;font-size:21px}h3{margin:0 0 10px;font-size:16px}.eyebrow{font-size:12px;letter-spacing:.14em;text-transform:uppercase;color:var(--teal)}.muted{color:var(--muted)}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr));gap:12px}section,.panel{background:var(--panel);border:1px solid var(--line);padding:20px;border-radius:7px;margin:12px 0;min-width:0}.grid section{margin:0}.status{font-weight:650;color:${report.status==='pass'?'var(--teal)':'var(--fail)'}}.table{overflow:auto}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}th,td{text-align:left;border-bottom:1px solid var(--line);padding:9px 7px;vertical-align:top;overflow-wrap:anywhere}th{color:var(--muted);font-weight:500}td:last-child{font-variant-numeric:tabular-nums}pre{overflow:auto;padding:12px;background:#101a1d;border-radius:5px;font:12px/1.6 ui-monospace,monospace;white-space:pre-wrap;overflow-wrap:anywhere}a{color:var(--teal)}svg{display:block;width:100%;height:auto;max-height:520px;background:#142024;border:1px solid var(--line)}details{margin:8px 0}summary{cursor:pointer}ul{padding-left:20px}nav{display:flex;gap:14px;flex-wrap:wrap}nav a{white-space:nowrap}
    .metrics{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,175px),1fr));gap:10px;margin:12px 0 20px}.metric{padding:12px;background:#142024;border:1px solid var(--line);border-radius:5px;min-width:0}.metric strong{display:block;font-size:clamp(19px,3vw,30px);line-height:1.2;overflow-wrap:anywhere}.metric span{font-size:13px;color:var(--muted)}.plot{overflow:auto}.plot svg{max-width:560px}tr:target{outline:2px solid var(--teal);outline-offset:-2px}.plot text{fill:var(--ink);font-size:12px}a:focus-visible,summary:focus-visible,.table:focus-visible,.plot:focus-visible{outline:2px solid var(--teal);outline-offset:4px}h1,p,li{overflow-wrap:anywhere}nav{margin:18px 0}@media(max-width:600px){main{padding:20px 12px}section{padding:12px}.metrics{grid-template-columns:repeat(2,minmax(0,1fr))}th,td{padding:7px 5px}.table table{min-width:340px}.stack table{min-width:0}.stack thead{position:absolute;left:-9999px}.stack table,.stack tbody,.stack tr,.stack td{display:block}.stack tr{border-bottom:2px solid var(--line);padding:8px 0}.stack td{display:grid;grid-template-columns:minmax(0,45%) minmax(0,1fr);gap:8px;border:0;padding:3px 0}.stack td::before{content:attr(data-label);color:var(--muted)}}
    </style></head><body><main><div class="eyebrow">Road Lab / ${esc(id.mode ?? 'unknown mode')}</div><h1>${esc(id.tier?`${pretty(id.tier)} · ${pretty(id.case??'scale verification')}`:'Scale verification')}</h1><p class="status">${esc(report.status === 'pass' ? 'PASS - complete evidence' : 'FAILED OR INCOMPLETE - partial evidence only')} · ${report.windows.length}/${esc(m.expected_windows ?? '?')} windows${incomplete?' (incomplete)':''}</p><p>Seed ${esc(id.seed)}<br><span class="muted">Revision ${esc(id.revision)} · run ${esc(id.run)}</span></p><nav aria-label="Report sections">${report.first_failure?'<a href="#failure">First divergence</a>':''}${orders||motion?'<a href="#outcome">Outcome</a><a href="#observations">Observations</a>':''}<a href="#fixture">Workload</a>${geometry?'<a href="#map">Network</a>':''}${events?'<a href="#timeline">Events</a>':''}${groups.length&&!orders&&!motion?'<a href="#metrics">Metrics</a>':''}<a href="#replay">Replay</a></nav>
    ${failureOverview(report.first_failure)}${orders?orderOverview(report,m,c):motion?motionOverview(report,m):''}
    ${report.errors.length?`<section><h2>Validation findings</h2><ul>${report.errors.map(e=>`<li>${esc(e)}</li>`).join('')}</ul></section>`:''}
    <section id="fixture"><h2>Actual fixture and target</h2>${table(['Count / property','Actual','Target'],[...fixtureKeys,...extraKeys].map(k=>[pretty(k),m.actual?.[k],m.targets?.[k] ?? 'Not set']))}<p>${report.windows.length} / ${esc(m.expected_windows ?? '?')} windows · ${report.accepted_records} accepted records. No equivalence between graph, order-clock, and physical-motion modes is implied.</p>${chartLimits.length?`<h3>Evidence limits</h3><ul>${chartLimits.map(v=>`<li>${esc(v)}</li>`).join('')}</ul>`:'<p class="muted">Not measured in this mode: unreported fields. Missing values are not zero.</p>'}</section>
    ${geometry?`<section id="map"><h2>Network overview</h2>${geometry}<p class="muted">Grey: sampled links · orange: reported closed links. Coordinates as logged.</p>${districts.map(d=>`<p><a href="#district-${esc(d.id)}">${esc(d.name ?? d.id)}</a></p>`).join('')}${districts.map(d=>`<details id="district-${esc(d.id)}"><summary>District ${esc(d.name ?? d.id)}</summary>${mapSvg(map,d.id)||'<p>No sampled geometry.</p>'}</details>`).join('')}</section>`:''}
    ${events?`<section id="timeline"><h2>Event timeline</h2>${rowsTable(['Simulation tick','Event','Details'],report.events.map(({tick,data:{event,...rest}})=>[tick,event===undefined?undefined:pretty(String(event)),Object.keys(rest).length?describe(rest):'No further fields']),'event')}</section>`:''}
    ${groups.length&&!orders&&!motion?`<h2 id="metrics">Reported measurements</h2><p class="muted">Simulation ticks and host milliseconds are separate units. Missing metrics are not inferred.</p><div class="grid">${groups.join('')}</div>`:''}
    <section><h2>Supporting records</h2><details${!orders&&!motion?' open':''}><summary>Window aggregates and original field names</summary>${report.windows.length?table(['Simulation tick / observation index','Aggregates with original field names'],report.windows.map(w=>[w.tick,summarizeWindow(w.data)])):'<p class="muted">No complete windows.</p>'}${!motion?report.windows.map(pathDetail).join(''):''}</details></section>
    <section id="replay"><h2>Replay and provenance</h2>${replay?`<pre>${esc(replay)}</pre>`:'<p class="muted">Exact replay command not emitted.</p>'}${report.comparison?`<h3>Same-seed comparison</h3>${code(report.comparison)}`:''}<details><summary>Manifest and completion records</summary>${code({manifest:report.manifest,complete:report.complete,cargo:report.cargo})}</details><p><a href="road_lab_scale.json">Machine-readable evidence</a></p></section></main></body></html>`;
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
