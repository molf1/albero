# Albero installer entry point for https://molf1.github.io/albero/install.ps1
# Resolves the latest cargo-dist PowerShell installer from GitHub Releases,
# verifies the Windows archive against the release SHA-256 checksums, and runs it.
$ErrorActionPreference = 'Stop'

$base = 'https://github.com/molf1/albero/releases/latest/download'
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

try {
    try {
        $sums = Get-ReleaseText "$base/sha256.sum"
    } catch {
        throw "albero: failed to download sha256.sum from $base ($($_.Exception.Message))"
    }
    $expected = $null
    foreach ($line in ($sums -split "`r?`n")) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?albero-x86_64-pc-windows-msvc\.zip\s*$') {
            $expected = $Matches[1].ToLowerInvariant()
            break
        }
    }
    if (-not $expected) {
        throw "albero: no SHA-256 checksum for $artifact in release sha256.sum"
    }

    $zipPath = Join-Path $tempDir $artifact
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$artifact" -OutFile $zipPath
    } catch {
        throw "albero: failed to download $artifact from $base ($($_.Exception.Message))"
    }
    $actual = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "albero: SHA-256 mismatch for $artifact (expected $expected, got $actual); aborting installation"
    }

    try {
        $installer = Get-ReleaseText "$base/albero-installer.ps1"
    } catch {
        throw "albero: failed to download albero-installer.ps1 from $base ($($_.Exception.Message))"
    }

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
