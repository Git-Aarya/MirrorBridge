# MirrorBridge — Android Companion + LSPosed Module Build Helper
param(
    [switch]$Install
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

if (-not $env:ANDROID_HOME -and (Test-Path "$env:LOCALAPPDATA\Android\Sdk")) {
    $env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
}
if (-not $env:JAVA_HOME -and (Test-Path "C:\Program Files\Android\Android Studio\jbr")) {
    $env:JAVA_HOME = "C:\Program Files\Android\Android Studio\jbr"
}

$Gradle = Get-Command gradle -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $Gradle) {
    $Gradle = Get-ChildItem "$env:USERPROFILE\.gradle\wrapper\dists" -Recurse -Filter "gradle.bat" -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $Gradle) {
    throw "Gradle not found. Install Gradle 8.x or open the project in Android Studio."
}

Write-Host "==> Building Android Companion APK..."
Push-Location "$Root\mobile\android"
& $Gradle testDebugUnitTest assembleDebug
Pop-Location

Write-Host "==> Building Android LSPosed Module APK..."
Push-Location "$Root\mobile\android-lsposed"
& $Gradle testDebugUnitTest assembleDebug
Pop-Location

$CompanionApk = "$Root\mobile\android\app\build\outputs\apk\debug\app-debug.apk"
$LsposedApk = "$Root\mobile\android-lsposed\app\build\outputs\apk\debug\app-debug.apk"
Write-Host "Companion APK: $CompanionApk"
Write-Host "LSPosed APK:   $LsposedApk"

if ($Install) {
    $Adb = "$env:ANDROID_HOME\platform-tools\adb.exe"
    & $Adb install -r $CompanionApk
    Write-Host "Installed MirrorBridge Companion onto connected Android device."
}
