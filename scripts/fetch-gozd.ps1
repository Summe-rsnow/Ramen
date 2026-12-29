<#
.SYNOPSIS
    Downloads and verifies the pinned gozd.exe daemon binary for Ramen.

.DESCRIPTION
    Fetches goz v0.7.2 Windows x86_64 archive from GitHub Releases, verifies its
    SHA-256 digest against the pinned checksum, and extracts gozd.exe atomically
    into the target output directory.

.EXAMPLE
    .\scripts\fetch-gozd.ps1
    .\scripts\fetch-gozd.ps1 -OutDir .nsh/bundle -Force
#>
[CmdletBinding()]
param(
    [string]$OutDir = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\release"),
    [int]$TimeoutSec = 120,
    [switch]$Force
)

$ErrorActionPreference = "Stop"

$PinnedTag = "v0.7.2"
$PinnedUrl = "https://github.com/mustafaahci/goz/releases/download/$PinnedTag/goz-$PinnedTag-windows-x86_64.zip"
$PinnedSha256 = "fa48e6d3e0e23e077c22e68d6ee2f260783ff544b46c73e359302f07b458516a"

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$TargetExe = Join-Path $OutDir "gozd.exe"
$TargetHashFile = "$TargetExe.sha256"

function Test-CachedGozdIntegrity {
    param(
        [Parameter(Mandatory = $true)][string]$ExePath,
        [Parameter(Mandatory = $true)][string]$HashFilePath,
        [Parameter(Mandatory = $true)][string]$ExpectedArchiveSha256
    )

    if (-not (Test-Path -LiteralPath $ExePath)) {
        return $false
    }
    if (-not (Test-Path -LiteralPath $HashFilePath)) {
        return $false
    }

    $raw = Get-Content -LiteralPath $HashFilePath -Raw -ErrorAction SilentlyContinue
    if ([string]::IsNullOrWhiteSpace($raw)) {
        return $false
    }

    $content = $raw.Trim()
    $parts = $content -split '\s+'
    if ($parts.Count -lt 2) {
        return $false
    }
    $recordedArchiveHash = $parts[0].ToLowerInvariant()
    $recordedExeHash = $parts[1].ToLowerInvariant()
    if ($recordedArchiveHash -notmatch '^[0-9a-f]{64}$' -or $recordedExeHash -notmatch '^[0-9a-f]{64}$') {
        return $false
    }
    if ($recordedArchiveHash -ne $ExpectedArchiveSha256.ToLowerInvariant()) {
        return $false
    }

    $actualExeHash = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash.ToLowerInvariant()
    return ($actualExeHash -eq $recordedExeHash)
}

if ((Test-Path -LiteralPath $TargetExe) -and -not $Force) {
    if (Test-CachedGozdIntegrity -ExePath $TargetExe -HashFilePath $TargetHashFile -ExpectedArchiveSha256 $PinnedSha256) {
        Write-Host "gozd.exe already present and verified at $TargetExe (pass -Force to re-download)." -ForegroundColor Cyan
        exit 0
    }
    Write-Warning "Existing gozd.exe at $TargetExe failed integrity check against pinned release $PinnedTag; re-fetching."
}

$TempId = [System.Guid]::NewGuid().ToString("N")
$TempZip = Join-Path ([System.IO.Path]::GetTempPath()) ("goz-$PinnedTag-$TempId.zip")
$TempExe = "$TargetExe.$TempId.tmp"
$TempHashFile = "$TargetHashFile.$TempId.tmp"

try {
    Write-Host "Downloading $PinnedUrl ..." -ForegroundColor Cyan
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri $PinnedUrl -OutFile $TempZip -UseBasicParsing -TimeoutSec $TimeoutSec

    $ActualHash = (Get-FileHash -LiteralPath $TempZip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $PinnedSha256) {
        throw "SHA-256 mismatch for $PinnedUrl! Expected $PinnedSha256, got $ActualHash"
    }
    Write-Host "Verified SHA-256: $ActualHash" -ForegroundColor Green

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $Archive = [System.IO.Compression.ZipFile]::OpenRead($TempZip)
    try {
        $Entry = $Archive.Entries | Where-Object {
            $_.Name -ieq "gozd.exe"
        } | Select-Object -First 1

        if (-not $Entry) {
            throw "gozd.exe not found inside $PinnedUrl"
        }

        $InStream = $Entry.Open()
        try {
            $OutStream = [System.IO.File]::Create($TempExe)
            try {
                $InStream.CopyTo($OutStream)
            } finally {
                $OutStream.Dispose()
            }
        } finally {
            $InStream.Dispose()
        }
    } finally {
        $Archive.Dispose()
    }

    $ExeHash = (Get-FileHash -LiteralPath $TempExe -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath $TempHashFile -Value "$PinnedSha256 $ExeHash" -Encoding Ascii -NoNewline
    Move-Item -LiteralPath $TempExe -Destination $TargetExe -Force
    Move-Item -LiteralPath $TempHashFile -Destination $TargetHashFile -Force
    Write-Host "Extracted gozd.exe ($PinnedTag, sha256=$ExeHash) -> $TargetExe" -ForegroundColor Green
} finally {
    if (Test-Path -LiteralPath $TempZip) {
        Remove-Item -LiteralPath $TempZip -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $TempExe) {
        Remove-Item -LiteralPath $TempExe -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $TempHashFile) {
        Remove-Item -LiteralPath $TempHashFile -Force -ErrorAction SilentlyContinue
    }
}
