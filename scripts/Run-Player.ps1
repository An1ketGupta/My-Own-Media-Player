param(
    [Parameter(Position = 0)][string]$MediaPath,
    [switch]$Software
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$binary = Join-Path $projectRoot 'target\release\media-player.exe'
$runtimeDirectory = Join-Path $projectRoot 'runtime\mpv'
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw 'Build the player first: cargo build --release --locked'
}
if (-not (Test-Path -LiteralPath (Join-Path $runtimeDirectory 'acquisition.json') -PathType Leaf)) {
    throw 'Set up the playback runtime first. See docs/development.md.'
}
$playerArguments = @('--runtime-dir', $runtimeDirectory)
if ($Software) { $playerArguments += '--software' }
if ($MediaPath) { $playerArguments += [IO.Path]::GetFullPath($MediaPath) }
# Invoke only the fixed application binary; media remains a native argument, never shell code.
& $binary @playerArguments
exit $LASTEXITCODE
