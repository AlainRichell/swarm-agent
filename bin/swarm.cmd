@echo off
setlocal
set "DIR=%~dp0.."
for %%I in ("%DIR%") do set "SWARM_DIR=%%~fI"
if defined PYTHONPATH (
  set "PYTHONPATH=%SWARM_DIR%;%PYTHONPATH%"
) else (
  set "PYTHONPATH=%SWARM_DIR%"
)
if defined SWARM_PYTHON (
  set "SWARM_EXE=%SWARM_PYTHON%"
) else (
  set "SWARM_EXE=python"
)
"%SWARM_EXE%" -m swarm %*
exit /b %ERRORLEVEL%
