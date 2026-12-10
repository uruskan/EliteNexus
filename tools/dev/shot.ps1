# Off-screen UI screenshot of a debug build: the window opens at -20000,-20000 with no taskbar
# button, so it never appears over the game. Saves target\shots\<Out>.png and exits; never uploads.
#   powershell -File tools\dev\shot.ps1 -Page Exobiology -Tab untouched -Out bonus -Size 1300x900 -Delay 20
# -Page: a sidebar page (Dashboard, Exploration, Exobiology, Navigation, Market, ...), or Kit: the UI
#        kit, every token and component of docs/DESIGN.md with sample data (-Tab colour, type,
#        space, components, choosing, data, tables, messages, charts, patterns or filters).
# -Tab:  market sections (abnormal, database, ...), galaxy (whole-galaxy map), recent / find /
#        history / unsold / codex (Exploration; recent: Current system in Newest First order, recent-body with a body open too; body:
#        Current system with its most valuable body's details open), untouched / known (Exobiology >
#        Find planets), where / where:Monazite /
#        where-route (Mining > Where to mine (Rhino): near you, near you for that material, or along a route
#        towards Colonia; where-idle: near you before Search), clear-unsold (Exobiology > This system, the unsold list's Clear list
#        asking to confirm). find, untouched, known and the where tabs (not where-idle) start their search on the first
#        frame, so give them -Delay 15-25 for Spansh. routes (Market > Trade routes) and hotspots
#        (Mining > Ring hotspots; hotspots-idle waits for Find hotspots) search the local database on the first frame too, station
#        (Market > Station) opens four markets side by side (station-5: the five nearest orbital
#        stations', the list hidden; station-sell: under Sell here), rares opens Find commodity's Rare
#        Goods on Every rare good, browse opens Find commodity with its
#        search field's whole list open, and pick opens it with its first row picked.
#        With -Page Hud: glare or cockpit (those tabs), or a preset name (mocha, royalpurple, ...)
#        to start the HUD colours tab from; add ,options (empireblue,options) to open the
#        protection's options, or ,hue:<degrees> (mocha,hue:120; 0 to 360) to set the Colour
#        slider on top of the theme; ,matrix shows the nine numbers, ,share the pasted-theme box,
#        ,bottom the page scrolled to its end;
#        cockpit,install and cockpit,remove show what Install and Remove ask first (nothing is
#        written). Set ELITE_NEXUS_GAME_DIR to show the page for a test copy of the
#        game folder instead of the real one (AGENTS.md says how to fake the installed hook).
#        With -Page Navigation: carrier, exact or neutron opens that planner; route-carrier opens
#        the fleet carrier planner and presses Route my ship here on the first frame;
#        route-neutron plots a neutron route from where you are to the Witch Head Nebula, and
#        plan-carrier plots your carrier's jumps there (give each -Delay 15-25 for Spansh);
#        carrier-admin scrolls down to the nearest carrier administration, plan-admin then
#        presses its Plan the carrier's jumps there (-Delay 15-30).
#        With -Page Fleet: buy opens Where to buy with the current ship's build, every row
#        ticked (a second ship like it), and searches on the first frame (give it -Delay 15-25
#        for Spansh); buy-one searches for one module (a 6A frame shift drive) the same way;
#        buy-build opens A whole build with nothing loaded (the paste box and your ships);
#        plan opens Plan a loadout with the map of the current ship, plan-fsd with its frame
#        shift drive picked and engineering planned for it; plan-armour / plan-weapon / plan-pick
#        pick the bulkheads, the first hardpoint or the first empty optional slot (all that
#        fits it listed); plan-preview / plan-same / plan-core hold the pointer on a blueprint, on Same
#        on the other N or on Lightest (D); plan-buy / plan-save open what to buy or the name to
#        save under; plan-overview opens the cost's detail; plan-hull:<part of a name> any hull,
#        plan-new at its start (a hull, one of your ships, a saved or pasted build, and
#        every hull), plan-hull with a new Python as a shipyard sells it; plan-defence,
#        plan-weapons, plan-power, plan-travel and plan-compare open that panel for the
#        current ship (Compare: beside the hull as a shipyard sells it; Weapons: against an
#        Anaconda as sold).
#        With -Page Engineering: materials, engineers, engineers:selene (that engineer's whole
#        way open; any part of a name without spaces), suits, synthesis, merc (the planner on a
#        Merc Coins blueprint), rolls (four hull reinforcement packages, the rolls at each grade
#        open), list (two sample plans shown in place of an empty wishlist, never
#        saved, so the shopping list and its trades show), or get (four hull reinforcement packages, with Where to get open on the first raw
#        material they're short of, scrolled to it; give it -Delay 15-25 for Spansh).
#        With -Page Statistics: career, activity, ships or all opens that tab; activity-7,
#        activity-all and ships-all open it for that period, activity-table with its charts as
#        tables.
#        With -Page Carrier: carrier-top shows the page from its top, carrier-cargo scrolls to the Cargo panel, carrier-cargo-edit opens its
#        editor on the first commodity too.
#        With -Page Logbook: journal, travel, docking or ledger opens that tab; journal-open opens
#        Every event with the newest event's JSON showing, journal-search:Sol with a search of
#        every line for those words run.
#        With -Page Combat: guide opens How to fight legally, elections Fights near you with Elections
#        switched on (give Fights near you -Delay 5: a journal's systems reach the galaxy database
#        after the first query, so a fresh data folder needs a second run).
#        With -Page Bgs: merits-table shows Merits by day as its table; faction shows the Faction tab with a
#        sample faction (faction-more, faction-table, faction-since, faction-7d, faction-war, faction-day1,
#        faction-small, faction-first, and as its map faction-map, faction-map-war, faction-map-day1, faction-map-small: see AGENTS.md;
#        give them -Delay 6 for the scroll).
#        With -Page Settings: display scrolls to the Display card (Hide explanations, Show closed texts again);
#        voice scrolls to Voice's Speak these with its first group (Exploration) open.
#        With -Page Accounts: sync shows every service switched on with sample states (an upload
#        accepted, one paused, an error, Inara's key confirmed), from a copy never saved or applied.
#        On any page, with -JournalDir holding two commanders or more: cmdr-open opens the commander switcher's list,
#        cmdr-other shows a commander who isn't the one in the game (the band and Back); combine them with a page's own
#        tab, e.g. sidebar-icons,cmdr-open or journal,cmdr-other.
#        On any page: welcome shows the first-run welcome sheet (a fresh data folder hasn't seen it).
#        On any page: support shows the support card of each start with its countdown running,
#        support-close with the countdown over and Close showing, support-thanks as a commander in
#        data/supporters.txt sees it (other shots never show it).
#        On any page: update, update-blocked, update-download, update-ready, update-failed,
#        update-notes or updated shows the update banner in that state, for a made-up next
#        version (a beta build: the next beta) with notes from CHANGELOG.md (with -Page Settings,
#        About's Updates row too). sidebar-full or sidebar-icons (-hover) combine with any of these
#        or a page's own tab: update,sidebar-full.
# -JournalDir: read a test journal folder instead of the real one (test runs never upload).
# -Overlay: an overlay moment with sample content, compact and expanded (jump, hyperspace, route, arrival, fss, bio, approach, approach-trade,
#        sampling, close, mining, trade, trade-unlisted, idle, docking, docked, station, carrier, cooldown, carriers, two, two-cooldown, alert, quiet).
# -Demo: a sample Ask conversation, an alert banner, sample alerts in the alert history and ten
#        minutes of the toolbar's EDDN trend line; with -Tab bell the history (the list under the
#        toolbar's bell) is open.
# -Exe: another build (e.g. one from your own CARGO_TARGET_DIR). The data folder is the build's own
#        (target\debug\nexus-data).
param(
    [string]$Page = "Dashboard",
    [string]$Out = "shot",
    [string]$Size = "",
    [string]$Tab = "",
    [switch]$Demo,
    [double]$Delay = 0,
    [string]$Exe = "",
    [string]$JournalDir = "",
    [string]$Overlay = "",
    [int]$TimeoutSec = 120
)
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if ($Exe -eq "") {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $Exe = Join-Path $target 'debug\EliteNexus.exe'
}
[System.Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal'
$shots = Join-Path $root 'target\shots'
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$png = Join-Path $shots "$Out.png"
if (Test-Path $png) { Remove-Item $png -Force -Confirm:$false }
$cmd = "--page `"$Page`" --screenshot `"$png`" --mute"
if ($Size -ne "") { $cmd += " --size $Size" }
if ($Tab -ne "") { $cmd += " --tab $Tab" }
if ($Demo) { $cmd += " --demo" }
if ($Overlay -ne "") { $cmd += " --overlay $Overlay" }
if ($JournalDir -ne "") { $cmd += " --journal-dir `"$JournalDir`"" }
if ($Delay -gt 0) { $cmd += " --shot-delay $Delay" }
$p = Start-Process -FilePath $Exe -ArgumentList $cmd -PassThru -WindowStyle Hidden
$null = $p.Handle
$p.PriorityClass = 'BelowNormal'
if (-not $p.WaitForExit($TimeoutSec * 1000)) {
    Stop-Process -Id $p.Id -Force -Confirm:$false
    Write-Output "TIMEOUT"
    exit 1
}
if (-not (Test-Path $png)) { Write-Output "NO PNG (exit $($p.ExitCode))"; exit 1 }
Write-Output "saved $png"
# -Size is in points. A display scaled above 100 % saves a larger PNG of the same layout: say so, from the PNG's header.
if ($Size -match '^(\d+)x(\d+)$') {
    $rw = [double]$Matches[1]; $rh = [double]$Matches[2]
    $fs = [IO.File]::OpenRead($png); $b = New-Object byte[] 24; $null = $fs.Read($b, 0, 24); $fs.Close()
    $w = ([int]$b[16] -shl 24) -bor ([int]$b[17] -shl 16) -bor ([int]$b[18] -shl 8) -bor [int]$b[19]
    $h = ([int]$b[20] -shl 24) -bor ([int]$b[21] -shl 16) -bor ([int]$b[22] -shl 8) -bor [int]$b[23]
    if ($w -ne $rw -or $h -ne $rh) {
        $sx = $w / $rw; $sy = $h / $rh
        if ([math]::Abs($sx - $sy) -lt 0.02 -and $sx -gt 1) {
            Write-Output ("PNG is {0}x{1}: the display is scaled to {2:0} % and -Size is in points, so this is the layout for {3}." -f $w, $h, ($sx * 100), $Size)
        } else {
            Write-Output "PNG is $($w)x$($h), not $Size."
        }
    }
}
