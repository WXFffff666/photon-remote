<#
.SYNOPSIS
    模拟器 UI 巡检辅助：dump 当前界面、截图、列出可点节点。
    用于系统性地走查每个屏幕，而不是靠人工记忆坐标。
#>
[CmdletBinding()]
param(
    [string]$Tag = "ui",
    [switch]$Screenshot,
    [switch]$Text,
    [switch]$Clickable
)
$adb = "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe"
if (-not (Test-Path $adb)) { $adb = "C:\Users\$env:USERNAME\AppData\Local\Android\Sdk\platform-tools\adb.exe" }
$out = "$env:TEMP\photon-ui-$Tag.xml"
& $adb shell uiautomator dump /sdcard/ui.xml *> $null
& $adb shell cat /sdcard/ui.xml 2>$null | Out-File $out -Encoding UTF8
if ($Screenshot) {
    & $adb exec-out screencap -p > "$env:TEMP\photon-$Tag.png"
    Write-Host "screenshot: $env:TEMP\photon-$Tag.png"
}
try { [xml]$xml = Get-Content $out -Raw -Encoding UTF8 } catch { Write-Host "XML parse failed"; exit 1 }
if ($Text) {
    Write-Host "--- text nodes ---"
    $xml.SelectNodes("//node[@text!='']") | ForEach-Object { "'$($_.text)' @ $($_.bounds) enabled=$($_.enabled)" }
}
if ($Clickable) {
    Write-Host "--- clickable nodes ---"
    $xml.SelectNodes("//node[@clickable='true']") | ForEach-Object { "$($_.class) '$($_.text)' @ $($_.bounds) enabled=$($_.enabled)" }
}
