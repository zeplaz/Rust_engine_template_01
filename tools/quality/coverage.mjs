import path from 'node:path';

// LLVM export segments: line, column, count, hasCount, isRegionEntry, isGapRegion.
export function uncovered(data,root=process.cwd()) {
  const files=new Map();
  for(const unit of data.data) for(const file of unit.files) {
    const name=path.relative(root,file.filename).replaceAll('\\','/');
    if(name.startsWith('../')) continue;
    if(!files.has(name)) files.set(name,new Map());
    const counts=files.get(name);
    for(const [line,column,count,known,entry,gap] of file.segments??[]) {
      if(!known||!entry||gap) continue;
      const key=line+':'+column;
      counts.set(key,(counts.get(key)??0)+count);
    }
  }
  return new Map([...files].map(([name,counts])=>[name,{
    regions:counts.size,uncovered:[...counts].filter(([,n])=>!n).map(([key])=>key)
  }]));
}
