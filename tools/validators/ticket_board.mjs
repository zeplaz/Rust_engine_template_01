// Run with Node from any directory. No packages, Git state or simulation outputs needed.
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve, sep } from 'node:path'

const root = fileURLToPath(new URL('../../', import.meta.url))
const read = path => readFileSync(resolve(root, path), 'utf8').replaceAll('\r', '')
const board = read('src/dev/coder_todos_v1.md')
const [intro, ...cards] = board.split(/(?=^### \[)/m)
const requested = process.argv[2]
if (requested && !['--astra', '--audit-a', '--queue', '--next'].includes(requested)) {
  const card = cards.find(c => c.startsWith('### [' + requested + '] '))
  if (!card) throw Error('Unknown ticket ' + requested)
  if (!process.argv.includes('--brief')) console.log(intro.split('## Track A contract pass')[0].trimEnd())
  console.log(card.split('\n## Wave ')[0].trimEnd())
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
  const scopes = card.match(/^- \*\*Subsystem Scope:\*\* `([^`]+)` \| \*\*Edit Scope:\*\* `([^`]+(?:`, `[^`]+)*)`$/m)
  const scope = scopes?.[2]
  const entry = card.match(/^- \*\*Contract \/ Entry Points:\*\* (.+?) → (.+)$/m)
  if (!id || !meta || !scope || !entry) throw Error('Malformed ticket ' + card.slice(0, 100))
  const [, track, number, status, deps] = meta
  const wave = Number(number)
  if (wave !== current) fail('wave heading mismatch')
  if (next) {
    current = parseInt(next, 10)
    if (current <= wave) fail('wave headings must increase')
  }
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
    const owned = waves.get(wave) ?? []
    for (const path of scope.split('`, `')) {
      if (!valid(path)) fail('unknown scope ' + path)
      for (const other of owned) {
        if ((path + '/').startsWith(other.scope + '/') || (other.scope + '/').startsWith(path + '/'))
          fail('scope overlaps ' + other.id)
      }
      owned.push({ id, scope: path })
    }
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
  const resume = card.match(/^- \*\*Resume when:\*\* (.+)$/m)?.[1]
  const prep = card.match(/^- \*\*Worker prep:\*\* (.+)$/m)?.[1]
  const decision = card.match(/^- \*\*Decision needed:\*\* (.+)$/m)?.[1]
  if ((prep || decision) && track !== 'A') fail('only A cards use contract routing')
  if ((prep && decision) || (card.match(/^- \*\*(Worker prep|Decision needed):/gm) ?? []).length > Number(!!(prep || decision)))
    fail('use one nonempty contract routing line')
  const review = card.match(/^- \*\*(Decision|Hold) \(\d{4}-\d{2}-\d{2}\):\*\* .+/m)?.[1]
  const pickup = card.match(/^- \*\*Pickup priority:\*\* (\d+)$/m)?.[1]
  if (card.includes('**Pickup priority:**') && pickup === undefined) fail('invalid pickup priority')
  tickets.set(id, { track, wave, status, deps, scope, resume, prep, decision, review, pickup: pickup === undefined ? Infinity : Number(pickup), title: card.split('\n', 1)[0].split('] ')[1] })
}
if (!tickets.size) throw Error('No tickets found')
for (const error of errors) console.error(error)
const all = [...tickets.values()]
console.log(tickets.size + ' tickets, ' + new Set(all.map(t => t.wave)).size + ' waves, ' +
  ['A', 'B', 'C'].map(k => k + '=' + all.filter(t => t.track === k).length).join(', ') +
  ', ' + errors.length + ' errors')
if (errors.length) process.exitCode = 1
else if (requested) {
  const counts = new Map()
  // An explicit operator pickup priority changes only the shortlist, never dependency gates.
  const ordered = requested === '--next'
    ? [...tickets].sort((a, b) => (a[1].pickup - b[1].pickup) || (a[1].wave - b[1].wave))
    : tickets
  for (const [id, t] of ordered) {
    const waiting = t.deps.split(', ').filter(dep => tickets.has(dep))
    // Account for all A parents, even when the pickup queue suppresses them.
    if (requested === '--audit-a') {
      if (t.track !== 'A') continue
      const state = t.decision ? 'Requested' : t.prep ? 'Prep' : t.review ?? 'Unreviewed'
      counts.set(state, (counts.get(state) ?? 0) + 1)
      const gate = waiting.length ? 'needs ' + waiting.join(', ') : t.resume ? 'resume condition' : t.status
      console.log(`W${t.wave} ${id} | ${state} | ${gate} | ${t.title}`)
      continue
    }
    let lane
    let action = 'held'
    if (waiting.length) action = 'needs ' + waiting.join(', ')
    else if (t.resume) action = 'wait for evidence or review'
    else if (['IN CODE', 'CODE READY', 'REVIEW'].includes(t.status)) {
      lane = 'C'
      action = 'verify only'
    } else if (['OPEN', 'PARTIAL', 'REOPENED', 'PLANNING', 'PROPOSED'].includes(t.status)) {
      const planning = ['PLANNING', 'PROPOSED'].includes(t.status)
      if (t.track === 'A') {
        if (t.review !== 'Hold' || t.decision || t.prep) {
          lane = t.decision ? 'Astra' : t.prep || !t.review ? 'Prep' : 'C'
          action = t.decision ? 'decision only' : lane === 'Prep' ? 'read-only prep' : 'verify only'
        }
      } else if (planning) action = 'planning only'
      else {
        lane = t.track
        action = t.scope === 'Read only' ? 'read only' : 'scoped work in ' + t.scope.replaceAll('`', '')
      }
    }
    const label = `W${t.wave} ${t.track} ${id} [${t.status}]`
    if (requested === '--queue') {
      console.log(`${label} | ${action} | ${t.title}${t.resume ? ' | ' + t.resume : ''}`)
      continue
    }
    if (!lane || (requested === '--astra' && lane !== 'Astra')) continue
    // Evidence-only work must not crowd out editable worker tasks.
    const group = lane === 'C' && !action.startsWith('scoped work') ? 'Evidence' : lane
    const count = counts.get(group) ?? 0
    counts.set(group, count + 1)
    if (requested === '--next' && count >= 3) continue
    console.log(`${lane} | ${label} | ${action} | ${t.decision ?? t.prep ?? t.title}`)
  }
  if (requested === '--audit-a') {
    console.log(['Decision', 'Hold', 'Requested', 'Prep', 'Unreviewed'].map(k => k + '=' + (counts.get(k) ?? 0)).join(', '))
  } else if (requested !== '--queue') console.log('Ready Astra decisions: ' + (counts.get('Astra') ?? 0))
}
