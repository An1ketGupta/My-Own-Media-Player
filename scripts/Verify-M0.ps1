<#
.SYNOPSIS
Run M0's build and native checks, retaining real results under .build/m0-verification.
.DESCRIPTION
-Bootstrap permits generation of a missing Cargo.lock and acquisition of a missing native runtime.
No system tools are installed, existing runtime replaced, or milestone marked complete.
-Toolchain can select an installed alias only if it reports the exact pinned Rust version.
#>
[CmdletBinding()]
param([switch] $Bootstrap, [string] $Toolchain)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repositoryRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$toolchainText = Get-Content -LiteralPath (Join-Path $repositoryRoot 'rust-toolchain.toml') -Raw
$channelMatch = [regex]::Match($toolchainText, '(?m)^\s*channel\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$')
if (-not $channelMatch.Success) { throw 'An exact Rust version must be pinned in rust-toolchain.toml.' }
$pinnedVersion = $channelMatch.Groups[1].Value
if (-not $Toolchain) { $Toolchain = $pinnedVersion }
$runDirectory = Join-Path $repositoryRoot ('.build\m0-verification\' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $runDirectory -Force | Out-Null
$checks = [Collections.Generic.List[object]]::new()
$report = [ordered]@{
    schema_version = 1
    started_utc = [DateTime]::UtcNow.ToString('o')
    requested_rust = $pinnedVersion
    selected_toolchain = $Toolchain
    automated_result = 'incomplete'
    desktop_result = 'not run; actual window/readiness/retry/close observations required'
    milestone_result = 'M0 incomplete until all documented gates pass'
    checks = $checks
}

function Invoke-Checked {
    param([string] $Name, [string] $Executable, [string[]] $ArgumentList, [int] $ExpectedExit = 0, [string] $ExpectedOutput)
    Write-Host ('Checking ' + $Name + '...')
    Get-Command -Name $Executable -ErrorAction Stop | Out-Null
    $savedErrorPreference = $ErrorActionPreference
    try {
        # Windows PowerShell represents redirected native stderr as ErrorRecords even for
        # successful tools. Decide success from the native exit code and explicit assertion.
        $ErrorActionPreference = 'Continue'
        $output = @(& $Executable @ArgumentList 2>&1)
        $nativeExit = $LASTEXITCODE
    } finally { $ErrorActionPreference = $savedErrorPreference }
    $text = ($output | ForEach-Object { $_.ToString() }) -join [Environment]::NewLine
    [IO.File]::WriteAllText((Join-Path $runDirectory ($Name + '.txt')), $text, [Text.UTF8Encoding]::new($false))
    $passed = $nativeExit -eq $ExpectedExit -and (-not $ExpectedOutput -or $text -match $ExpectedOutput)
    $checks.Add([ordered]@{ name = $Name; exit_code = $nativeExit; expected_exit = $ExpectedExit; passed = $passed })
    if (-not $passed) { Write-Host $text; throw ($Name + ' failed. See the saved output; M0 is not complete.') }
    return $text
}

$verificationExit = 1
Push-Location -LiteralPath $repositoryRoot
try {
    Get-Command rustup -ErrorAction Stop | Out-Null
    $compiler = Invoke-Checked -Name 'compiler' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'rustc', '--version')
    if ($compiler -notmatch ('^rustc ' + [regex]::Escape($pinnedVersion) + '\s')) {
        throw ('Selected compiler does not match Rust ' + $pinnedVersion + '.')
    }
    $probeSource = Join-Path $runDirectory 'linker-probe.rs'
    [IO.File]::WriteAllText($probeSource, 'fn main() {}', [Text.UTF8Encoding]::new($false))
    $null = Invoke-Checked -Name 'msvc-linker-sdk' -Executable 'rustup' -ArgumentList @(
        'run', $Toolchain, 'rustc', '--edition', '2024', '--target', 'x86_64-pc-windows-msvc',
        '--crate-name', 'm0_linker_probe', $probeSource, '-o', (Join-Path $runDirectory 'linker-probe.exe'))
    if (-not (Test-Path -LiteralPath 'Cargo.lock')) {
        if (-not $Bootstrap) { throw 'Cargo.lock is absent. Use -Bootstrap to resolve it, then review and retain the result.' }
        $null = Invoke-Checked -Name 'dependency-resolution' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'cargo', 'generate-lockfile')
    }
    $null = Invoke-Checked -Name 'format' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'cargo', 'fmt', '--all', '--', '--check')
    $null = Invoke-Checked -Name 'clippy' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'cargo', 'clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings')
    $null = Invoke-Checked -Name 'unit-tests' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'cargo', 'test', '--workspace', '--locked')
    $null = Invoke-Checked -Name 'release-build' -Executable 'rustup' -ArgumentList @('run', $Toolchain, 'cargo', 'build', '--release', '--locked')
    $binary = Join-Path $repositoryRoot 'target\release\media-player.exe'
    $missingRuntime = Join-Path $runDirectory 'absent-runtime'
    $null = Invoke-Checked -Name 'missing-runtime' -Executable $binary -ArgumentList @('--check-engine', '--runtime-dir', $missingRuntime) -ExpectedExit 1 -ExpectedOutput 'playback components are missing'
    $runtimeDirectory = Join-Path $repositoryRoot 'runtime\mpv'
    if (-not (Test-Path -LiteralPath (Join-Path $runtimeDirectory 'acquisition.json'))) {
        if (-not $Bootstrap) { throw 'Native runtime is absent. Use -Bootstrap to acquire the pinned archive.' }
        $null = Invoke-Checked -Name 'runtime-acquisition' -Executable 'powershell.exe' -ArgumentList @(
            '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'Setup-Runtime.ps1'))
    }
    $null = Invoke-Checked -Name 'native-initialization' -Executable $binary -ArgumentList @('--check-engine', '--runtime-dir', $runtimeDirectory)
    $report['cargo_lock_sha256'] = (Get-FileHash -LiteralPath 'Cargo.lock' -Algorithm SHA256).Hash.ToLowerInvariant()
    $report['executable_sha256'] = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
    $report['automated_result'] = 'passed; desktop and remaining provenance gates still need verification'
    Write-Host 'Build and headless checks passed. M0 still needs actual desktop and provenance verification.'
    Write-Host ('Launch command: & "' + $binary + '" --runtime-dir "' + $runtimeDirectory + '"')
    $verificationExit = 0
} catch {
    $report['failure'] = $_.Exception.Message
    Write-Host $_.Exception.Message
} finally {
    $report['finished_utc'] = [DateTime]::UtcNow.ToString('o')
    [IO.File]::WriteAllText((Join-Path $runDirectory 'report.json'), ($report | ConvertTo-Json -Depth 6), [Text.UTF8Encoding]::new($false))
    Pop-Location
    Write-Host ('Local verification report: ' + (Join-Path $runDirectory 'report.json'))
}
exit $verificationExit
