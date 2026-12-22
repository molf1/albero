# Albero installer entry point for https://molf1.github.io/albero/install.ps1
# Resolves the latest cargo-dist PowerShell installer from GitHub Releases and runs it.
$ErrorActionPreference = 'Stop'

$url = 'https://github.com/molf1/albero/releases/latest/download/albero-installer.ps1'

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
}

$installer = Invoke-RestMethod -Uri $url
Invoke-Expression $installer
