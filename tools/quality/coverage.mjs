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

// Use LLVM's own totals for reported metrics; unique segment locations are
// useful for prioritization but are not the same as LLVM region totals.
export function reportedSummaries(data,root=process.cwd()) {
  const files=new Map();
  for(const unit of data.data) for(const file of unit.files) {
    const name=path.relative(root,file.filename).replaceAll('\\','/');
    if(name.startsWith('../')||path.isAbsolute(name)) continue;
    // Multiple independent summaries may overlap; require a merged export
    // rather than summing duplicate file totals.
    files.set(name,files.has(name)?null:file.summary??null);
  }
  return files;
}
