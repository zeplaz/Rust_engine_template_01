// Render only observations from a complete road_lab_districts run.
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';

const bytes = readFileSync(process.argv[2] ?? 0);
const log = bytes.toString(bytes[1] === 0 || bytes[0] === 255 ? 'utf16le' : 'utf8');
const rows = [...log.matchAll(/ROAD_LAB (\{[^\r\n]+\})/g)].map(m => JSON.parse(m[1]));
const keys = new Set(rows.map(r => [r.size,r.woods,r.ridge].join('/')));
if (rows.length !== 8 || keys.size !== 8 || !log.includes('test result: ok.'))
    throw Error('Expected one complete passing road_lab_districts run with 8 distinct maps.');

const rect = ([x,y,w,h], fill) =>
    `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${fill}"/>`;
const line = points =>
    `<polyline transform="translate(.5 .5)" points="${points.join(' ')}" fill="none" stroke="#29373a" stroke-width="1.2"/>`;

function map(r) {
    const [ridge, forest, water] = r.terrain;
    const terrain = (areas, color) => areas.map(a => rect(a,color)).join('');
    return `<svg viewBox="0 0 116 128" role="img" aria-label="West depot, bridge and four work yards">
    <rect width="116" height="128" fill="#e9e6d6"/>
    ${r.ridge ? terrain(ridge,'#ac9076') : ''}
    ${r.woods ? terrain(forest,'#438365') : ''}
    ${terrain(water,'#80b8ce')}
    ${line(r.trunk)}
    ${r.yards.map((y,i) => rect(y.footprint,'#67747c') + rect(y.pad,'#ddac53') +
        y.track.map(([x,z]) => rect([x,z,1,1],'#bc7e31')).join('') +
        rect(y.yard,'#bd4829') + line(y.drive) +
        `<text x="${y.drive[0][0]+3}" y="${y.drive[0][1]+1}">${i<2?'W':'E'}${i%2+1}</text>`).join('')}
    <circle cx="8.5" cy="64.5" r="2" fill="#bd4829"/><text x="4" y="60">Depot</text>
    </svg>`;
}
function results(r) {
    return r.trips.map(([west,east],i) => `<h3>${i?'East':'West'} priority · ticks ${i*2000+1}–${(i+1)*2000}</h3>
    <div class="bar"><b style="width:${100*west/(west+east)}%"></b></div>
    <div class="ends"><span>West ${west}</span><span>East ${east}</span></div>`).join('');
}
const html = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Road Lab · Valley</title><style>
body{margin:3vw auto;padding:0 4vw;max-width:1040px;color:#233539;background:#faf9f4;font:16px/1.5 system-ui}
h1{letter-spacing:-.04em;margin:0}h3{font-size:15px;margin:26px 0 8px}
select{padding:10px;margin:14px 0 24px;font:inherit;max-width:100%}
article{display:grid;grid-template-columns:1.2fr 1fr;gap:4vw}article[hidden]{display:none}
svg{width:100%;font:3px system-ui;fill:#233539}small{letter-spacing:.12em}
.bar{height:14px;background:#46798e}.bar b{display:block;height:100%;background:#aa592d}
.ends{display:flex;justify-content:space-between;font-variant-numeric:tabular-nums}
.ends span:first-child{color:#94401c}.ends span:last-child{color:#356678}
i{display:inline-block;width:12px;height:12px;margin-right:6px}
@media(max-width:700px){article{grid-template-columns:1fr}}</style>
<small>ROAD LAB / DISTRICTS</small><h1>Valley deliveries</h1>
<label>World <select>${rows.map(r=>`<option>${r.size} × ${r.size} buildings · ${r.woods?'wooded':'open'} · ${r.ridge?'ridge':'flat'}</option>`).join('')}</select></label>
${rows.map((r,i)=>`<article ${i?'hidden':''}>${map(r)}<section>
<small>32 TRUCKS / 4 YARDS</small><h2>Completed trips</h2>
Both sites in the preferred zone receive priority 15. The other two receive 4. Trucks already en route continue through the switch.
${results(r)}
<h3>Map key · 16 m per tile</h3>
${[['#29373a','Road'],['#bd4829','Yard or depot'],['#ddac53','Staging pad'],['#bc7e31','Access track'],['#67747c','Building'],['#438365','Dense woods'],['#ac9076','Ridge'],['#80b8ce','River']].map(([c,l])=>`<div><i style="background:${c}"></i>${l}</div>`).join('')}
</section></article>`).join('')}
<script>document.querySelector('select').onchange=function(){document.querySelectorAll('article').forEach((a,i)=>a.hidden=i!==this.selectedIndex)}</script>`;
mkdirSync('debug_runs/sim_review',{recursive:true});
writeFileSync('debug_runs/sim_review/road_lab.html',html);
