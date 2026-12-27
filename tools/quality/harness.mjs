// Cargo target selection is explicit. A successful unrelated test cannot satisfy a contract.
export function harnessCommand(target) {
  if(target.probe==='roles') return ['node','tools/quality/round.mjs'];
  const {package:pkg,testName,testTarget}=target;
  if(!pkg||!testName||!testTarget) throw Error('Incomplete registered harness metadata');
  const selector=testTarget.kind==='lib'?['--lib']:
    testTarget.kind==='integration'&&testTarget.name?['--test',testTarget.name]:null;
  if(!selector) throw Error('Unsupported harness Cargo target');
  return ['cargo','test','-p',pkg,...selector,testName,'--','--exact','--nocapture'];
}

export function verifyHarness(target,stdout,stderr='') {
  const log=stdout+'\n'+stderr;
  if(target.probe==='roles') {
    if(!/\b[1-9]\d* passed/.test(log)) throw Error('Role probe did not report a passing baseline');
    return;
  }
  const expected='test '+target.testName+' ... ok';
  if(!log.split(/\r?\n/).some(line=>line.trim()===expected))
    throw Error('No passing test matched the exact registered name: '+target.testName);
}
