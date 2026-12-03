# Runs crates/nexus-galaxy/examples/perf_audit.rs one test per process, so each test's first run starts with an empty
# SQLite cache, and with -Cold with Windows' file cache of the database emptied too (a cold disk read).
#
#   powershell -File tools\dev\perf-audit.ps1 -Exe <target>\release\examples\perf_audit.exe -Database <copy of galaxy.db> -Out out.txt [-Only abnormal] [-Runs 3] [-Repeat 5] [-Cold] [-WaitQuiet 10]
#
# Use a COPY of a galaxy database, never a player's own: the tool opens the writer.
#
# A time taken once on a PC that is doing other things proves little, so:
#   -Repeat n     starts each test in n processes, one after another, and adds a line of the minimum and the median.
#   before each process, a "# load" line says how busy the PC was: CPU in use, free memory, the three busiest
#                 processes, and whether a compiler or the game was working ("UNDER LOAD").
#   -WaitQuiet m  waits up to m minutes for compilers and the game to go away before each process.
#
# Lines of the output:
#   # load cpu=..% free=..MB top=name ..%, ...            (the PC, before the run below it)
#   name | open ms | open CPU ms | first ms | first CPU ms | first MB read | later runs ms | results
#   = name | n runs | open min/med | first min/med | first CPU med | warm min/med | UNDER LOAD x of n
# CPU time is the test process's own: a first run of 9,000 ms with 300 ms of CPU was waiting for the disk.
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Database,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Only = '',
    [string]$Skip = '',
    [int]$Runs = 3,
    [int]$Repeat = 1,
    [int]$WaitQuiet = 0,
    [switch]$Cold
)

# Opening a file unbuffered and closing it makes Windows drop the pages it has cached for it (when no other
# process has the file open), without administrator rights. Other programs push pages out as well, so a "first"
# run that wasn't made cold this way can be anywhere between warm and cold.
function Clear-FileCache([string]$Path) {
    foreach ($p in @($Path, "$Path-wal")) {
        if (Test-Path $p) {
            $fs = New-Object System.IO.FileStream($p, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite, 4096, [System.IO.FileOptions]0x20000000)
            $fs.Close()
        }
    }
}

$heavy = @('cargo', 'rustc', 'link', 'cl', 'gradle', 'java', 'EliteDangerous64')

# Compilers and the game that are working now: one that used more than 5 % of a CPU thread over a second, or has
# just started. An idle build daemon doesn't count.
function Get-Heavy {
    $a = @{}
    foreach ($p in Get-Process -Name $heavy -ErrorAction SilentlyContinue) { $a[$p.Id] = $p.TotalProcessorTime.TotalMilliseconds }
    if ($a.Count -eq 0) { return @() }
    Start-Sleep -Milliseconds 1000
    @(Get-Process -Name $heavy -ErrorAction SilentlyContinue | Where-Object { -not $a.ContainsKey($_.Id) -or ($_.TotalProcessorTime.TotalMilliseconds - $a[$_.Id]) -gt 50 } | ForEach-Object { $_.ProcessName } | Sort-Object -Unique)
}

# How busy the PC is, over one second: CPU in use by everything, free memory, the three busiest processes.
function Get-Load {
    $cores = [Environment]::ProcessorCount
    $a = @{}
    foreach ($p in Get-Process) { $a[$p.Id] = $p.TotalProcessorTime.TotalMilliseconds }
    $t = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Milliseconds 1000
    $rows = foreach ($p in Get-Process) {
        if ($a.ContainsKey($p.Id) -and $null -ne $p.TotalProcessorTime) {
            [pscustomobject]@{ Name = $p.ProcessName; Ms = $p.TotalProcessorTime.TotalMilliseconds - $a[$p.Id] }
        }
    }
    $wall = $t.Elapsed.TotalMilliseconds
    $total = ($rows | Measure-Object Ms -Sum).Sum
    $top = $rows | Group-Object Name | ForEach-Object { [pscustomobject]@{ Name = $_.Name; Ms = ($_.Group | Measure-Object Ms -Sum).Sum } } | Sort-Object Ms -Descending | Select-Object -First 3
    $free = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)
    $names = ($top | ForEach-Object { '{0} {1:N0}%' -f $_.Name, (100 * $_.Ms / $wall / $cores) }) -join ', '
    $busy = Get-Heavy
    $flag = ''
    if ($busy.Count -gt 0) { $flag = ' UNDER LOAD (' + ($busy -join ', ') + ')' }
    '# load cpu={0:N0}% free={1}MB top={2}{3}' -f (100 * $total / $wall / $cores), $free, $names, $flag
}

function Get-Stat([double[]]$v) {
    if ($v.Count -eq 0) { return '-' }
    $s = @($v | Sort-Object)
    '{0:N1}/{1:N1}' -f $s[0], $s[[int][Math]::Floor(($s.Count - 1) / 2)]
}

$names = & $Exe $Database --list
foreach ($n in $names) {
    if ($Only -and $n -notlike "*$Only*") { continue }
    if ($Skip -and $n -like "*$Skip*") { continue }
    $open = @(); $first = @(); $cpu = @(); $warm = @(); $loaded = 0
    for ($i = 0; $i -lt $Repeat; $i++) {
        $until = (Get-Date).AddMinutes($WaitQuiet)
        while ((Get-Heavy).Count -gt 0 -and (Get-Date) -lt $until) { Start-Sleep -Seconds 15 }
        $load = Get-Load
        if ($load -like '*UNDER LOAD*') { $loaded++ }
        if ($Cold) { Clear-FileCache $Database }
        $line = & $Exe $Database --exact $n --runs $Runs
        Add-Content -Path $Out -Value $load -Encoding ascii
        Add-Content -Path $Out -Value $line -Encoding ascii
        $f = "$line".Split('|')
        if ($f.Count -ge 8) {
            $open += [double]$f[1]; $first += [double]$f[3]; $cpu += [double]$f[4]
            foreach ($w in $f[6].Split(',')) { if ($w.Trim()) { $warm += [double]$w } }
        }
    }
    if ($Repeat -gt 1) {
        $sum = '= {0} | {1} runs | open {2} | first {3} | first cpu med {4} | warm {5} | UNDER LOAD {6} of {1}' -f $n, $Repeat, (Get-Stat $open), (Get-Stat $first), (Get-Stat $cpu).Split('/')[1], (Get-Stat $warm), $loaded
        Add-Content -Path $Out -Value $sum -Encoding ascii
    }
}
