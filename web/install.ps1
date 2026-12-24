# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

# Albero installer entry point for https://molf1.github.io/albero/install.ps1
# Resolves the latest cargo-dist PowerShell installer from GitHub Releases,
# verifies the Windows archive and PowerShell installer against the release
# sha256.sum checksums, and runs the installer.
$ErrorActionPreference = 'Stop'

$base = if ($env:ALBERO_RELEASE_BASE) { $env:ALBERO_RELEASE_BASE } else { 'https://github.com/molf1/albero/releases/latest/download' }
$artifact = 'albero-x86_64-pc-windows-msvc.zip'

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
}

$tempDir = Join-Path ([IO.Path]::GetTempPath()) ('albero-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

function Get-ReleaseText([string]$uri) {
    $response = Invoke-WebRequest -UseBasicParsing -Uri $uri
    if ($response.Content -is [byte[]]) {
        return [Text.Encoding]::UTF8.GetString($response.Content)
    }
    return [string]$response.Content
}

function Get-ExpectedHash([string]$sums, [string]$name) {
    $pattern = '^\s*([0-9a-fA-F]{64})\s+\*?' + [regex]::Escape($name) + '\s*$'
    foreach ($line in ($sums -split "`r?`n")) {
        if ($line -match $pattern) {
            return $Matches[1].ToLowerInvariant()
        }
    }
    return $null
}

function Assert-FileHash([string]$path, [string]$name, [string]$sums) {
    $expected = Get-ExpectedHash $sums $name
    if (-not $expected) {
        throw "albero: no SHA-256 checksum for $name in release sha256.sum"
    }
    $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "albero: SHA-256 mismatch for $name (expected $expected, got $actual); aborting installation"
    }
}

try {
    try {
        $sums = Get-ReleaseText "$base/sha256.sum"
    } catch {
        throw "albero: failed to download sha256.sum from $base ($($_.Exception.Message))"
    }

    $zipPath = Join-Path $tempDir $artifact
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$artifact" -OutFile $zipPath
    } catch {
        throw "albero: failed to download $artifact from $base ($($_.Exception.Message))"
    }
    Assert-FileHash $zipPath $artifact $sums

    $installerName = 'albero-installer.ps1'
    $installerPath = Join-Path $tempDir $installerName
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$installerName" -OutFile $installerPath
    } catch {
        throw "albero: failed to download $installerName from $base ($($_.Exception.Message))"
    }
    Assert-FileHash $installerPath $installerName $sums
    $installer = [IO.File]::ReadAllText($installerPath)

    $previousDownloadUrl = $env:ALBERO_DOWNLOAD_URL
    $env:ALBERO_DOWNLOAD_URL = ([Uri]$tempDir).AbsoluteUri.TrimEnd('/')
    try {
        Invoke-Expression $installer
    } finally {
        if ($null -eq $previousDownloadUrl) {
            Remove-Item Env:ALBERO_DOWNLOAD_URL -ErrorAction SilentlyContinue
        } else {
            $env:ALBERO_DOWNLOAD_URL = $previousDownloadUrl
        }
    }
} finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}

# Register with Windows (Add/Remove Programs + uninstaller).
try {
    $receiptHome = if ($env:XDG_CONFIG_HOME) { Join-Path $env:XDG_CONFIG_HOME 'albero' } else { Join-Path $env:LOCALAPPDATA 'albero' }
    $receipt = Join-Path $receiptHome 'albero-receipt.json'
    $registered = $false
    if (Test-Path -LiteralPath $receipt) {
        $prefix = (Get-Content -Raw -LiteralPath $receipt | ConvertFrom-Json).install_prefix
        foreach ($name in @('bin\albero.exe', 'albero.exe')) {
            $candidate = Join-Path $prefix $name
            if (Test-Path -LiteralPath $candidate) {
                & $candidate register --quiet | Out-Null
                $registered = $true
                break
            }
        }
    }
    if (-not $registered) {
        $cmd = Get-Command albero.exe -ErrorAction SilentlyContinue
        if ($cmd) { & $cmd.Source register --quiet | Out-Null }
    }
} catch {
}
