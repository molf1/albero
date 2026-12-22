# Albero installer entry point for https://molf1.github.io/albero/install.ps1
# Resolves the latest cargo-dist PowerShell installer from GitHub Releases and runs it.
$ErrorActionPreference = 'Stop'

$url = 'https://github.com/molf1/albero/releases/latest/download/albero-installer.ps1'

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
}

try {
    $installer = Invoke-RestMethod -Uri $url
} catch {
    throw "albero: failed to download the installer from $url ($($_.Exception.Message))"
}
Invoke-Expression $installer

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
