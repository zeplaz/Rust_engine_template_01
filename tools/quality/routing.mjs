import os from 'node:os';

// QUALITY_MODEL=auto starts on ROUTINE and moves to COMPLEX after ESCALATE_AFTER failed repairs.
// Any other QUALITY_MODEL value is used as given.
export const ROUTINE='qwen3.5:9b', COMPLEX='qwen3-coder:30b', ESCALATE_AFTER=2;
// COMPLEX took about 19 GB of system memory while loading (12-22). Below this, stay on ROUTINE.
export const COMPLEX_MIN_FREE_GB=20;

export function pickModel(state={},setting=process.env.QUALITY_MODEL,freeGb=os.freemem()/2**30){
  if(setting!=='auto') return setting;
  const failed=Math.max(0,...Object.values(state.repair??{}).map(r=>r.failed));
  if(failed<ESCALATE_AFTER) return ROUTINE;
  if(freeGb>=COMPLEX_MIN_FREE_GB) return COMPLEX;
  console.warn(`${COMPLEX} needs ${COMPLEX_MIN_FREE_GB} GB free memory, ${freeGb.toFixed(1)} GB now. Using ${ROUTINE}.`);
  return ROUTINE;
}

// COMPLEX needs about 130 s for a full draft. Keep below 300 s, where Node's fetch gives up by itself.
export const timeoutFor=model=>model===COMPLEX?280000:120000;

// state.repair[kind] = {failed, key}. key is the source+harness hash the last model draft answered.
// A repair failed when the check fails again on changed content; rerunning unchanged content is not an attempt.
export function noteDraft(state){
  const failing={fuzz:state.fuzz==='error',mutation:['failed','error','empty'].includes(state.mutation)};
  for(const kind in failing) if(failing[kind])
    state.repair={...state.repair,[kind]:{failed:state.repair?.[kind]?.failed??0,key:state.key}};
}
export function noteResult(state,kind,passed){
  const last=state.repair?.[kind];
  if(!last) return;
  if(passed) delete state.repair[kind];
  else if(last.key&&last.key!==state.key) state.repair[kind]={failed:last.failed+1};
}
