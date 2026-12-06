# One heavy job at a time on this machine (16 GB): every cargo build / check / test and every
# playcheck / game run goes through here when several agent sessions share the checkout.
#
#   powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
#   powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --release --scene dam
#
# A named system mutex, not a lock file: if the holder dies the OS frees it, so a crashed session
# never blocks the others. Waiters print one line, then block silently (no polling output).
# Cargo is capped at 8 jobs so a build leaves memory for the editor and the game window.
# No param block: $args passes flags such as -p / --lib / -- through untouched (a leading `--`
# separator, if given, is dropped).
$Cmd = @($args)
if ($Cmd.Count -gt 0 -and $Cmd[0] -eq '--') { $Cmd = @($Cmd | Select-Object -Skip 1) }
if ($Cmd.Count -eq 0) { Write-Error "usage: heavy.ps1 <command> [args...]"; exit 2 }
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '8' }
$m = New-Object System.Threading.Mutex($false, 'Global\RustEngineTemplate01_Heavy')
$got = $false
$code = 1
try {
    try { $got = $m.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $got = $true }
    if (-not $got) {
        Write-Host "[heavy] waiting for another build / playtest to finish..."
        try { $got = $m.WaitOne() } catch [System.Threading.AbandonedMutexException] { $got = $true }
    }
    $exe = $Cmd[0]
    $rest = @(); if ($Cmd.Count -gt 1) { $rest = $Cmd[1..($Cmd.Count - 1)] }
    & $exe @rest
    $code = $LASTEXITCODE
} finally {
    if ($got) { $m.ReleaseMutex() }
    $m.Dispose()
}
exit $code
