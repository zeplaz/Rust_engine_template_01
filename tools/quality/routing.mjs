import os from 'node:os';

// QUALITY_MODEL=auto: ROUTINE fills in test cases and tries repairs. COMPLEX writes whole new harnesses
// and takes over after ESCALATE_AFTER failed repairs.
// Any other QUALITY_MODEL value is used as given.
export const ROUTINE='qwen3.5:9b', COMPLEX='qwen3-coder:30b', ESCALATE_AFTER=2;
// COMPLEX took about 19 GB of system memory while loading (12-22). Below this, stay on ROUTINE.
export const COMPLEX_MIN_FREE_GB=20;

const escalated=state=>Math.max(0,...Object.values(state.repair??{}).map(r=>r.failed))>=ESCALATE_AFTER;

export function pickModel(state={},setting=process.env.QUALITY_MODEL,freeGb=os.freemem()/2**30){
  if(setting!=='auto') return setting;
  if(!escalated(state)) return ROUTINE;
  if(freeGb>=COMPLEX_MIN_FREE_GB) return COMPLEX;
  console.warn(`${COMPLEX} needs ${COMPLEX_MIN_FREE_GB} GB free memory, ${freeGb.toFixed(1)} GB now. Using ${ROUTINE}.`);
  return ROUTINE;
}

// What to ask for: test cases (data), a whole harness, or only a saved prompt.
export function planDraft(state,{harness,simple},setting=process.env.QUALITY_MODEL,freeGb=os.freemem()/2**30){
  if(!setting) return {mode:'prompt'};
  if(simple&&!harness&&!escalated(state)&&(setting==='auto'||setting===ROUTINE)) return {mode:'cases',model:ROUTINE};
  if(setting!=='auto'||harness||escalated(state)) return {mode:'draft',model:pickModel(state,setting,freeGb)};
  // ROUTINE got 1 of 4 whole harnesses right (12-23), so wait for COMPLEX instead.
  return freeGb>=COMPLEX_MIN_FREE_GB?{mode:'draft',model:COMPLEX}:{mode:'prompt'};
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
