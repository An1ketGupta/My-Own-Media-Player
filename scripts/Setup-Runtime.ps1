<#
.SYNOPSIS
Acquire the exact development runtime in packaging/mpv-runtime.json.
.DESCRIPTION
Use -ArchivePath for a previously downloaded archive. No global PATH changes, installation,
media access, or automatic application downloads are performed. Existing runtimes are preserved.
#>
[CmdletBinding()]
param([string] $ArchivePath)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repositoryRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$buildRoot = Join-Path $repositoryRoot '.build'
$runtimeParent = Join-Path $repositoryRoot 'runtime'
$destination = Join-Path $runtimeParent 'mpv'
$manifest = Get-Content -LiteralPath (Join-Path $repositoryRoot 'packaging\mpv-runtime.json') -Raw | ConvertFrom-Json
if ($manifest.schema_version -ne 1 -or $manifest.target -ne 'x86_64-pc-windows-msvc') {
    throw 'Unsupported runtime manifest.'
}
if (Test-Path -LiteralPath $destination) {
    throw 'runtime\mpv already exists. Preserve or move it before running setup again.'
}
New-Item -ItemType Directory -Path $buildRoot -Force | Out-Null
New-Item -ItemType Directory -Path $runtimeParent -Force | Out-Null
$acquisitionId = [Guid]::NewGuid().ToString('N')
$archive = Join-Path $buildRoot ('libmpv-' + $acquisitionId + '.zip')
if ($ArchivePath) {
    $sourceArchive = (Resolve-Path -LiteralPath $ArchivePath).Path
    Copy-Item -LiteralPath $sourceArchive -Destination $archive
} else {
    Write-Output ('Downloading pinned libmpv ' + $manifest.version + ' for local development...')
    Invoke-WebRequest -Uri $manifest.archive_url -OutFile $archive -UseBasicParsing -TimeoutSec 180
}
$archiveHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
if ($archiveHash -cne $manifest.archive_sha256) {
    throw 'Archive SHA-256 differs from the upstream pin. Nothing was installed.'
}
$stage = Join-Path $buildRoot ('mpv-' + $acquisitionId)
Expand-Archive -LiteralPath $archive -DestinationPath $stage
$libraries = @(Get-ChildItem -LiteralPath $stage -File -Recurse -Filter $manifest.library_file)
if ($libraries.Count -ne 1) { throw 'The pinned archive must contain exactly one libmpv-2.dll.' }
$allDlls = @(Get-ChildItem -LiteralPath $stage -File -Recurse -Filter '*.dll')
if ($allDlls.Count -lt 1 -or $allDlls.Count -gt 128) { throw 'Unexpected native dependency count.' }
$stagePrefix = [IO.Path]::GetFullPath($stage).TrimEnd('\') + '\'
$files = @($allDlls | Sort-Object FullName | ForEach-Object {
    $absolute = [IO.Path]::GetFullPath($_.FullName)
    if (-not $absolute.StartsWith($stagePrefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'An extracted component is outside the staging directory.'
    }
    [ordered]@{
        path = $absolute.Substring($stagePrefix.Length).Replace('\', '/')
        sha256 = (Get-FileHash -LiteralPath $absolute -Algorithm SHA256).Hash.ToLowerInvariant()
        size = $_.Length
    }
})
$receipt = [ordered]@{
    schema_version = 1
    target = $manifest.target
    archive_sha256 = $archiveHash
    archive_url = $manifest.archive_url
    acquired_utc = [DateTime]::UtcNow.ToString('o')
    library_relative_path = $libraries[0].FullName.Substring($stagePrefix.Length).Replace('\', '/')
    files = $files
}
$receiptJson = $receipt | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText((Join-Path $stage 'acquisition.json'), $receiptJson, [Text.UTF8Encoding]::new($false))
# Move only this newly created, verified staging directory within the repository. Preserve the
# archive, headers, documentation and license material. There is no recursive deletion.
$resolvedStage = [IO.Path]::GetFullPath($stage)
$buildPrefix = [IO.Path]::GetFullPath($buildRoot).TrimEnd('\') + '\'
$resolvedDestination = [IO.Path]::GetFullPath($destination)
if (-not $resolvedStage.StartsWith($buildPrefix, [StringComparison]::OrdinalIgnoreCase) -or
    $resolvedDestination -cne (Join-Path $repositoryRoot 'runtime\mpv')) {
    throw 'Runtime installation paths failed workspace validation.'
}
Move-Item -LiteralPath $resolvedStage -Destination $resolvedDestination
Write-Output ('Runtime verified and acquired at ' + $resolvedDestination)
Write-Output 'Keep the receipt and original archive. Redistribution review and native initialization are separate checks.'
