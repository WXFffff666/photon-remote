@echo off
REM ============================================================
REM  Photon Remote smoke test script
REM
REM  One-shot verification, mirrors GitHub Actions CI:
REM    rust fmt/clippy/test -> lintDebug -> assembleDebug
REM    -> testDebugUnitTest -> assembleRelease -> APK native lib check
REM  Exit code 0 = all passed; 1 = any failure (CI friendly).
REM
REM  Usage: tools\smoke.bat
REM  Test report: app\build\reports\tests\testDebugUnitTest\index.html
REM  Note: ASCII output only (cmd code-page safe). UTF-8 Chinese
REM  literals in .bat break parsing on GBK consoles.
REM ============================================================
setlocal

REM ---------- build environment (same as project docs) ----------
if not defined JAVA_HOME set "JAVA_HOME=C:\Program Files\Microsoft\jdk-17.0.20.8-hotspot"
REM Android SDK: ANDROID_HOME 可能指向已失效的路径（历史遗留），逐级回退到真实存在的目录。
REM AGP 会优先信任 ANDROID_HOME 环境变量，指向不存在的目录会直接失败，所以必须先校验。
if defined ANDROID_HOME if not exist "%ANDROID_HOME%\platforms" set "ANDROID_HOME="
if not defined ANDROID_HOME if exist "%LOCALAPPDATA%\Android\Sdk\platforms" set "ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk"
if not defined ANDROID_HOME if exist "D:\Android\Sdk\platforms" set "ANDROID_HOME=D:\Android\Sdk"
if not defined ANDROID_HOME (
    echo [smoke] [FAIL] Android SDK not found. Set ANDROID_HOME or sdk.dir in local.properties.
    exit /b 1
)
set "ANDROID_SDK_ROOT=%ANDROID_HOME%"
if not defined CARGO_HOME set "CARGO_HOME=C:\Users\%USERNAME%\.cargo"
set "PATH=%CARGO_HOME%\bin;%PATH%"

REM project root = parent of this script's directory
set "PROJECT_ROOT=%~dp0.."
set "GRADLEW=%PROJECT_ROOT%\gradlew.bat"
set "RUST_DIR=%PROJECT_ROOT%\native\ir-core"

echo [smoke] JAVA_HOME=%JAVA_HOME%
echo [smoke] ANDROID_HOME=%ANDROID_HOME%
echo [smoke] CARGO_HOME=%CARGO_HOME%
echo [smoke] project root=%PROJECT_ROOT%

REM ---------- 1/6 rust fmt ----------
echo.
echo [smoke] == [1/7] cargo fmt --check ==
pushd "%PROJECT_ROOT%"
cargo fmt --check
if errorlevel 1 (
    echo [smoke] [FAIL] cargo fmt --check failed. Run: cargo fmt
    popd
    exit /b 1
)
echo [smoke] [PASS] cargo fmt

REM ---------- 2/6 rust clippy ----------
echo.
echo [smoke] == [2/7] cargo clippy -D warnings ==
cargo clippy --all-targets --locked -- -D warnings
if errorlevel 1 (
    echo [smoke] [FAIL] cargo clippy failed, see log above.
    popd
    exit /b 1
)
echo [smoke] [PASS] cargo clippy

REM ---------- 3/6 rust tests ----------
echo.
echo [smoke] == [3/7] cargo test ==
cargo test --locked
if errorlevel 1 (
    echo [smoke] [FAIL] cargo test failed, see log above.
    popd
    exit /b 1
)
popd
echo [smoke] [PASS] cargo test

REM ---------- 4/6 lint + debug build ----------
echo.
echo [smoke] == [4/7] lintDebug + assembleDebug ==
call "%GRADLEW%" :app:lintDebug :app:assembleDebug
if errorlevel 1 (
    echo [smoke] [FAIL] lintDebug/assembleDebug failed. Lint report: app\build\reports\lint-results-debug.html
    exit /b 1
)
echo [smoke] [PASS] lintDebug + assembleDebug

REM ---------- 5/6 unit tests (includes Rust<->Kotlin parity) ----------
echo.
echo [smoke] == [5/7] testDebugUnitTest ==
call "%GRADLEW%" :app:testDebugUnitTest
if errorlevel 1 (
    echo [smoke] [FAIL] testDebugUnitTest has failures, report: app\build\reports\tests\testDebugUnitTest\index.html
    exit /b 1
)
echo [smoke] [PASS] testDebugUnitTest

REM ---------- 6/7 release build + native lib check ----------
echo.
echo [smoke] == [6/7] assembleRelease + Rust engine integrity ==
call "%GRADLEW%" :app:assembleRelease
if errorlevel 1 (
    echo [smoke] [FAIL] assembleRelease failed, see log above.
    exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -Command "& '%PROJECT_ROOT%\tools\verify-release-apk.ps1'; exit $LASTEXITCODE"
if errorlevel 1 (
    echo [smoke] [FAIL] release APK Rust engine verification failed.
    exit /b 1
)
echo [smoke] [PASS] assembleRelease + Rust engine integrity

REM ---------- 7/7 instrumented tests on emulator (skipped when absent) ----------
echo.
echo [smoke] == [7/7] connectedDebugAndroidTest (needs a running emulator/device) ==
"%ANDROID_HOME%\platform-tools\adb.exe" devices 2>nul | findstr /R /C:"emulator-" /C:"	device$" >nul
if errorlevel 1 (
    echo [smoke] [SKIP] no device/emulator attached - JVM + APK checks already passed
) else (
    call "%GRADLEW%" :app:connectedDebugAndroidTest
    if errorlevel 1 (
        echo [smoke] [FAIL] instrumented tests failed, report: app\build\reports\androidTests\connected\debug\index.html
        exit /b 1
    )
    echo [smoke] [PASS] connectedDebugAndroidTest
)

REM ---------- summary ----------
echo.
echo ============================================================
echo [smoke] ALL PASSED
echo         cargo fmt + clippy + test
echo         lintDebug + assembleDebug + testDebugUnitTest
echo         assembleRelease + Rust engine integrity
echo ============================================================
exit /b 0
