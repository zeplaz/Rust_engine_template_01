// Run with Node from any directory. No packages, Git state or simulation outputs needed.
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve, sep } from 'node:path'

const root = fileURLToPath(new URL('../../', import.meta.url))
const read = path => readFileSync(resolve(root, path), 'utf8').replaceAll('\r', '')
const board = read('src/dev/coder_todos_v1.md')
const [intro, ...cards] = board.split(/(?=^### \[)/m)
const requested = process.argv[2]
if (requested) {
  const card = cards.find(c => c.startsWith('### [' + requested + '] '))
  if (!card) throw Error('Unknown ticket ' + requested)
  console.log(intro.split('## Track A contract pass')[0].trimEnd())
  console.log('\n' + card.split('\n## Wave ')[0].trimEnd())
  process.exit(0)
}

const errors = []
const tickets = new Map()
const waves = new Map()
const playcheck = read('tools/sim_review/playcheck.py')
const done = read('docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md')
const normalized = s => s.replace(/\s+/g, '').replace(/,([)>])/g, '$1')
const heavy = 'powershell -NoProfile -File tools/heavy.ps1 '
let current = Number(intro.match(/## Wave (\d+)\n/)?.[1])

for (const raw of cards) {
  const [card, next] = raw.split('\n## Wave ')
  const id = card.match(/^### \[([A-Z0-9-]+)\] .+/)?.[1]
  const fail = msg => errors.push((id ?? card.slice(0, 40)) + ': ' + msg)
  const meta = card.match(/^- \*\*Track:\*\* ([ABC]) \| \*\*Wave:\*\* (\d+) \| \*\*Status:\*\* \[([A-Z0-9 ]+)\] \| \*\*Depends On:\*\* (.+)$/m)
  const scopes = card.match(/^- \*\*Subsystem Scope:\*\* `([^`]+)` \| \*\*Edit Scope:\*\* `([^`]+)`$/m)
  const scope = scopes?.[2]
  const entry = card.match(/^- \*\*Contract \/ Entry Points:\*\* (.+?) → (.+)$/m)
  if (!id || !meta || !scope || !entry) throw Error('Malformed ticket ' + card.slice(0, 100))
  const [, track, number, status, deps] = meta
  const wave = Number(number)
  if (wave !== current) fail('wave heading mismatch')
  if (next) current = parseInt(next, 10)
  if (tickets.has(id)) fail('duplicate ID')
  if (status === 'DONE') fail('move completed tickets to the done log')
  if (deps !== 'None') for (const dep of deps.split(', ')) {
    if (!(tickets.get(dep)?.wave < wave || (!tickets.has(dep) && done.includes('[' + dep + ']'))))
      fail('dependency must precede this wave: ' + dep)
  }
  if (!card.includes('**Hard Constraints (Bevy 0.20):** ') ||
      !card.includes('**Acceptance & Verification Gate:** ')) fail('missing constraints or acceptance')
  const paths = [...entry[1].matchAll(/`([^`]+)`/g)].map(m => m[1])
  const valid = path => resolve(root, path).startsWith(root.endsWith(sep) ? root : root + sep)
    && existsSync(resolve(root, path))
  if ((track === 'A') !== (scope === 'Architecture review')) fail('architecture scope mismatch')
  if (track !== 'A' && scope !== 'Read only') {
    if (!valid(scope)) fail('unknown scope ' + scope)
    const owned = waves.get(wave) ?? []
    for (const other of owned) {
      if ((scope + '/').startsWith(other.scope + '/') || (other.scope + '/').startsWith(scope + '/'))
        fail('scope overlaps ' + other.id)
    }
    owned.push({ id, scope })
    waves.set(wave, owned)
  }
  for (const p of paths) if (!valid(p)) fail('missing ' + p)
  const rust = paths.filter(p => p.endsWith('.rs') && valid(p)).map(p => normalized(read(p)))
  const signatures = [...entry[2].matchAll(/`([^`]+)`/g)].map(m => m[1])
  if (!signatures.length) fail('missing signature')
  if (paths[0] !== scopes[1] || !paths[0]?.endsWith('.rs') ||
      !rust[0]?.includes(normalized(signatures[0] ?? ''))) fail('primary owner does not define first signature')
  for (const sig of signatures) {
    if (!sig.includes('fn ') || !rust.some(src => src.includes(normalized(sig))))
      fail('check declaration ' + sig.slice(0, 80))
  }
  const commands = card.match(/```powershell\n([\s\S]+?)\n```/)?.[1].split('\n') ?? []
  for (const prefix of ['cargo test -p proc_A_dine01 --lib ', 'python tools/sim_review/playcheck.py ']) {
    if (!commands.some(c => c.startsWith(heavy + prefix))) fail('missing ' + prefix)
  }
  for (const cmd of commands) {
    if (!cmd.startsWith(heavy) && !cmd.startsWith('python tools/sim_review/power_town_table.py ')) fail('unwrapped command')
    if (!cmd.includes('playcheck.py')) continue
    for (const flag of cmd.match(/--[\w-]+/g) ?? []) if (!playcheck.includes('"' + flag + '"')) fail('unknown flag ' + flag)
    const scenario = cmd.match(/--scenario (\S+)/)?.[1]
    if (scenario && !valid(scenario)) fail('missing scenario ' + scenario)
  }
  tickets.set(id, { track, wave })
}
if (!tickets.size) throw Error('No tickets found')
for (const error of errors) console.error(error)
const all = [...tickets.values()]
console.log(tickets.size + ' tickets, ' + new Set(all.map(t => t.wave)).size + ' waves, ' +
  ['A', 'B', 'C'].map(k => k + '=' + all.filter(t => t.track === k).length).join(', ') +
  ', ' + errors.length + ' errors')
if (errors.length) process.exitCode = 1
