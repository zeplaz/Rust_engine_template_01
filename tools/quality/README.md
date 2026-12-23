# Production checks and repository sweeps

Run from the repository root with Node 22+, Python 3.11+, Git and stable Rust. Windows examples use the shared build lock. A normal wrapped playcheck runs the same checks once before building or clearing captures. Do not nest the wrapper.

## During implementation

1. Search for the relevant Rust function before writing code. For example, run `node tools/quality/clones.mjs find "spline|catmull"`. Inspect both owners and the shared kernel before copying a protocol. Once you have a draft, run `node tools/quality/clones.mjs similar draft.rs` (or `similar -` for stdin) to list the closest existing functions by content.
2. Write the change and a focused test. For a new behavior, register a bounded fuzz harness in [targets.json](targets.json). Use a unique Cargo test filter, package and repo-relative harness path. Assert a contract independently of the function under test. Keep deterministic seeds that reproduce failures.
3. For a code-only batch run `powershell -NoProfile -File tools/heavy.ps1 python tools/quality/production.py`. Skip the separate command when running playcheck. This checks new Rust and Python clones, reruns all registered harnesses and the six role mutants, then prepares one outstanding harness request. A failing step stops the round. Run the relevant focused tests too.
4. Review reports under `debug_runs/quality/`. Reproduce any panic on unmodified code, separate invalid inputs and harness mistakes from product defects, and preserve the smallest failing case. A survivor needs an assertion or a documented equivalence review. Never change gameplay just to kill a mutant.

The first production targets exercise industrial role resolution and Studio prop/material interpretation. The role probe compiles an isolated copy with rustc, then changes one decision per build. Only an assertion failure after a passing baseline counts as a kill. The Studio target runs against the Cargo crate. The fast score in `round.json` applies only to the six selected mutations. It does not estimate workspace coverage.

## Sweep the existing tree

```powershell
node tools/quality/clones.mjs all
python tools/quality/python_clones.py --all
node tools/quality/sweep.mjs status
node tools/quality/sweep.mjs prepare 10 src/construction/
powershell -NoProfile -File tools/heavy.ps1 node tools/quality/sweep.mjs fuzz 5
powershell -NoProfile -File tools/heavy.ps1 node tools/quality/sweep.mjs mutate 1 crates/studio_package/src/
node tools/quality/sweep.mjs retry 1 crates/studio_package/src/
```

Omit the prefix to traverse the tree. Repeat a command to advance by its file count. The sweep writes a per-file checkpoint after each attempt and rebuilds `sweep/index.json`. Missing harnesses, outside-scope files, empty mutant sets and errors remain distinct. Retry requeues failed or empty results after investigation. A changed file or registered harness invalidates its checkpoint. Results are local history, not proof against unrelated dependency changes. To repeat successful sweeps after dependency changes, move the local sweep directory aside.

Rust production modules in src, crates and experiments are eligible for mutation. Build scripts, integration tests, standalone utilities and QA probes are inventoried separately. Clone scans include untracked files and exclude the documentation archive. The Rust tokenizer compares whole function bodies of at least 100 tokens after identifier normalization. Python compares AST bodies with at least 100 nodes after local-name normalization. These heuristics miss partial copies and can flag deliberately parallel functions. Inspect the largest groups first in `inventory.json` and `python_inventory.json`. Parse skips are recorded. Near copies of production Rust functions with at least 60 tokens are compared by shared six-token runs with local names removed. A new pair that is 90% alike blocks and 75% warns. Pairs that were already alike do not block when edited or moved. Record a deliberate pair with its reason in [clone_exceptions.json](clone_exceptions.json), which turns the block into a warning. This misses the same idea written differently. The normal gate only rejects increases in duplicate counts relative to HEAD or QUALITY_BASE, and newly changed Python parse failures.

## Coverage, generation and review

For the RX 7800 XT run `powershell -NoProfile -File tools/heavy.ps1 powershell -NoProfile -File tools/quality/setup-model.ps1`. This installs Ollama if missing, pulls qwen3.5:9b, checks GPU allocation and writes a Studio review draft. The script restores the previous environment. For automatic routing also run `ollama pull qwen3-coder:30b` (18 GB). Set QUALITY_MODEL explicitly for subsequent rounds. Requests use 16,384 context tokens and unload after generation to free VRAM for Bevy.

Set `QUALITY_MODEL=auto` to route by task.

- **Test cases, qwen3.5:9b.** For public functions that take and return plain values (text, integers, bool, unit enums) the model returns inputs and expected results as JSON. [cases.mjs](cases.mjs) validates each value and writes it into a fixed template. The cases then run against the real functions, using the whole file if it builds without its crate and otherwise each function copied verbatim with the file's scalar constants and unit enums. Code that mentions files, processes, the network, the environment or unsafe is never run. Cases that disagree or panic are listed for review in draft.md and left out of its test. Cases for functions that cannot be run go in a separate unchecked block. The model reads the same source it is testing, so agreement guards against later changes and does not prove the behavior is right.
- **Whole new harnesses, qwen3-coder:30b.** Used when a file has no such functions. With less than 20 GB of memory free only prompt.txt is written, and a later prepare tries again.
- **Repairs.** They start on 9B and move to 30B after two failed repairs of the same check. A failed repair means the check failed again after the source or harness changed following a model draft. A pass resets the count.

Set `QUALITY_MODEL=qwen3-coder:30b` to force the larger model, for example for cross-module contracts. It leaves under 2 GB of system memory free, so run every model-backed command through `tools/heavy.ps1`. Review persistent failures by hand. The rules are in [routing.mjs](routing.mjs).

Set `QUALITY_COVERAGE` to an LLVM coverage export JSON from the current checkout to prioritize uncovered region entries. For example, with cargo-llvm-cov installed, run the following.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo llvm-cov -p studio_package --json --output-path debug_runs/quality/coverage.json
$env:QUALITY_COVERAGE = 'debug_runs/quality/coverage.json'
node tools/quality/sweep.mjs prepare 3 crates/studio_package/src/
```

Without a model, each request writes prompt.txt for the coding agent. Set `QUALITY_MODEL` to an installed local Ollama model to generate draft.md via loopback. Source excerpts, existing harnesses and diagnostics are sent only to that local endpoint. Review the draft, integrate it as a test, register it, then rerun. Failures generate repair prompts with actual diagnostics. Model-written Rust is never executed automatically. Only template-rendered case values are. The role probe accepts bounded model-generated input strings as byte arrays and records them in round.json. To replay, copy that report and set `QUALITY_REPLAY` to the copy before rerunning. Clear the variables after use. Coverage entries describe the supplied run only.

## Extended mutation

Install once with `powershell -NoProfile -File tools/heavy.ps1 cargo install cargo-mutants --locked`. Set `QUALITY_MUTATION_BATCH=1` to advance one full source file per production round. File counts bound scope, not runtime. For a diff run `powershell -NoProfile -File tools/heavy.ps1 node tools/quality/changed.mjs` after staging new files. Set `QUALITY_BASE` to the comparison commit for committed changes. The manual Production quality workflow also offers this diff pass.

Score is caught divided by caught plus missed. Build failures are excluded, timeouts fail, and zero viable mutants never pass. The threshold is 80% or 90% with `QUALITY_INTEGRITY=1` for data-integrity batches. Record survivors and review empty files separately. One worker runs at a time. CI runs the fast production round on push and pull request, then publishes JSON inventories. Check the tooling itself with `node --test tools/quality/quality.test.mjs`.
