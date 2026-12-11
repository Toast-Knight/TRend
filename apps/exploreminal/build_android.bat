@echo off
setlocal EnableExtensions

cd /d "%~dp0"

if not defined ANDROID_API_LEVEL set "ANDROID_API_LEVEL=21"

if defined ANDROID_NDK_HOME (
    set "NDK_ROOT=%ANDROID_NDK_HOME%"
) else if defined ANDROID_NDK_ROOT (
    set "NDK_ROOT=%ANDROID_NDK_ROOT%"
) else if exist "%CD%\..\..\android-ndk-r27d" (
    set "NDK_ROOT=%CD%\..\..\android-ndk-r27d"
) else (
    echo ERROR: Set ANDROID_NDK_HOME or ANDROID_NDK_ROOT.
    exit /b 1
)

set "ANDROID_LINKER=%NDK_ROOT%\toolchains\llvm\prebuilt\windows-x86_64\bin\aarch64-linux-android%ANDROID_API_LEVEL%-clang.cmd"
if not exist "%ANDROID_LINKER%" (
    echo ERROR: Android linker not found: %ANDROID_LINKER%
    exit /b 1
)

where rustup >nul 2>&1
if errorlevel 1 (
    echo ERROR: rustup was not found on PATH.
    exit /b 1
)

call rustup target add aarch64-linux-android
if errorlevel 1 exit /b 1

set "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%ANDROID_LINKER%"
cargo build --release --target aarch64-linux-android
if errorlevel 1 exit /b 1

if not exist "dist\exploreminal-android-arm64" mkdir "dist\exploreminal-android-arm64"
copy /y "target\aarch64-linux-android\release\exploreminal" "dist\exploreminal-android-arm64\exploreminal" >nul
if errorlevel 1 exit /b 1

if not exist "dist\exploreminal-android-arm64\README.txt" (
    echo ERROR: dist\exploreminal-android-arm64\README.txt is missing.
    exit /b 1
)

tar -czf "dist\exploreminal-android-arm64.tar.gz" -C "dist" "exploreminal-android-arm64"
if errorlevel 1 exit /b 1

echo.
echo Android terminal package ready:
echo   dist\exploreminal-android-arm64.tar.gz
echo   dist\exploreminal-android-arm64\exploreminal
exit /b 0