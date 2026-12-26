# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

$ErrorActionPreference = 'Stop'

$base = if ($env:ALBERO_RELEASE_BASE) { $env:ALBERO_RELEASE_BASE.TrimEnd('/') } else { 'https://github.com/molf1/albero/releases/latest/download' }

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
}

$arch = $env:PROCESSOR_ARCHITEW6432
if (-not $arch) {
    $arch = $env:PROCESSOR_ARCHITECTURE
}
switch (([string]$arch).ToUpperInvariant()) {
    'AMD64' { $target = 'x86_64-pc-windows-msvc'; $archName = 'x64' }
    'X86' { $target = 'i686-pc-windows-msvc'; $archName = 'x86' }
    'ARM64' { $target = 'aarch64-pc-windows-msvc'; $archName = 'arm64' }
    default { throw "albero: unsupported Windows architecture: $arch" }
}

$installDir = if ($env:ALBERO_INSTALL_DIR) { $env:ALBERO_INSTALL_DIR } else { Join-Path $env:ProgramFiles 'Albero' }
$tempDir = Join-Path ([IO.Path]::GetTempPath()) ('albero-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

function Get-ReleaseText([string]$uri) {
    $response = Invoke-WebRequest -UseBasicParsing -Uri $uri
    if ($response.Content -is [byte[]]) {
        return [Text.Encoding]::UTF8.GetString($response.Content)
    }
    return [string]$response.Content
}

function Get-ReleaseFile([string]$uri, [string]$path) {
    Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $path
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
        throw "albero: no SHA-256 checksum for $name in sha256.sum"
    }
    $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "albero: SHA-256 mismatch for $name"
    }
}

try {
    try {
        $sums = Get-ReleaseText "$base/sha256.sum"
    } catch {
        throw "albero: failed to download sha256.sum from $base ($($_.Exception.Message))"
    }

    $binary = Join-Path $tempDir 'albero.exe'
    $rawName = "albero-$target.exe"
    $haveBinary = $false
    try {
        Get-ReleaseFile "$base/$rawName" $binary
        $haveBinary = $true
    } catch {
        if (Test-Path -LiteralPath $binary) {
            Remove-Item -LiteralPath $binary -Force -ErrorAction SilentlyContinue
        }
    }
    if ($haveBinary) {
        Assert-FileHash $binary $rawName $sums
    } else {
        $zipName = "albero-$target.zip"
        $zipPath = Join-Path $tempDir $zipName
        try {
            Get-ReleaseFile "$base/$zipName" $zipPath
        } catch {
            throw "albero: failed to download albero for $archName ($target) from $base"
        }
        Assert-FileHash $zipPath $zipName $sums
        $extractDir = Join-Path $tempDir 'extract'
        Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
        $found = Get-ChildItem -LiteralPath $extractDir -Recurse -Filter 'albero.exe' -File | Select-Object -First 1
        if (-not $found) {
            throw "albero: $zipName does not contain albero.exe"
        }
        Copy-Item -LiteralPath $found.FullName -Destination $binary -Force
    }

    New-Item -ItemType Directory -Path $installDir -Force | Out-Null
    $exe = Join-Path $installDir 'albero.exe'
    Copy-Item -LiteralPath $binary -Destination $exe -Force

    $version = 'unknown'
    try {
        $line = & $exe --version | Select-Object -First 1
        if ($line -match '^albero\s+(\S+)') {
            $version = $Matches[1]
        }
    } catch {
    }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $targetDir = $installDir.TrimEnd('\')
    $parts = @()
    if ($userPath) {
        $parts = $userPath -split ';' | Where-Object {
            $_ -and ($_.TrimEnd('\').ToLowerInvariant() -ne $targetDir.ToLowerInvariant())
        }
    }
    $newPath = (@($parts) + $installDir) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
    $env:Path = "$installDir;$env:Path"

    $shortcutDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    New-Item -ItemType Directory -Path $shortcutDir -Force | Out-Null
    $link = Join-Path $shortcutDir 'Albero.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $installDir
    $shortcut.IconLocation = $exe
    $shortcut.Description = 'Albero'
    $shortcut.Save()

    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Albero'
    New-Item -Path $key -Force | Out-Null
    $values = @{
        DisplayName = 'Albero'
        DisplayVersion = $version
        Publisher = 'molf1'
        InstallLocation = $installDir
        DisplayIcon = $exe
        UninstallString = '"' + $exe + '" uninstall'
        QuietUninstallString = '"' + $exe + '" uninstall --quiet'
    }
    foreach ($name in $values.Keys) {
        Set-ItemProperty -Path $key -Name $name -Value $values[$name]
    }
    New-ItemProperty -Path $key -Name 'NoModify' -Value 1 -PropertyType DWord -Force | Out-Null
    New-ItemProperty -Path $key -Name 'NoRepair' -Value 1 -PropertyType DWord -Force | Out-Null

    Write-Output "albero: installed $exe"
    Write-Output "albero: uninstall from Settings -> Apps or with '$exe' uninstall"
} finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
