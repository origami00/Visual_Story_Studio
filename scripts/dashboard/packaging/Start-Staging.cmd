@echo off
setlocal
set "VSS_DASHBOARD_PWSH=%ProgramFiles%\PowerShell\7\pwsh.exe"
if not exist "%VSS_DASHBOARD_PWSH%" (
    where.exe pwsh.exe >nul 2>&1
    if errorlevel 1 (
        echo PowerShell 7 is required to launch VSS Dashboard Staging.
        pause
        exit /b 1
    )
    set "VSS_DASHBOARD_PWSH=pwsh.exe"
)
"%VSS_DASHBOARD_PWSH%" -NoLogo -NoProfile -File "%~dp0scripts\dashboard\start-dashboard.ps1" -Environment Staging
set "VSS_DASHBOARD_RESULT=%ERRORLEVEL%"
if not "%VSS_DASHBOARD_RESULT%"=="0" pause
exit /b %VSS_DASHBOARD_RESULT%
