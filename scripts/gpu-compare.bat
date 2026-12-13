@echo off
setlocal EnableExtensions

rem Times TRend's work on the CPU and on the graphics card and saves a report:
rem gpu-compare-report.txt, in the repository's root folder.

set "REPO_ROOT=%~dp0.."
set "REPORT=%REPO_ROOT%\gpu-compare-report.txt"
set "CARGO=cargo"
where cargo >nul 2>&1
if errorlevel 1 if exist "%USERPROFILE%\.cargo\bin\cargo.exe" set "CARGO=%USERPROFILE%\.cargo\bin\cargo.exe"

echo ========================================
echo        TRend CPU and GPU comparison
echo ========================================
echo.
echo Building the comparison (the first time takes a few minutes)...
pushd "%REPO_ROOT%\adapters\gpu"
"%CARGO%" build --release --all-features --example compare
if errorlevel 1 (
    popd
    echo.
    echo The build failed. The messages above say why.
    pause
    exit /b 1
)

echo.
echo Noting this machine...
> "%REPORT%" echo TRend CPU and GPU comparison report
>> "%REPORT%" echo Made %DATE% %TIME%
>> "%REPORT%" echo.
powershell -NoProfile -Command "$o = Get-CimInstance Win32_OperatingSystem; 'Windows: ' + $o.Caption + ' ' + $o.Version" >> "%REPORT%"
powershell -NoProfile -Command "Get-CimInstance Win32_Processor | ForEach-Object { 'CPU: ' + $_.Name.Trim() + ', ' + $_.NumberOfCores + ' cores, ' + $_.NumberOfLogicalProcessors + ' threads' }" >> "%REPORT%"
powershell -NoProfile -Command "'Memory: ' + [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB) + ' GB'" >> "%REPORT%"
powershell -NoProfile -Command "Get-CimInstance Win32_VideoController | ForEach-Object { 'Graphics: ' + $_.Name + ' (driver ' + $_.DriverVersion + ')' }" >> "%REPORT%"
>> "%REPORT%" echo.

echo Running the comparison (about a minute; keep other heavy programs closed)...
"%CARGO%" run --quiet --release --all-features --example compare >> "%REPORT%" 2>&1
set "RESULT=%ERRORLEVEL%"
popd

echo.
type "%REPORT%"
echo.
if not "%RESULT%"=="0" echo The comparison stopped with an error; the report has what it printed.
echo The report is saved as:
echo   %REPORT%
pause
