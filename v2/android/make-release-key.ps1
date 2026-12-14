# Makes Tin Pan's Android release key, once: a keystore outside the repository, by default
# %USERPROFILE%\.tinpan\tinpan-android-release.jks, with the key "tinpan". keytool asks for its password; this
# script never sees it. Every release must be signed with this same key, or phones won't install it over the
# one they have, so keep a copy of the file and its password somewhere safe.
#
# With -SetSecrets it also stores it as the GitHub secrets the Android release build reads (gh asks for the
# password): ANDROID_KEYSTORE_BASE64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS and ANDROID_KEY_PASSWORD.
#
# With -GeneratePassword the script makes a long random password itself instead of asking, hands it to keytool
# and gh without showing it, and keeps it in "<keystore>.password.txt" next to the key, to back up with it.
param(
    [string]$Path = (Join-Path $HOME '.tinpan\tinpan-android-release.jks'),
    [switch]$SetSecrets,
    [switch]$GeneratePassword,
    [string]$Repository = 'ernie96/tin-pan'
)
$passwordFile = "$Path.password.txt"
$ErrorActionPreference = 'Stop'
$alias = 'tinpan'

$jdk = Get-ChildItem 'C:\Program Files\Eclipse Adoptium', 'C:\Program Files\Microsoft', 'C:\Program Files\Java' -Directory -Filter 'jdk-*' -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^jdk-(\d+)' -and [int]$Matches[1] -ge 17 } | Sort-Object Name | Select-Object -Last 1
if (-not $jdk) { throw 'No JDK 17 or newer was found, and keytool comes with it.' }
$keytool = Join-Path $jdk.FullName 'bin\keytool.exe'

if (Test-Path $Path) {
    Write-Host "$Path is there already. A release key is never made again over the old one."
} else {
    New-Item -ItemType Directory -Force (Split-Path $Path) | Out-Null
    # PKCS12: one password for the file and the key. RSA 4096, good for 100 years. The name in it is the app's,
    # since it's in every APK anyone downloads.
    $made = @('-genkeypair', '-keystore', $Path, '-storetype', 'PKCS12', '-alias', $alias, '-keyalg', 'RSA', '-keysize', '4096', '-validity', '36500', '-dname', 'CN=Tin Pan, O=Tin Pan')
    if ($GeneratePassword) {
        if (Test-Path $passwordFile) { throw "$passwordFile is there already, with no key beside it. Move it away first." }
        # 32 random bytes, as letters and digits keytool and GitHub take as they are; given through the
        # environment, so it's never on a command line or on screen.
        $bytes = [byte[]]::new(32)
        [Security.Cryptography.RandomNumberGenerator]::Fill($bytes)
        $env:TINPAN_KEY_PASSWORD = [Convert]::ToBase64String($bytes).TrimEnd('=').Replace('+', 'A').Replace('/', 'B')
        Set-Content -Path $passwordFile -Value $env:TINPAN_KEY_PASSWORD -NoNewline -Encoding ascii
        & $keytool @made '-storepass:env' 'TINPAN_KEY_PASSWORD' '-keypass:env' 'TINPAN_KEY_PASSWORD' | Out-Null
    } else {
        & $keytool @made -v
    }
    if ($LASTEXITCODE -ne 0) { throw 'keytool did not make the key.' }
    Write-Host "Made $Path. Keep a copy of it and its password somewhere safe: without them, no later release installs over this one."
    if ($GeneratePassword) { Write-Host "Its password is in $passwordFile." }
}

# The fingerprint, to check a release APK against (apksigner verify --print-certs).
if (Test-Path $passwordFile) {
    $env:TINPAN_KEY_PASSWORD = (Get-Content $passwordFile -Raw).Trim()
    & $keytool -list -v -keystore $Path -alias $alias '-storepass:env' 'TINPAN_KEY_PASSWORD' | Select-String 'SHA256:'
} else {
    & $keytool -list -v -keystore $Path -alias $alias | Select-String 'SHA256:'
}

if ($SetSecrets) {
    [Convert]::ToBase64String([IO.File]::ReadAllBytes($Path)) | gh secret set ANDROID_KEYSTORE_BASE64 --repo $Repository
    $alias | gh secret set ANDROID_KEY_ALIAS --repo $Repository
    if (Test-Path $passwordFile) {
        # The kept password goes to GitHub straight from its file.
        foreach ($name in 'ANDROID_KEYSTORE_PASSWORD', 'ANDROID_KEY_PASSWORD') { (Get-Content $passwordFile -Raw).Trim() | gh secret set $name --repo $Repository }
    } else {
        Write-Host 'Now the password, twice: for the file, then for the key (the same one).'
        gh secret set ANDROID_KEYSTORE_PASSWORD --repo $Repository
        gh secret set ANDROID_KEY_PASSWORD --repo $Repository
    }
    Write-Host "The release key is on GitHub for $Repository."
} else {
    Write-Host 'Run it again with -SetSecrets to put the key on GitHub for the release build.'
}
