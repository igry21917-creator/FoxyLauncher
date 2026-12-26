# Run with PowerShell 7 on Windows after packaging and any Authenticode step.
param(
    [Parameter(Mandatory)][string]$Directory,
    [switch]$LocalKey
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Get-Content -LiteralPath "$root/package.json" -Raw | ConvertFrom-Json).version
if ($version -cnotmatch '^\d+\.\d+\.\d+$') { throw 'Expected stable version' }
$name = "FoxyLauncher_${version}_x64-setup.exe"
$file = Get-Item -LiteralPath (Join-Path $Directory $name)
if ($file.VersionInfo.ProductName -cne 'FoxyLauncher' -or $file.VersionInfo.ProductVersion -cne $version -or $file.VersionInfo.FileVersion -cne $version -or $file.Length -gt 128MB) {
    throw 'Unexpected installer version, product or size'
}
$digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
try {
    if ($LocalKey) {
        $path = Join-Path $env:LOCALAPPDATA 'FoxyLauncher-Release/updater.dpapi'
        $key = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($path), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        $env:TAURI_SIGNING_PRIVATE_KEY = [Text.Encoding]::UTF8.GetString($key)
        [Array]::Clear($key,0,$key.Length)
    }
    if (!$env:TAURI_SIGNING_PRIVATE_KEY) { throw 'Missing TAURI_SIGNING_PRIVATE_KEY' }
    $env:TAURI_SIGNING_PRIVATE_KEY = $env:TAURI_SIGNING_PRIVATE_KEY.Trim()
    & node "$root/node_modules/@tauri-apps/cli/tauri.js" signer sign --password= --app-version $version $file.FullName | Out-Null
    if ($LASTEXITCODE) { throw 'Signing failed' }
} finally {
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
}
$signature = (Get-Content -Raw -LiteralPath ($file.FullName + '.sig')).Trim()
if (!$signature -or (Get-FileHash -LiteralPath $file.FullName).Hash -ne $digest) { throw 'Invalid signing output' }
$manifest = @{
    version = $version
    platforms = @{
        'windows-x86_64' = @{
            url = "https://github.com/FoxyDevStudio/FoxyLauncher/releases/download/v$version/$name"
            signature = $signature
            sha256 = $digest
            size = $file.Length
        }
    }
}
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Directory 'latest-v2.json') -Encoding utf8NoBOM
# Versions 0.1.3-0.1.5 pin the exact old URL before following GitHub's redirect.
$manifest.platforms.'windows-x86_64'.url = "https://github.com/igry21917-creator/FoxyLauncher/releases/download/v$version/$name"
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Directory 'latest.json') -Encoding utf8NoBOM
"$digest  $name" | Set-Content -LiteralPath (Join-Path $Directory 'SHA256SUMS.txt') -Encoding ascii
Write-Host "Signed Tauri update for $name"
