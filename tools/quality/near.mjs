// Near copies: functions that share most of their token runs. Catches edits that change an exact fingerprint,
// such as a new constant, an added line or a different call. It does not catch the same idea written differently.
export const BLOCK=0.9, WARN=0.75, MIN_TOKENS=60;
const RUN=6, COMMON=150; // runs found in more functions than COMMON are boilerplate and do not pick candidates

const grams=new WeakMap();
export function runsOf(row){
  let set=grams.get(row);
  if(!set){
    const t=row.body.map(x=>/^\$\d+$/.test(x)?'$':x);
    set=new Set();
    for(let i=0;i+RUN<=t.length;i++) set.add(t.slice(i,i+RUN).join(' '));
    grams.set(row,set);
  }
  return set;
}
export function similarity(a,b){
  let [x,y]=[runsOf(a),runsOf(b)];
  if(x.size>y.size) [x,y]=[y,x];
  if(!x.size) return 0;
  let shared=0;
  for(const g of x) if(y.has(g)) shared++;
  return shared/(x.size+y.size-shared);
}

export function indexOf(rows){
  const index=new Map();
  for(const row of rows) for(const g of runsOf(row)){
    const list=index.get(g);
    if(list) list.push(row); else index.set(g,[row]);
  }
  return index;
}
export function closest(row,index,least){
  const candidates=new Set();
  for(const g of runsOf(row)){
    const list=index.get(g)??[];
    if(list.length<=COMMON) for(const other of list) candidates.add(other);
  }
  candidates.delete(row);
  return [...candidates].map(other=>({row,other,score:similarity(row,other)}))
    .filter(m=>m.score>=least).sort((a,b)=>b.score-a.score);
}

const id=r=>r.file+'::'+r.name;
const usable=r=>!r.test&&r.size>=MIN_TOKENS;

// Pairs that the change created. before and after hold every function of the base and current tree.
export function introducedNear(before,after,exceptions=[]){
  const was=new Set(before.map(r=>id(r)+r.key));
  const fresh=after.filter(r=>usable(r)&&!was.has(id(r)+r.key));
  if(!fresh.length) return [];
  const index=indexOf(after.filter(usable)), oldByName=Map.groupBy(before,r=>r.name), seen=new Set(), found=[];
  // The version of a function before this change, also when it moved to another file.
  const previous=r=>(oldByName.get(r.name)??[]).map(o=>[similarity(o,r),o]).sort((a,b)=>b[0]-a[0])[0]?.[1];
  const allowed=new Set(exceptions.map(e=>[e.a,e.b].sort().join(' ')));
  for(const row of fresh) for(const match of closest(row,index,WARN)){
    const pair=[id(row)+':'+row.line,id(match.other)+':'+match.other.line].sort().join(' ');
    if(seen.has(pair)) continue;
    seen.add(pair);
    if(row.key===match.other.key&&row.size>=100) continue; // the exact check reports these
    const a=previous(row), b=previous(match.other);
    if(a&&b&&a!==b&&similarity(a,b)>=WARN) continue; // the pair was already alike
    found.push({...match,block:match.score>=BLOCK&&!allowed.has([id(row),id(match.other)].sort().join(' '))});
  }
  return found.sort((a,b)=>b.score-a.score);
}

export function allNear(rows){
  const list=rows.filter(usable), index=indexOf(list), order=new Map(list.map((r,i)=>[r,i]));
  return list.flatMap(r=>closest(r,index,WARN).filter(m=>order.get(m.other)>order.get(r)&&!(m.row.key===m.other.key&&r.size>=100)))
    .sort((a,b)=>b.score-a.score);
}

export function checkExceptions(value){
  if(!Array.isArray(value)||value.some(e=>!/::/.test(e?.a)||!/::/.test(e?.b)||!e.reason?.trim()))
    throw Error('clone_exceptions.json needs [{"a":"file::function","b":"file::function","reason":"..."}]');
  return value;
}
