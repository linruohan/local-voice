param(
    [string]$Version = "1.13.8",
    [string]$Dest = (Join-Path $PSScriptRoot "..\libs")
)

$ErrorActionPreference = "Stop"

$asset = "sherpa-onnx-v$Version-win-x64-shared-MD-Release-lib.tar.bz2"
$url = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v$Version/$asset"
$work = Join-Path ([System.IO.Path]::GetTempPath()) "sherpa-onnx-$Version"
$archive = Join-Path $work $asset

New-Item -ItemType Directory -Force -Path $work | Out-Null
New-Item -ItemType Directory -Force -Path $Dest | Out-Null

Write-Host "downloading $url"
Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing

Write-Host "extracting to $work"
& tar -xjf $archive -C $work
if ($LASTEXITCODE -ne 0) {
    throw "tar failed with exit code $LASTEXITCODE"
}

$required = @("sherpa-onnx-c-api.dll", "onnxruntime.dll")
foreach ($name in $required) {
    $found = Get-ChildItem -Path $work -Recurse -Filter $name -File | Select-Object -First 1
    if (-not $found) {
        throw "$name not found inside $asset"
    }
    Copy-Item -LiteralPath $found.FullName -Destination (Join-Path $Dest $name) -Force
    Write-Host "installed $name -> $Dest"
}

$optional = @("onnxruntime_providers_shared.dll")
foreach ($name in $optional) {
    $found = Get-ChildItem -Path $work -Recurse -Filter $name -File | Select-Object -First 1
    if ($found) {
        Copy-Item -LiteralPath $found.FullName -Destination (Join-Path $Dest $name) -Force
        Write-Host "installed $name -> $Dest"
    }
}

Write-Host "done"
