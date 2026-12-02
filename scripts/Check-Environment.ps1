<# Read-only inventory. Does not install tools or change user/system configuration. #>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Continue'
foreach ($name in @('rustup', 'rustc', 'cargo', 'git')) {
    $command = Get-Command $name -ErrorAction SilentlyContinue
    if ($command) { Write-Output ($name + ': ' + $command.Source) }
    else { Write-Output ($name + ': unavailable') }
}
rustc --version
cargo --version
rustup show
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    & $vswhere -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -format json
} else { Write-Output 'Visual Studio C++ inventory: vswhere unavailable; linker/SDK not verified.' }
try {
    Get-CimInstance Win32_OperatingSystem -ErrorAction Stop | Select-Object Caption, Version, OSArchitecture
    Get-CimInstance Win32_VideoController -ErrorAction Stop | Select-Object Name, DriverVersion
} catch { Write-Output 'OS/GPU inventory unavailable in this session.' }
