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
# Free memory a job needs before it starts (GB); a game or build on top of a nearly full machine
# froze it (12-05, 12-06, no crash dump). Override with HEAVY_MIN_FREE_GB.
$MinFreeGb = if ($env:HEAVY_MIN_FREE_GB) { [double]$env:HEAVY_MIN_FREE_GB } else { 5.0 }
# One line per job start / end, so a freeze can be matched to the job that was running.
$Log = Join-Path $PSScriptRoot '..\debug_runs\heavy_jobs.log'
function Write-HeavyLog([string]$what) {
    try {
        $free = [math]::Round((Get-FreeGb), 1)
        $line = '{0:yyyy-MM-dd HH:mm:ss} pid={1} free={2}GB {3}' -f (Get-Date), $PID, $free, $what
        New-Item -ItemType Directory -Force (Split-Path $Log) | Out-Null
        Add-Content -Path $Log -Value $line -Encoding utf8
    } catch {}
}
function Get-FreeGb {
    try {
        return (Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).FreePhysicalMemory / 1MB
    } catch {
        # Restricted runners may read available memory but lack WMI access.
        Add-Type -AssemblyName Microsoft.VisualBasic -ErrorAction Stop
        return (New-Object Microsoft.VisualBasic.Devices.ComputerInfo -ErrorAction Stop).AvailablePhysicalMemory / 1GB
    }
}
$m = New-Object System.Threading.Mutex($false, 'Global\RustEngineTemplate01_Heavy')
$got = $false
$code = 1
try {
    try { $got = $m.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $got = $true }
    if (-not $got) {
        Write-Host "[heavy] waiting for another build / playtest to finish..."
        try { $got = $m.WaitOne() } catch [System.Threading.AbandonedMutexException] { $got = $true }
    }
    # Wait (quietly, up to 10 min) for memory: another app or a dying game may still hold it.
    $waited = 0
    while ((Get-FreeGb) -lt $MinFreeGb -and $waited -lt 600) {
        if ($waited -eq 0) { Write-Host ("[heavy] waiting for {0} GB free memory ({1:N1} GB now)..." -f $MinFreeGb, (Get-FreeGb)) }
        Start-Sleep -Seconds 10; $waited += 10
    }
    Write-HeavyLog ("start " + ($Cmd -join ' '))
    $exe = $Cmd[0]
    $rest = @(); if ($Cmd.Count -gt 1) { $rest = $Cmd[1..($Cmd.Count - 1)] }
    & $exe @rest
    $code = $LASTEXITCODE
    Write-HeavyLog ("end exit=$code " + ($Cmd -join ' '))
} finally {
    if ($got) { $m.ReleaseMutex() }
    $m.Dispose()
}
exit $code
