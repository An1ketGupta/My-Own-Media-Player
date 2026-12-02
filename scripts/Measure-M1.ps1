param(
    [Parameter(Mandatory = $true)][string]$FixtureDirectory,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$projectRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$fixtureRoot = (Resolve-Path $FixtureDirectory).Path
$measurementRoot = [IO.Path]::GetFullPath($OutputDirectory)
$buildRoot = [IO.Path]::GetFullPath((Join-Path $projectRoot '.build')) + [IO.Path]::DirectorySeparatorChar
if (-not $measurementRoot.StartsWith($buildRoot, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Measurements must be written inside the workspace .build directory.'
}
New-Item -ItemType Directory -Path $measurementRoot -ErrorAction Stop | Out-Null
$executable = Join-Path $projectRoot 'target\release\media-player.exe'
$runtimeDirectory = Join-Path $projectRoot 'runtime\mpv'
$video = Join-Path $fixtureRoot 'video test.mp4'
$logicalProcessors = (Get-CimInstance Win32_Processor | Measure-Object NumberOfLogicalProcessors -Sum).Sum
$summaries = @()
foreach ($mode in @('empty', 'software', 'auto')) {
    $startInfo = New-Object Diagnostics.ProcessStartInfo
    $startInfo.FileName = $executable
    # Fixed local arguments go directly to the native process, with no shell interpreter.
    $argumentText = '--runtime-dir "' + $runtimeDirectory + '"'
    if ($mode -eq 'software') { $argumentText += ' --software' }
    if ($mode -ne 'empty') { $argumentText += ' "' + $video + '"' }
    $startInfo.Arguments = $argumentText
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $process = [Diagnostics.Process]::Start($startInfo)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $samples = @()
    while ($timer.Elapsed.TotalSeconds -lt 12 -and -not $process.HasExited) {
        $process.Refresh()
        $samples += [pscustomobject]@{
            seconds = $timer.Elapsed.TotalSeconds
            cpu_seconds = $process.TotalProcessorTime.TotalSeconds
            working_set_bytes = $process.WorkingSet64
            private_bytes = $process.PrivateMemorySize64
            handles = $process.HandleCount
        }
        Start-Sleep -Milliseconds 250
    }
    if ($process.HasExited) { throw "Unexpected early process exit: $mode" }
    $closeStarted = $timer.Elapsed.TotalSeconds
    if (-not $process.CloseMainWindow()) { throw "No application window available to close: $mode" }
    if (-not $process.WaitForExit(5000)) { throw "Orderly close timed out: $mode" }
    if ($process.ExitCode -ne 0) { throw "Application failed: $mode, exit $($process.ExitCode)" }
    $stable = @($samples | Where-Object { $_.seconds -ge 4 })
    $first = $stable[0]
    $last = $stable[-1]
    $cpuPercent = 100 * ($last.cpu_seconds - $first.cpu_seconds) / ($last.seconds - $first.seconds) / $logicalProcessors
    $summary = [pscustomobject]@{
        mode = $mode
        sample_interval_ms = 250
        stable_interval_seconds = @($first.seconds, $last.seconds)
        total_machine_cpu_percent = $cpuPercent
        mean_working_set_mib = ($stable | Measure-Object working_set_bytes -Average).Average / 1MB
        mean_private_mib = ($stable | Measure-Object private_bytes -Average).Average / 1MB
        final_handles = $last.handles
        close_to_exit_seconds = $timer.Elapsed.TotalSeconds - $closeStarted
        exit_code = $process.ExitCode
        limitation = 'One 12-second normal session per mode; samples after 4 seconds; no verification repaint timer/readback; not the release budget protocol.'
    }
    [IO.File]::WriteAllText((Join-Path $measurementRoot ($mode + '-samples.json')), ($samples | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
    $summaries += $summary
    $process.Dispose()
}
[IO.File]::WriteAllText((Join-Path $measurementRoot 'summary.json'), ($summaries | ConvertTo-Json -Depth 5), [Text.UTF8Encoding]::new($false))
$summaries | Format-Table mode,total_machine_cpu_percent,mean_working_set_mib,mean_private_mib,close_to_exit_seconds -AutoSize
