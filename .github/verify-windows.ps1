param(
    [Parameter(Mandatory, Position = 0)][string]$Path,
    [switch]$Signed
)
$ErrorActionPreference = 'Stop'
$version = (Get-Content "$PSScriptRoot/../package.json" -Raw | ConvertFrom-Json).version
$file = Get-Item -LiteralPath $Path
if ($file.VersionInfo.ProductName -cne 'FoxyLauncher' -or
    $file.VersionInfo.ProductVersion -cne $version -or
    $file.VersionInfo.FileVersion -cne $version) {
    throw "Wrong product or version for $Path"
}
if ($Signed) {
    $signature = Get-AuthenticodeSignature -LiteralPath $file.FullName
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
        $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)(?:CN|O)=SignPath Foundation(?:,|$)') {
        throw "Expected a valid timestamped SignPath Foundation signature on $Path"
    }
}
Write-Host "Verified $($file.Name) $version (signature required: $Signed)"
