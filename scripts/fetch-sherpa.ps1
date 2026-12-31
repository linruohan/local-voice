param(
    [string]$Version = "1.13.8",
    [string]$Dest = (Join-Path $PSScriptRoot "..\libs"),
    [string]$Sha256 = ""
)

$ErrorActionPreference = "Stop"

$asset = "sherpa-onnx-v$Version-win-x64-shared-MD-Release-lib.tar.bz2"
$url = "https://hk.gh-proxy.org/https://github.com/k2-fsa/sherpa-onnx/releases/download/v$Version/$asset"
$work = Join-Path ([System.IO.Path]::GetTempPath()) "sherpa-onnx-$Version"
$archive = Join-Path $work $asset

$pinned = @{
    "1.13.8" = "3c43d1efba780d7ae7f5d64cae08803dcecf417109a5f593684e536f3cbd5cf1"
}
if ($Sha256) {
    $expected = $Sha256.ToLowerInvariant()
} elseif ($pinned.ContainsKey($Version)) {
    $expected = $pinned[$Version]
} else {
    throw "no pinned SHA-256 for sherpa-onnx v$Version; pass -Sha256 <hash> explicitly"
}

New-Item -ItemType Directory -Force -Path $work | Out-Null
New-Item -ItemType Directory -Force -Path $Dest | Out-Null

if (Test-Path -LiteralPath $archive) {
    $actual = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        Remove-Item -LiteralPath $archive -Force
    }
}

if (-not (Test-Path -LiteralPath $archive)) {
    Write-Host "downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
}

$actual = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actual -ne $expected) {
    Remove-Item -LiteralPath $archive -Force
    throw "SHA-256 mismatch for $asset`nexpected: $expected`nactual:   $actual"
}
Write-Host "verified sha256 $actual"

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
