# Runs Elite Nexus off-screen on one page (a screenshot run: it never uploads and never checks for updates) with a
# data folder of your own, and samples its memory and CPU until it exits.
#
#   powershell -File tools\dev\perf-app.ps1 -Exe <EliteNexus.exe> -DataDir <folder> -JournalDir <folder> -Page Market -Tab abnormal -Seconds 30 -Out run.csv
#
# -DataDir becomes ELITE_NEXUS_HOME: put a COPY of a galaxy.db there, never a player's own folder.
# Output: one CSV line per sample (seconds, working set MB, private bytes MB, CPU seconds, threads, handles, private working set MB as Task Manager shows it, WAL MB), and a last
# line "summary" with the peak and final values and the CPU used per second over the second half of the run.
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$DataDir,
    [Parameter(Mandatory = $true)][string]$JournalDir,
    [string]$Page = "Dashboard",
    [string]$Tab = "",
    [string]$Size = "1600x1000",
    [int]$Seconds = 20,
    [double]$Every = 1,
    [string]$Out = "",
    [string]$FrameLog = "",
    [switch]$Spin
)
$env:ELITE_NEXUS_HOME = $DataDir
if ($FrameLog -ne "") { $env:NEXUS_FRAME_LOG = $FrameLog } else { Remove-Item Env:NEXUS_FRAME_LOG -ErrorAction SilentlyContinue }
if ($Spin) { $env:NEXUS_FRAME_SPIN = "1" } else { Remove-Item Env:NEXUS_FRAME_SPIN -ErrorAction SilentlyContinue }
$png = Join-Path $DataDir "perf-shot.png"
$wal = Join-Path $DataDir "galaxy.db-wal"
$cmd = "--page `"$Page`" --screenshot `"$png`" --mute --size $Size --journal-dir `"$JournalDir`" --shot-delay $Seconds"
if ($Tab -ne "") { $cmd += " --tab $Tab" }
$p = Start-Process -FilePath $Exe -ArgumentList $cmd -PassThru -WindowStyle Hidden
$null = $p.Handle
$t0 = Get-Date
$rows = @()
while (-not $p.HasExited) {
    Start-Sleep -Milliseconds ([int]($Every * 1000))
    $p.Refresh()
    if ($p.HasExited) { break }
    $rows += [pscustomobject]@{
        s = [math]::Round(((Get-Date) - $t0).TotalSeconds, 1)
        ws = [math]::Round($p.WorkingSet64 / 1MB, 1)
        priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        cpu = [math]::Round($p.TotalProcessorTime.TotalSeconds, 2)
        threads = $p.Threads.Count
        handles = $p.HandleCount
        wsp = $(try { [math]::Round((Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -ErrorAction Stop).WorkingSetPrivate / 1MB, 1) } catch { 0 })
        wal = $(if (Test-Path $wal) { [math]::Round((Get-Item $wal).Length / 1MB, 1) } else { 0 })
    }
    if (((Get-Date) - $t0).TotalSeconds -gt ($Seconds + 180)) { Stop-Process -Id $p.Id -Force -Confirm:$false; break }
}
if ($rows.Count -eq 0) { Write-Output "no samples"; exit 1 }
$half = $rows[[int]($rows.Count / 2)]
$last = $rows[$rows.Count - 1]
$cpuRate = if ($last.s -gt $half.s) { ($last.cpu - $half.cpu) / ($last.s - $half.s) } else { 0 }
$summary = "summary page=$Page tab=$Tab ws_peak={0} ws_last={1} priv_peak={2} priv_last={3} cpu_total={4} cpu_per_s_2nd_half={5:N3} threads={6} ws_private_last={7} wal_peak={8}" -f (($rows | Measure-Object ws -Maximum).Maximum), $last.ws, (($rows | Measure-Object priv -Maximum).Maximum), $last.priv, $last.cpu, $cpuRate, $last.threads, $last.wsp, (($rows | Measure-Object wal -Maximum).Maximum)
if ($Out -ne "") {
    $rows | ForEach-Object { "{0},{1},{2},{3},{4},{5},{6},{7}" -f $_.s, $_.ws, $_.priv, $_.cpu, $_.threads, $_.handles, $_.wsp, $_.wal } | Set-Content -Path $Out -Encoding ascii
    Add-Content -Path $Out -Value $summary -Encoding ascii
}
Write-Output $summary
