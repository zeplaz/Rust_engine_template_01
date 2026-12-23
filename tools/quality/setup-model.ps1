$ErrorActionPreference = 'Stop'
$model = 'qwen3.5:9b'
$api = 'http://127.0.0.1:11434'
$exe = Join-Path $env:LOCALAPPDATA 'Programs\Ollama\ollama.exe'
$saved = @{}
foreach ($key in 'QUALITY_MODEL','QUALITY_REPLAY','OLLAMA_HOST') {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key)
}
Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    $env:OLLAMA_HOST = $api
    $env:QUALITY_MODEL = $model
    $env:QUALITY_REPLAY = $null
    $installed = Get-Command ollama.exe -ErrorAction SilentlyContinue
    if ($installed) { $exe = $installed.Source }
    if (!(Test-Path -LiteralPath $exe)) {
        $setup = Join-Path $env:TEMP ("Ollama-" + [guid]::NewGuid() + ".exe")
        try {
            Invoke-WebRequest https://ollama.com/download/OllamaSetup.exe -UseBasicParsing -OutFile $setup
            $sig = Get-AuthenticodeSignature $setup
            if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'Ollama') {
                throw 'Cannot verify Ollama installer publisher'
            }
            # Not -Wait: it also waits for the tray app the installer opens, which never closes.
            $install = Start-Process -FilePath $setup -ArgumentList '/VERYSILENT','/NORESTART' -PassThru -WindowStyle Hidden
            $null = $install.Handle   # without this, Windows PowerShell loses ExitCode
            $install.WaitForExit()
            if ($install.ExitCode) { throw "Ollama setup failed ($($install.ExitCode))" }
        } finally {
            if (Test-Path -LiteralPath $setup) { Remove-Item -LiteralPath $setup }
        }
    }
    try { Invoke-RestMethod "$api/api/version" -TimeoutSec 3 | Out-Null } catch {
        Start-Process -FilePath $exe -ArgumentList serve -WindowStyle Hidden
        for ($i=0; $i -lt 30; $i++) {
            Start-Sleep 1
            try { Invoke-RestMethod "$api/api/version" -TimeoutSec 2 | Out-Null; break } catch {
                if ($i -eq 29) { throw }
            }
        }
    }
    & $exe pull $model
    if ($LASTEXITCODE) { throw 'Model pull failed' }
    & $exe show $model
    if ($LASTEXITCODE) { throw 'Model verification failed' }
    $load = @{model=$model; stream=$false; options=@{num_ctx=16384}; keep_alive='2m'} | ConvertTo-Json
    Invoke-RestMethod "$api/api/generate" -Method Post -ContentType 'application/json' -Body $load | Out-Null
    & $exe ps
    $loaded = (Invoke-RestMethod "$api/api/ps").models | Where-Object { $_.name -eq $model }
    if (!$loaded -or !$loaded.size_vram) { throw 'No GPU allocation detected. Check Radeon drivers.' }
    node --input-type=module -e "import {draft} from './tools/quality/agent.mjs'; import fs from 'node:fs'; const dir='debug_runs/quality/model-trial'; fs.mkdirSync(dir,{recursive:true}); await draft('crates/studio_package/src/bays.rs',{focus:'PropKind and material_rgb'},dir);"
    if ($LASTEXITCODE) { throw 'Draft trial failed' }
    Write-Host 'Review debug_runs/quality/model-trial/draft.md'
} finally {
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key,$saved[$key]) }
    Pop-Location
}
