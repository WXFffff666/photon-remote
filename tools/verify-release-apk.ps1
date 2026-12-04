#!/usr/bin/env pwsh
<#
.SYNOPSIS
    验证 release APK 里 Rust 红外引擎的真实可用性（不依赖设备）。

.DESCRIPTION
    instrumented test 只能跑 debug 变体，而 R8 混淆、资源收缩、LTO/strip 这些
    **只在 release 生效**的环节恰恰是 JNI 最容易断的地方。本脚本对 release 产物做
    确定性检查，把"release 里 Rust 引擎还活着"变成可自动化的结论：

      1. APK 内含目标 ABI 的 libphoton_ir_core.so
      2. .so 导出了全部 7 个 JNI 符号（LTO/strip 后仍可见）
      3. dex 里 NativeIrBridge 类名与方法名未被 R8 重命名
      4. mapping.txt 确认该类的混淆映射是恒等（类名不变）
      5. .so 的 ELF 架构与所在 ABI 目录一致（防止打错架构）

.PARAMETER ApkPath
    release APK 路径，默认取 app/build/outputs/apk/release/ 下最新的。

.PARAMETER MappingPath
    R8 mapping 文件，默认 app/build/outputs/mapping/release/mapping.txt。

.EXAMPLE
    pwsh -File tools/verify-release-apk.ps1
#>
[CmdletBinding()]
param(
    [string]$ApkPath,
    [string]$MappingPath
)

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot

if (-not $ApkPath) {
    $found = Get-ChildItem "$projectRoot/app/build/outputs/apk/release/PhotonRemote-release-v*.apk" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $found) {
        Write-Host "[verify] FAIL: 未找到 release APK，请先执行 :app:assembleRelease" -ForegroundColor Red
        exit 1
    }
    $ApkPath = $found.FullName
}

if (-not $MappingPath) {
    $MappingPath = "$projectRoot/app/build/outputs/mapping/release/mapping.txt"
}

# ABI 目录 → .so 期望的 ELF 机器类型
$expectedMachine = @{
    'arm64-v8a'   = 183   # EM_AARCH64
    'armeabi-v7a' = 40    # EM_ARM
    'x86_64'      = 62    # EM_X86_64
}

# JNI 函数名：Java_<包路径>_<类名>_<方法名>
$requiredSymbols = @(
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeEncode'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeFrequency'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeRepeatIntervalMs'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildPcm'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildRleFrame'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeDecodeRleFrame'
    'Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeCoreVersion'
)

Write-Host "[verify] APK: $ApkPath"
$failures = 0
function Fail($msg) {
    Write-Host "[verify] FAIL: $msg" -ForegroundColor Red
    $script:failures++
}
function Ok($msg) {
    Write-Host "[verify]   ok: $msg" -ForegroundColor Green
}

# ---------- 1. APK 内是否有 .so ----------
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($ApkPath)
try {
    $soEntries = @($zip.Entries | Where-Object { $_.FullName -match '^lib/([^/]+)/libphoton_ir_core\.so$' })
    if ($soEntries.Count -eq 0) {
        Fail "APK 内没有 libphoton_ir_core.so（Rust 引擎未打包）"
    } else {
        foreach ($e in $soEntries) {
            $abi = [regex]::Match($e.FullName, '^lib/([^/]+)/').Groups[1].Value
            Ok "打包 $abi ($([math]::Round($e.Length/1KB))KB)"
        }
    }

    # 至少要有主流 ARM 架构：x86_64 只是模拟器用
    foreach ($required in @('arm64-v8a', 'armeabi-v7a')) {
        if (-not ($soEntries | Where-Object { $_.FullName -eq "lib/$required/libphoton_ir_core.so" })) {
            Fail "缺少 $required 的 libphoton_ir_core.so（真机无法使用 Rust 引擎）"
        }
    }

    # ---------- 2. 导出符号 ----------
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("photon-verify-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp -Force | Out-Null
    foreach ($e in $soEntries) {
        $abi = [regex]::Match($e.FullName, '^lib/([^/]+)/').Groups[1].Value
        $dest = Join-Path $tmp "$abi.so"
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dest, $true)

        $bytes = [System.IO.File]::ReadAllBytes($dest)
        # ELF 头：magic + e_machine（offset 18，小端）
        if ($bytes.Length -lt 20 -or $bytes[0] -ne 0x7F -or $bytes[1] -ne 0x45) {
            Fail "$abi 的 .so 不是合法 ELF"
            continue
        }
        $machine = [BitConverter]::ToUInt16($bytes, 18)
        if ($expectedMachine.ContainsKey($abi) -and $machine -ne $expectedMachine[$abi]) {
            Fail "$abi 的 .so 架构不匹配（e_machine=$machine，期望 $($expectedMachine[$abi]))"
        } else {
            Ok "$abi ELF 架构正确 (e_machine=$machine)"
        }

        # 符号表里找 JNI 导出名（release 用 strip=symbols，动态符号仍保留）
        $text = [System.Text.Encoding]::ASCII.GetString($bytes)
        $missing = @($requiredSymbols | Where-Object { -not $text.Contains($_) })
        if ($missing.Count -gt 0) {
            Fail "$abi 缺少 JNI 符号: $($missing -join ', ')"
        } else {
            Ok "$abi 全部 7 个 JNI 符号已导出"
        }
    }
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
finally {
    $zip.Dispose()
}

# ---------- 3. R8 mapping：类名未变 ----------
if (Test-Path $MappingPath) {
    $map = Get-Content $MappingPath -Encoding UTF8
    $entry = $map | Select-String -Pattern '^com\.photon\.remote\.ir\.nativecore\.NativeIrBridge -> (.+):$' |
        Select-Object -First 1
    if (-not $entry) {
        Fail "mapping.txt 里找不到 NativeIrBridge（可能已被整体裁掉）"
    } else {
        $mapped = [regex]::Match($entry.Line, '-> (.+):$').Groups[1].Value
        if ($mapped -ne 'com.photon.remote.ir.nativecore.NativeIrBridge') {
            Fail "NativeIrBridge 被 R8 重命名为 $mapped —— JNI 符号查找会失败并静默回退 Kotlin"
        } else {
            Ok "NativeIrBridge 类名未被重命名"
        }
    }
} else {
    Fail "找不到 mapping.txt: $MappingPath"
}

# ---------- 4. dex 里 native 方法名未被改 ----------
# 不解析 mapping 的原因：R8 对 `private external` 方法通常直接保留原名，
# 这类方法根本不出现在 mapping 里，用 mapping 判断会漏报。
# 直接读 dex 的 method_ids 才是"JVM 实际看到的名字"。
$dexFiles = @()
$zip2 = [System.IO.Compression.ZipFile]::OpenRead($ApkPath)
try {
    $dexEntries = @($zip2.Entries | Where-Object { $_.FullName -match '^classes\d*\.dex$' } |
        Sort-Object { $_.FullName })
    $dexTmp = Join-Path ([System.IO.Path]::GetTempPath()) ("photon-dex-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $dexTmp -Force | Out-Null
    foreach ($e in $dexEntries) {
        $dest = Join-Path $dexTmp $e.FullName
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dest, $true)
        $dexFiles += $dest
    }

    $nativeNames = @('nativeEncode', 'nativeFrequency', 'nativeRepeatIntervalMs',
                     'nativeBuildPcm', 'nativeBuildRleFrame', 'nativeDecodeRleFrame', 'nativeCoreVersion')
    $dexText = ($dexFiles | ForEach-Object { [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($_)) }) -join "`n"

    $missingNative = @($nativeNames | Where-Object { -not $dexText.Contains($_) })
    if ($missingNative.Count -gt 0) {
        Fail "dex 中缺少 native 方法: $($missingNative -join ', ')"
    } else {
        Ok "dex 中 7 个 native 方法名完整"
    }
    if (-not $dexText.Contains('com/photon/remote/ir/nativecore/NativeIrBridge')) {
        Fail "dex 中找不到 NativeIrBridge 类描述符（JNI 符号将无法匹配）"
    } else {
        Ok "dex 中 NativeIrBridge 类描述符完整"
    }
    Remove-Item $dexTmp -Recurse -Force -ErrorAction SilentlyContinue
}
finally {
    $zip2.Dispose()
}

Write-Host ""
if ($failures -gt 0) {
    Write-Host "[verify] FAILED: $failures 项检查未通过" -ForegroundColor Red
    exit 1
}
Write-Host "[verify] PASSED: release APK 的 Rust 引擎完整可用" -ForegroundColor Green
exit 0
