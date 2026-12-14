@echo off
setlocal EnableExtensions

rem Builds ExploreMinal for 64-bit ARM Android (for Termux) and packages it as
rem dist\exploreminal-android-arm64.tar.gz. Linux, macOS and WSL have build_android.sh.
rem Needs an Android NDK: set ANDROID_NDK_HOME, or unpack one in the TRend folder as android-ndk-*.

cd /d "%~dp0"

if not defined ANDROID_API_LEVEL set "ANDROID_API_LEVEL=21"

if defined ANDROID_NDK_HOME (
    set "NDK_ROOT=%ANDROID_NDK_HOME%"
) else if defined ANDROID_NDK_ROOT (
    set "NDK_ROOT=%ANDROID_NDK_ROOT%"
) else (
    for /d %%D in ("%~dp0..\..\android-ndk-*") do if not defined NDK_ROOT set "NDK_ROOT=%%~fD"
)
if not defined NDK_ROOT (
    echo ERROR: Set ANDROID_NDK_HOME, or unpack an NDK in the TRend folder as android-ndk-*.
    exit /b 1
)

set "NDK_BIN=%NDK_ROOT%\toolchains\llvm\prebuilt\windows-x86_64\bin"
set "ANDROID_LINKER=%NDK_BIN%\aarch64-linux-android%ANDROID_API_LEVEL%-clang.cmd"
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
set "CC_aarch64_linux_android=%ANDROID_LINKER%"
set "AR_aarch64_linux_android=%NDK_BIN%\llvm-ar.exe"
cargo build --release --target aarch64-linux-android
if errorlevel 1 exit /b 1

set "PACKAGE=dist\exploreminal-android-arm64"
if exist "%PACKAGE%" rmdir /s /q "%PACKAGE%"
mkdir "%PACKAGE%"
copy /y "target\aarch64-linux-android\release\exploreminal" "%PACKAGE%\exploreminal" >nul
if errorlevel 1 exit /b 1
copy /y "packaging\android\README.txt" "%PACKAGE%\README.txt" >nul
if errorlevel 1 exit /b 1

tar -czf "dist\exploreminal-android-arm64.tar.gz" -C "dist" "exploreminal-android-arm64"
if errorlevel 1 exit /b 1

echo.
echo Android package ready: dist\exploreminal-android-arm64.tar.gz
exit /b 0
