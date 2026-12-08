# Spacing check (docs/DESIGN.md > Space and shape): runs the views that need no Spansh off-screen at 1600x1000 and
# 1000x760, reads the <name>.layout.json each screenshot run writes beside its PNG (the rectangle of every card, filter
# card, results line, banner, tab row, empty state and row of choices), and fails on
#   - two page-level blocks stacked one under the other that aren't 16 apart,
#   - a page whose rightmost block doesn't end with the header bar's right edge,
#   - content that doesn't start 16 under the header bar (12 compact), or a left edge off the header bar's,
#   - two page-level blocks on top of each other.
# It reads rectangles only: content a page paints without a hook (a raw frame, loose text) is invisible to it, so a
# gap with something painted in it can pass as 16. Not for CI: it needs a window (off-screen) and a journal folder.
#   powershell -File tools\dev\spacing-check.ps1 -Exe F:\path\EliteNexus.exe
#   powershell -File tools\dev\spacing-check.ps1 -Only Fleet -Sizes 1000x760 -Keep
# -Exe: the build to run (default: $env:CARGO_TARGET_DIR or target, release then debug). Its data folder is its own.
# -Only: one page. -Sizes: window sizes. -Out: where the PNGs and JSON go (default target\shots\spacing).
# -Keep: keep the PNGs and JSON of passing views too. -Roomy: the same views under the Roomy header (Settings >
# Display > Header and tabs), from a data folder of its own under -Out (ELITE_NEXUS_HOME) whose settings.json says
# "roomy": that folder has no market database, so Market's views show it empty.
param(
    [string]$Exe = "",
    [string]$Only = "",
    [string[]]$Sizes = @("1600x1000", "1000x760"),
    [string]$Out = "",
    [switch]$Keep,
    [switch]$Roomy
)
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if ($Exe -eq "") {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $Exe = Join-Path $target 'release\EliteNexus.exe'
    if (-not (Test-Path $Exe)) { $Exe = Join-Path $target 'debug\EliteNexus.exe' }
}
if (-not (Test-Path $Exe)) { Write-Output "No build at $Exe"; exit 2 }
if ($Out -eq "") { $Out = Join-Path $root 'target\shots\spacing' }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
[System.Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal'
# The screenshot run's remembered tabs would carry one view's state into the next.
$state = Join-Path (Split-Path -Parent $Exe) 'nexus-data\screenshot-ui-state.ron'
if ($Roomy) {
    $home_ = Join-Path $Out 'roomy-home'
    New-Item -ItemType Directory -Force -Path $home_ | Out-Null
    [IO.File]::WriteAllText((Join-Path $home_ 'settings.json'), '{"header":"roomy"}')
    $env:ELITE_NEXUS_HOME = $home_
    $state = Join-Path $home_ 'screenshot-ui-state.ron'
}

# Page|Tab: every view that needs no Spansh (AGENTS.md > Checking the UI). Ask is left out: its conversation is a
# chat, not blocks.
$views = @(
    'Kit|colour', 'Kit|type', 'Kit|space', 'Kit|components', 'Kit|choosing', 'Kit|data', 'Kit|tables', 'Kit|messages',
    'Kit|charts', 'Kit|patterns', 'Kit|filters',
    'Dashboard|', 'Exploration|', 'Exploration|recent', 'Exploration|recent-body', 'Exploration|body',
    'Exploration|unsold', 'Exploration|history', 'Exploration|codex',
    'Exobiology|', 'Exobiology|clear-unsold', 'GalaxyMap|', 'GalaxyMap|galaxy',
    'Navigation|', 'Navigation|carrier', 'Navigation|exact', 'Navigation|neutron',
    'Mining|', 'Mining|where-idle', 'Mining|hotspots-idle',
    'Market|commodity', 'Market|browse', 'Market|pick', 'Market|plan', 'Market|services', 'Market|alerts',
    'Market|database', 'Colonisation|', 'Carrier|',
    'Engineering|', 'Engineering|materials', 'Engineering|engineers', 'Engineering|engineers:selene',
    'Engineering|suits', 'Engineering|synthesis', 'Engineering|merc', 'Engineering|rolls', 'Engineering|list',
    'Fleet|', 'Fleet|plan', 'Fleet|plan-fsd', 'Fleet|plan-new', 'Fleet|plan-hull', 'Fleet|plan-defence',
    'Fleet|plan-weapons', 'Fleet|plan-power', 'Fleet|plan-travel', 'Fleet|plan-compare', 'Fleet|plan-overview',
    'Fleet|plan-armour', 'Fleet|plan-buy', 'Fleet|plan-save', 'Fleet|plan-hull:anaconda', 'Fleet|buy-build',
    'Missions|', 'Combat|guide', 'Bgs|faction', 'Bgs|merits-table',
    'Logbook|', 'Logbook|journal', 'Logbook|journal-open', 'Logbook|travel', 'Logbook|docking', 'Logbook|ledger',
    'Statistics|career', 'Statistics|activity', 'Statistics|activity-table', 'Statistics|ships', 'Statistics|all',
    'Bindings|', 'Hud|', 'Hud|mocha,hue:120', 'Hud|mocha,matrix', 'Hud|mocha,share', 'Hud|glare', 'Hud|cockpit',
    'Accounts|', 'Accounts|sync', 'Settings|', 'Settings|display'
)

$EPS = 0.5
# Blocks: what the layout dump names. A block inside a card-like one is the card's business (block_gap, rows), not
# the page's.
$cardLike = @('card', 'card_raw', 'group', 'strip', 'filters', 'banner', 'callout')
$blockKinds = $cardLike + @('table', 'tabs', 'tabs_inline', 'section', 'results', 'empty', 'choices', 'line')
# Allowed by design: section headings sit 18 above and 10 under what they head; the Kit's samples are about their
# own spacing (labels between them, headings of its own). Fleet > Where to buy's narrow card: see the right edge.
function Test-Allowed($view, $a, $b) {
    if ($a.kind -eq 'section' -or $b.kind -eq 'section') { return $true }
    if ($view -like 'Kit-*') { return $true }
    return $false
}

function Read-Blocks($json) {
    $d = [IO.File]::ReadAllText($json) | ConvertFrom-Json
    $seen = @{}
    $list = @()
    # A block pinned to the page's bottom (Fleet > Plan a loadout's figures): what scrolls above it is cut by its
    # scroll area, so a block that reaches further ends 16 above the pinned one, and one that starts there isn't shown.
    $pin = $d.rects | Where-Object { $_.kind -eq 'pinned' -and $_.layer -eq 'Background' } | Select-Object -First 1
    foreach ($r in $d.rects) {
        if ($r.layer -ne 'Background') { continue }
        $x0 = [double]$r.rect[0]; $y0 = [double]$r.rect[1]; $x1 = [double]$r.rect[2]; $y1 = [double]$r.rect[3]
        if ($pin -and $r.kind -ne 'pinned' -and $r.clip -and [double]$r.clip[3] -lt $y1 - $EPS) {
            $floor = [double]$pin.rect[1] - 16
            if ($y0 -ge $floor - $EPS) { continue }
            $y1 = [math]::Min($y1, $floor)
        }
        if ($x1 - $x0 -le $EPS -or $y1 - $y0 -le $EPS) { continue }
        $key = '{0}|{1:0.0}|{2:0.0}|{3:0.0}|{4:0.0}' -f $r.kind, $x0, $y0, $x1, $y1
        if ($seen.ContainsKey($key)) { continue }
        $seen[$key] = $true
        $list += [pscustomobject]@{ kind = $r.kind; x0 = $x0; y0 = $y0; x1 = $x1; y1 = $y1; area = ($x1 - $x0) * ($y1 - $y0) }
    }
    return @{ meta = $d.meta; rects = $list }
}

function Test-Holds($a, $b) {
    return ($a.x0 - $EPS -le $b.x0 -and $a.y0 - $EPS -le $b.y0 -and $a.x1 + $EPS -ge $b.x1 -and $a.y1 + $EPS -ge $b.y1)
}

function Get-Overlap($a0, $a1, $b0, $b1) { return [math]::Min($a1, $b1) - [math]::Max($a0, $b0) }

function Test-View($view, $json) {
    $d = Read-Blocks $json
    $meta = $d.meta
    $rects = $d.rects
    $head = $rects | Where-Object kind -eq 'header' | Select-Object -First 1
    $banners = $rects | Where-Object kind -eq 'banners' | Select-Object -First 1
    $blocks = @($rects | Where-Object { $blockKinds -contains $_.kind -and -not ($head -and (Test-Holds $head $_)) })
    $cards = @($blocks | Where-Object { $cardLike -contains $_.kind })
    # Page level: no card-like block holds it.
    $top = @($blocks | Where-Object { $b = $_; -not ($cards | Where-Object { $_ -ne $b -and $_.area -gt $b.area + 1 -and (Test-Holds $_ $b) }) })
    $fails = @()
    if (-not $head -or $top.Count -eq 0) { return $fails }
    $wide = [double]$meta.window[0] -ge 1180
    $under = if ($meta.compact) { 12 } else { 16 }
    # The Roomy header (Settings > Display > Header and tabs) marks its title block and its tabs as the header: content
    # starts 16 under its tabs, 24 under the title block on a page without tabs.
    if ($meta.header -eq 'Roomy' -and -not ($rects | Where-Object { $_.kind -eq 'tabs' -and (Test-Holds $head $_) })) { $under = 24 }
    # Where content starts, unless the page is scrolled (screenshot tabs that scroll down).
    $first = $top | Sort-Object y0 | Select-Object -First 1
    $from = if ($banners) { $banners.y1 } else { $head.y1 }
    # (The Kit opens each tab with a heading of its own.)
    if ($first.y0 -ge $head.y1 - $EPS -and -not ($view -like 'Kit-*')) {
        $got = [math]::Round($first.y0 - $from, 1)
        if ([math]::Abs($got - $under) -gt $EPS -and -not $banners) { $fails += "content starts $got under the header bar (rule $under): $($first.kind)" }
    }
    # The page's margin from the sidebar: 28, 24 under 1180 points.
    $side = $rects | Where-Object kind -eq 'sidebar' | Select-Object -First 1
    $margin = if ($wide) { 28 } else { 24 }
    if ($side -and [math]::Abs(($head.x0 - $side.x1) - $margin) -gt $EPS) { $fails += "margin {0} from the sidebar (rule {1})" -f [math]::Round($head.x0 - $side.x1, 1), $margin }
    # Left edge: the header bar's.
    $left = ($top | Measure-Object -Property x0 -Minimum).Minimum
    if ([math]::Abs($left - $head.x0) -gt $EPS) { $fails += "left edge {0} off the header bar's" -f [math]::Round($left - $head.x0, 1) }
    # Right edge: the rightmost block ends with the header bar, and nothing goes past it. Fleet > Where to buy's card is
    # narrow on purpose; the Kit is laid out for 1600x1000 only.
    $right = ($top | Measure-Object -Property x1 -Maximum).Maximum
    $exempt = ($view -like 'Fleet-buy*') -or ($view -like 'Kit-*' -and -not ($view -like '*-1600x1000'))
    if ([math]::Abs($right - $head.x1) -gt $EPS -and -not $exempt) {
        $far = $top | Sort-Object x1 -Descending | Select-Object -First 1
        $fails += "right edge {0} off the header bar's: {1} at y {2}" -f [math]::Round($right - $head.x1, 1), $far.kind, [math]::Round($far.y0)
    }
    # Overlaps: two page-level blocks on top of each other (a column pushed wider than its share).
    for ($i = 0; $i -lt $top.Count; $i++) {
        for ($j = $i + 1; $j -lt $top.Count; $j++) {
            $p = $top[$i]; $q = $top[$j]
            $w = Get-Overlap $p.x0 $p.x1 $q.x0 $q.x1
            $h = Get-Overlap $p.y0 $p.y1 $q.y0 $q.y1
            if ($w -gt 1 -and $h -gt 1) { $fails += "overlap: $($p.kind) and $($q.kind) share {0} x {1} at y {2}" -f [math]::Round($w), [math]::Round($h), [math]::Round([math]::Max($p.y0, $q.y0)) }
        }
    }
    # Vertical gaps: each page-level block and the lowest one ending above it in its column (under a row of cards side
    # by side, the taller one's).
    foreach ($b in $top) {
        $above = @($top | Where-Object { $_ -ne $b -and $_.y1 -le $b.y0 + $EPS -and (Get-Overlap $b.x0 $b.x1 $_.x0 $_.x1) -gt 4 })
        if ($above.Count -eq 0) { continue }
        $a = $above | Sort-Object y1 -Descending | Select-Object -First 1
        $gap = [math]::Round($b.y0 - $a.y1, 1)
        if ([math]::Abs($gap - 16) -le $EPS) { continue }
        if (Test-Allowed $view $a $b) { continue }
        $fails += "gap $gap between $($a.kind) ending at y $([math]::Round($a.y1)) and $($b.kind) under it"
    }
    return $fails
}

$failed = 0
$checked = 0
foreach ($size in $Sizes) {
    foreach ($v in $views) {
        $page, $tab = $v.Split('|')
        if ($Only -ne "" -and $page -ne $Only) { continue }
        $name = if ($tab) { "$page-" + ($tab -replace '[:,]', '_') } else { $page }
        $name = "$name-$size"
        $png = Join-Path $Out "$name.png"
        $json = "$png.layout.json"
        foreach ($f in @($png, $json, (Join-Path $Out "$name.layout.json"))) { if (Test-Path $f) { Remove-Item $f -Force -Confirm:$false } }
        if (Test-Path $state) { Remove-Item $state -Force -Confirm:$false }
        $cmd = "--page `"$page`" --screenshot `"$png`" --mute --size $size"
        if ($tab) { $cmd += " --tab $tab" }
        $p = Start-Process -FilePath $Exe -ArgumentList $cmd -PassThru -WindowStyle Hidden
        $null = $p.Handle
        try { $p.PriorityClass = 'BelowNormal' } catch {}
        if (-not $p.WaitForExit(90000)) { Stop-Process -Id $p.Id -Force -Confirm:$false; Write-Output "TIMEOUT $name"; $failed++; continue }
        $found = @($json, (Join-Path $Out "$name.layout.json")) | Where-Object { Test-Path $_ } | Select-Object -First 1
        if (-not $found) { Write-Output "NO LAYOUT $name (exit $($p.ExitCode))"; $failed++; continue }
        $checked++
        $fails = @(Test-View $name $found)
        if ($fails.Count -gt 0) {
            $failed++
            Write-Output "FAIL $name"
            $fails | ForEach-Object { Write-Output "     $_" }
        } elseif (-not $Keep) {
            Remove-Item $png, $found -Force -Confirm:$false -ErrorAction SilentlyContinue
        }
    }
}
Write-Output "$checked views checked, $failed failed. PNGs and layouts of the failures are in $Out."
if ($failed -gt 0) { exit 1 }
