# Builds Tin Pan for Android: Tin Pan's own code (crates/tinpan-mobile) for phones (arm64) and the
# emulator (x86_64), then the debug APKs in app\build\outputs\apk\debug: app-arm64-v8a-debug.apk for
# phones, app-x86_64-debug.apk for the emulator, and app-universal-debug.apk with both.
# With -Release, the release APKs instead (app\build\outputs\apk\release), signed with the release key when
# TINPAN_ANDROID_KEYSTORE and its passwords are set (see make-release-key.ps1).
param([switch]$Release)
# Needs the Android SDK with an NDK, JDK 17 or newer, `rustup target add aarch64-linux-android
# x86_64-linux-android` and `cargo install cargo-ndk`, and CMake and Ninja, which libopus is built with.
$ErrorActionPreference = 'Stop'

# The desktop build's settings put Visual Studio's CMake and Ninja on the PATH.
if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) { . (Join-Path $PSScriptRoot '..\env.ps1') }

if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk" }
if (-not $env:ANDROID_NDK_HOME) {
    $env:ANDROID_NDK_HOME = (Get-ChildItem "$env:ANDROID_HOME\ndk" -Directory | Sort-Object Name | Select-Object -Last 1).FullName
}
# Gradle needs a JDK folder; JAVA_HOME is often an old Java, or not a folder at all.
$jdk = Get-ChildItem 'C:\Program Files\Eclipse Adoptium', 'C:\Program Files\Microsoft', 'C:\Program Files\Java' -Directory -Filter 'jdk-*' -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^jdk-(\d+)' -and [int]$Matches[1] -ge 17 } | Sort-Object Name | Select-Object -Last 1
if ($jdk) { $env:JAVA_HOME = $jdk.FullName }

Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo ndk -t arm64-v8a -t x86_64 -o android\app\src\main\jniLibs build --release -p tinpan-mobile
    if ($LASTEXITCODE -ne 0) { throw 'The Rust build failed.' }
} finally {
    Pop-Location
}

Push-Location $PSScriptRoot
try {
    .\gradlew.bat $(if ($Release) { 'assembleRelease' } else { 'assembleDebug' })
    if ($LASTEXITCODE -ne 0) { throw 'The Gradle build failed.' }
} finally {
    Pop-Location
}
