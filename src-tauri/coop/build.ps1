# Run after launching the Fabric test profile once. Requires JDK 21.
param([Parameter(Mandatory)][string]$MinecraftRoot,
      [Parameter(Mandatory)][string]$GameDir,
      [string]$Loader = '0.16.14',
      [string]$Version = '1.21.1')
$ErrorActionPreference = 'Stop'
$files = @(
    "$MinecraftRoot/libraries/net/fabricmc/fabric-loader/$Loader/fabric-loader-$Loader.jar"
    "$MinecraftRoot/libraries/com/mojang/brigadier/*/brigadier-*.jar"
    "$GameDir/.fabric/remappedJars/minecraft-$Version-$Loader/client-intermediary.jar"
    "$GameDir/.fabric/processedMods/fabric-api-base-*.jar"
    "$GameDir/.fabric/processedMods/fabric-screen-api-v1-*.jar"
    "$GameDir/mods/offlinelan-1.1.1.jar"
)
$cp = ($files | ForEach-Object { (Resolve-Path $_).Path }) -join [IO.Path]::PathSeparator
$out = Join-Path $PSScriptRoot "../target/coop-build"
New-Item -ItemType Directory -Force $out | Out-Null
javac --release 17 -proc:none -g:none -classpath $cp -d $out "$PSScriptRoot/FoxyLan.java"
if ($LASTEXITCODE) { throw 'FoxyLan compilation failed' }
jar --create --file "$PSScriptRoot/foxy-lan.jar" --no-manifest -C $PSScriptRoot fabric.mod.json -C $out foxy/coop/FoxyLan.class
if ($LASTEXITCODE) { throw 'FoxyLan packaging failed' }
