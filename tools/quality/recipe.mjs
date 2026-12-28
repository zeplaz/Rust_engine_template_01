#!/usr/bin/env node
// Replay a wide mechanical change from a written recipe.
// Dry-run by default. `--apply` refuses when the hit count differs.

import fs from 'node:fs';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const TOKEN = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|r(#{0,16})"[\s\S]*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|[A-Za-z_]\w*|\d[\w.]*|::|=>|->|&&|\|\||\S/g;

export function loadRecipe(file) {
  const recipe = JSON.parse(fs.readFileSync(file, 'utf8'));
  for (const key of ['pattern', 'replacement', 'globs', 'expected_hits']) {
    if (recipe[key] === undefined) throw new Error(`recipe needs ${key}`);
  }
  if (!Array.isArray(recipe.globs) || recipe.globs.length === 0) throw new Error('recipe globs must be a non-empty list');
  if (!Number.isInteger(recipe.expected_hits) || recipe.expected_hits < 0) throw new Error('expected_hits must be a whole number');
  if (typeof recipe.pattern !== 'string' || recipe.pattern.length === 0) throw new Error('pattern must be a non-empty string');
  if (typeof recipe.replacement !== 'string') throw new Error('replacement must be a string');
  return recipe;
}

function globToRegExp(glob) {
  const escaped = glob
    .replace(/[.+^${}()|[\]\\]/g, '\\$&')
    .replace(/\*\*\//g, '::DSS::')
    .replace(/\*\*/g, '::DS::')
    .replace(/\*/g, '[^/]*')
    .replace(/::DSS::/g, '(?:.*/)?')
    .replace(/::DS::/g, '.*');
  return new RegExp(`^${escaped}$`);
}

function walk(root, dir, out) {
  for (const entry of fs.readdirSync(dir, {withFileTypes: true})) {
    if (entry.name === '.git' || entry.name === 'target' || entry.name === 'debug_runs' || entry.name === 'node_modules') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(root, full, out);
    else out.push(path.relative(root, full).split(path.sep).join('/'));
  }
}

export function filesMatching(root, globs) {
  const all = [];
  walk(root, root, all);
  const regs = globs.map(globToRegExp);
  return all.filter(file => regs.some(re => re.test(file))).sort();
}

function isCommentOrString(token) {
  return token.startsWith('//') || token.startsWith('/*') || token.startsWith('"') || token.startsWith("'") || /^r#*"/.test(token);
}

export function hitsIn(source, pattern) {
  const ident = /^[A-Za-z_]\w*$/.test(pattern);
  const hits = [];
  TOKEN.lastIndex = 0;
  for (const match of source.matchAll(TOKEN)) {
    const token = match[0];
    if (isCommentOrString(token)) continue;
    if (ident ? token === pattern : token.includes(pattern)) {
      const before = source.slice(0, match.index);
      const line = before.split('\n').length;
      const lineStart = before.lastIndexOf('\n') + 1;
      const lineEnd = source.indexOf('\n', match.index);
      const text = source.slice(lineStart, lineEnd < 0 ? source.length : lineEnd);
      hits.push({index: match.index, length: token.length, line, text});
    }
  }
  return hits;
}

export function planRecipe(root, recipe) {
  const files = filesMatching(root, recipe.globs);
  const rows = [];
  for (const file of files) {
    const source = fs.readFileSync(path.join(root, file), 'utf8');
    for (const hit of hitsIn(source, recipe.pattern)) {
      const changed = hit.text.replace(recipe.pattern, recipe.replacement);
      rows.push({file, line: hit.line, text: hit.text, changed, index: hit.index, length: hit.length});
    }
  }
  return rows;
}

export function applyRecipe(root, recipe, rows) {
  const byFile = Map.groupBy(rows, row => row.file);
  for (const [file, fileRows] of byFile) {
    const dest = path.join(root, file);
    let source = fs.readFileSync(dest, 'utf8');
    for (const row of [...fileRows].sort((a, b) => b.index - a.index)) {
      source = source.slice(0, row.index) + recipe.replacement + source.slice(row.index + row.length);
    }
    fs.writeFileSync(dest, source);
  }
}

export function runRecipe(root, recipe, apply) {
  const rows = planRecipe(root, recipe);
  const lines = rows.map(row => `${row.file}:${row.line} ${row.changed}`);
  if (!apply) return {ok: true, hits: rows.length, lines, wrote: false};
  if (rows.length === 0) return {ok: true, hits: 0, lines, wrote: false};
  if (rows.length !== recipe.expected_hits) {
    return {ok: false, hits: rows.length, lines, wrote: false, error: `expected ${recipe.expected_hits} hits, found ${rows.length}`};
  }
  applyRecipe(root, recipe, rows);
  return {ok: true, hits: rows.length, lines, wrote: true};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = process.argv[2];
  if (!file) {
    console.error('usage: node tools/quality/recipe.mjs <recipe.json> [--apply]');
    process.exit(2);
  }
  const apply = process.argv.includes('--apply');
  const recipe = loadRecipe(file);
  const result = runRecipe(process.cwd(), recipe, apply);
  for (const line of result.lines) console.log(line);
  console.log(`${result.hits} hit${result.hits === 1 ? '' : 's'}${result.wrote ? ', applied' : ''}`);
  if (!result.ok) {
    console.error(result.error);
    process.exit(1);
  }
}
