# Verify rust-engine-art MCP wiring (Windows)
$ErrorActionPreference = "Stop"

$Repo = if ($env:RUST_ENGINE_REPO) { $env:RUST_ENGINE_REPO } else { (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path }
$Py = if ($env:RUST_ENGINE_PYTHON) { $env:RUST_ENGINE_PYTHON } else { "python" }
$CursorDir = Join-Path $env:USERPROFILE ".cursor"
$McpJson = Join-Path $CursorDir "mcp.json"
$RepoCursor = Join-Path $Repo ".cursor\mcp.json"
$RepoClaude = Join-Path $Repo ".mcp.json"
$EnvRef = Join-Path $CursorDir "rust_engine_art_mcp.env"

$fail = 0

function Assert-Ok($cond, $msg) {
    if ($cond) { Write-Host "[ok] $msg" -ForegroundColor Green }
    else { Write-Host "[FAIL] $msg" -ForegroundColor Red; $script:fail++ }
}

Write-Host "Rust Engine Art MCP verify" -ForegroundColor Cyan
Write-Host "Repo: $Repo"

Assert-Ok ((Test-Path $Py) -or (Test-Path "$env:LOCALAPPDATA\Microsoft\WindowsApps\PythonSoftwareFoundation.Python.3.13_qbz5n2kfra8p0\python.exe")) "Python 3.13 on PATH or the Windows Store install"
Assert-Ok (Test-Path "$Repo\Cargo.toml") "Repo root"
Assert-Ok ((Test-Path $McpJson) -or (Test-Path $RepoCursor)) "Cursor mcp.json (user or repo)"
Assert-Ok (Test-Path $RepoClaude) "Claude Code .mcp.json"
if (Test-Path $EnvRef) { Write-Host "[ok] $EnvRef" -ForegroundColor Green }
else { Write-Host "[skip] $EnvRef is written by install_designer_mcp.ps1" -ForegroundColor Yellow }

foreach ($path in @($McpJson, $RepoCursor, $RepoClaude)) {
    if (Test-Path $path) {
        $cfg = Get-Content $path -Raw | ConvertFrom-Json
        Assert-Ok ($null -ne $cfg.mcpServers."rust-engine-art") "$path has rust-engine-art"
        $args = @($cfg.mcpServers."rust-engine-art".args)
        $joined = $args -join " "
        Assert-Ok ($joined -notmatch "tools/mcp") "$path does not use a forward-slash tools path"
    }
}

Push-Location "$Repo\tools\mcp\python"
try {
    $ping = & $Py -m rust_engine_mcp.cli ping 2>&1
    Assert-Ok ($LASTEXITCODE -eq 0) "CLI ping"
    $blender = & $Py -m rust_engine_mcp.cli locate-blender 2>&1 | ConvertFrom-Json
    Assert-Ok (Test-Path $blender.blender_exe) "Blender exe: $($blender.blender_exe)"
    $pytest = & $Py -m pytest tests/ -q 2>&1
    Assert-Ok ($LASTEXITCODE -eq 0) "pytest tools/mcp/python/tests"
}
finally {
    Pop-Location
}

if ($fail -gt 0) {
    Write-Host "`n$fail check(s) failed. Run: .\tools\mcp\install_designer_mcp.ps1" -ForegroundColor Yellow
    exit 1
}

Write-Host "`nAll checks passed. Restart Cursor if mcp.json changed." -ForegroundColor Green
exit 0
