import {mutate} from './mutation.mjs';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const out='debug_runs/quality';
fs.mkdirSync(out,{recursive:true});
const base=process.env.QUALITY_BASE||'HEAD';
const diff=execFileSync('git',['diff','--no-color','--no-ext-diff',base,'--','src/**/*.rs','src/*.rs','crates/**/*.rs'],{maxBuffer:64<<20,encoding:'utf8'});
if(!/^\+(?!\+\+)/m.test(diff)) throw Error('No added Rust lines. Stage new files or select QUALITY_BASE.');
const patch=path.resolve(out,'changed.diff');
fs.writeFileSync(patch,diff);
const result=mutate(['--workspace','--in-diff',patch]);
fs.writeFileSync(out+'/changed.json',JSON.stringify({base,...result},null,2));
console.log(result);
if(result.score===null || result.score<result.threshold) process.exitCode=1;
