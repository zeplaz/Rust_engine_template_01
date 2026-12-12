@echo off
setlocal EnableExtensions
rem Windows stdio launcher for Cursor MCP (BUILD-READ / designer-mcp lane)
cd /d "%~dp0..\python"
if not defined RUST_ENGINE_REPO (
  set "RUST_ENGINE_REPO=%~dp0..\..\.."
)
set PYTHONUNBUFFERED=1
set PYTHONIOENCODING=utf-8
set PYTHONUTF8=1
rem Python: RUST_ENGINE_PYTHON, else the one on PATH that has the server's packages (fastmcp,
rem Pillow), else the Store 3.13 install. The Store python first broke start-up on machines where
rem only the PATH python had the packages.
if not defined RUST_ENGINE_PYTHON (
  python -c "import mcp, PIL" >nul 2>&1 && set "RUST_ENGINE_PYTHON=python"
)
if not defined RUST_ENGINE_PYTHON (
  if exist "%LOCALAPPDATA%\Microsoft\WindowsApps\PythonSoftwareFoundation.Python.3.13_qbz5n2kfra8p0\python.exe" (
    set "RUST_ENGINE_PYTHON=%LOCALAPPDATA%\Microsoft\WindowsApps\PythonSoftwareFoundation.Python.3.13_qbz5n2kfra8p0\python.exe"
  ) else (
    set "RUST_ENGINE_PYTHON=python"
  )
)
"%RUST_ENGINE_PYTHON%" -u -m rust_engine_mcp.server
