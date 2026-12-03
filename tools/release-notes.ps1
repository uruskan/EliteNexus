# Writes the notes of a release's GitHub page: what the release is, in short, GitHub's list of merged pull requests,
# the support buttons and the supporters. The release workflow runs it; run it yourself before tagging to read the
# page first:
#
#   powershell -File tools\release-notes.ps1 -Tag v0.9.0 -Target main -Out target\notes.md
#   powershell -File tools\release-notes.ps1 -Tag v0.9.0 -Heading Unreleased -Target main -Out target\notes.md
#
# The releases page folds a body after its first 10,000 characters ("Read more"), cutting whatever stands there in
# half. 0.8.2's page lost its sponsors that way. So the notes stay short: a section of CHANGELOG.md that fits is
# published whole; a longer one gives only its summary, the lines before its first "### " group, with a link to the
# whole section. Write that summary for every release that has more than a few entries.
#
# Works in Windows PowerShell 5.1 and PowerShell 7. Keep this file ASCII.
param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [string]$Repo = 'uruskan/EliteNexus',
    [string]$Out = 'out/notes.md',
    [string]$Changelog = 'CHANGELOG.md',
    [string]$Readme = 'README.md',
    # The section to read when the changelog hasn't been cut yet: "Unreleased".
    [string]$Heading = '',
    # The branch or commit the tag will be made on, for GitHub's generated notes before the tag exists.
    [string]$Target = '',
    # No calls to GitHub: no generated notes, and only the README's sponsors.
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'

# What GitHub shows before "Read more", what the whole page may take, and what the changelog's part may take of it.
$FoldAt = 10000
$PageBudget = 9500
$ChangelogBudget = 3500

# This version's "## [x.y.z]" section of CHANGELOG.md, up to the next "## " heading.
$version = $Tag.TrimStart('v')
$wanted = if ($Heading) { "^## $([regex]::Escape($Heading))\s*$" } else { "^## \[$([regex]::Escape($version))\]" }
$section = @()
$headingLine = ''
$inside = $false
foreach ($l in @(Get-Content $Changelog -Encoding UTF8)) {
    if ($l -match '^## ') { if ($inside) { break }; $inside = $l -match $wanted; if ($inside) { $headingLine = $l }; continue }
    if (-not $inside) { continue }
    # The file is hard-wrapped, but release pages turn every newline into a line break: join a wrapped line onto
    # the one before unless it starts a list item, a heading or a paragraph.
    $continues = $section.Count -gt 0 -and $section[-1].Trim() -and $l.Trim() -and $l -notmatch '^\s*(#|[-*]\s|\d+\.\s)'
    if ($continues) { $section[-1] = $section[-1] + ' ' + $l.Trim() } else { $section += $l }
}
function Remove-BlankEnds([string[]]$lines) {
    $a = 0; $b = $lines.Count - 1
    while ($a -le $b -and -not $lines[$a].Trim()) { $a++ }
    while ($b -ge $a -and -not $lines[$b].Trim()) { $b-- }
    if ($a -gt $b) { return @() }
    return @($lines[$a..$b])
}
$section = @(Remove-BlankEnds $section)
$notes = @()
if (-not $section) {
    $notes = @('See CHANGELOG.md for what changed.')
} elseif (($section -join "`n").Length -le $ChangelogBudget) {
    $notes = $section
} else {
    # Too long for the page: the summary, and a link to the rest. GitHub's anchor for a heading: lower case, without
    # punctuation, spaces as hyphens.
    $summary = @()
    foreach ($l in $section) { if ($l -match '^### ') { break }; $summary += $l }
    $summary = @(Remove-BlankEnds $summary)
    $pick = if ($summary) { $summary } else { $section }
    $kept = @()
    $length = 0
    foreach ($l in $pick) {
        if ($length + $l.Length + 1 -gt $ChangelogBudget) {
            Write-Warning "The changelog's part is cut at $ChangelogBudget characters: write a shorter summary before the section's first '### ' group."
            break
        }
        $kept += $l
        $length += $l.Length + 1
    }
    $anchor = (($headingLine -replace '^##\s+', '').ToLowerInvariant() -replace '[^a-z0-9 \-]', '') -replace ' ', '-'
    $ref = if ($Heading) { if ($Target) { $Target } else { 'main' } } else { $Tag }
    $notes = @(Remove-BlankEnds $kept)
    $notes += ''
    $notes += "**Everything in this release, entry by entry:** [CHANGELOG.md](https://github.com/$Repo/blob/$ref/$Changelog#$anchor)"
}

# GitHub's own notes (merged pull requests, new contributors, the compare link), generated here: the release action
# would add them at the very end, under the support buttons. If the API fails, the release goes out without them.
$generated = @()
if (-not $Offline) {
    $ghArgs = @('api', "repos/$Repo/releases/generate-notes", '-f', "tag_name=$Tag")
    if ($Target) { $ghArgs += @('-f', "target_commitish=$Target") }
    $ghArgs += @('--jq', '.body')
    try { $generated = @(& gh @ghArgs) } catch { $generated = @() }
    if ($LASTEXITCODE -ne 0 -or -not ($generated -join '').Trim()) { Write-Warning "GitHub's generated notes are left out"; $generated = @() }
}

# Every release page has the support buttons: the app is free, sponsoring is optional.
$thanks = @()
$thanks += '---'
$thanks += ''
$thanks += 'Elite Nexus is free, with no ads. If it helps you, you can sponsor it; nothing in the app depends on it.'
$thanks += ''
$thanks += '<a href="https://github.com/sponsors/uruskan"><img src="https://img.shields.io/badge/Sponsor-%E2%9D%A4-ea4aaa?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor on GitHub"></a> <a href="https://buymeacoffee.com/uruskan"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-%E2%98%95-ffdd00?style=for-the-badge&logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>'
# Under them, the supporters, first and apart with larger avatars: the public GitHub sponsors (private ones never;
# the first 100), read with the SPONSORS_TOKEN secret if there is one, else this run's token, then the README's
# Thanks section under its "**Sponsors**" line, where supporters from elsewhere (Buy Me a Coffee) are added by hand:
# a GitHub profile link brings an avatar, an item starting with a bold name is thanked by name. Then everyone else
# Thanks links to a GitHub profile (code, bug reports and ideas), in its order.
$sponsors = @()
if (-not $Offline) {
    try {
        $token = if ($env:SPONSORS_TOKEN) { $env:SPONSORS_TOKEN } else { $env:GH_TOKEN }
        if (-not $token) { throw 'no token (GH_TOKEN)' }
        $query = 'query { user(login: "uruskan") { sponsorshipsAsMaintainer(first: 100, activeOnly: false, includePrivate: false, orderBy: {field: CREATED_AT, direction: ASC}) { nodes { sponsorEntity { ... on User { login } ... on Organization { login } } } } } }'
        $r = Invoke-RestMethod -Method Post -Uri 'https://api.github.com/graphql' -Headers @{ Authorization = "bearer $token" } -ContentType 'application/json' -Body (@{ query = $query } | ConvertTo-Json)
        if ($r.errors) { throw (($r.errors | ForEach-Object { $_.message }) -join ' ') }
        $sponsors = @($r.data.user.sponsorshipsAsMaintainer.nodes | ForEach-Object { $_.sponsorEntity.login } | Where-Object { $_ })
    } catch { Write-Warning "GitHub sponsors couldn't be read, so only the README's are listed: $_" }
}
$named = @()
$others = @()
$group = ''
$inThanks = $false
foreach ($l in @(Get-Content $Readme -Encoding UTF8)) {
    if ($l -match '^## ') { if ($inThanks) { break }; $inThanks = $l -match '^## Thanks'; continue }
    if (-not $inThanks) { continue }
    if ($l -match '^\*\*([^*\[]+)\*\*\s*$') { $group = $Matches[1]; continue }
    $logins = @([regex]::Matches($l, '\]\(https://github\.com/([A-Za-z0-9-]+)\)') | ForEach-Object { $_.Groups[1].Value })
    if ($group -like 'Sponsor*') {
        $sponsors += $logins
        # "* **Name**" is thanked by name; "* **Name** ([their site](https://...))" with a link to that site.
        if ($l -match '^\s*[-*]\s+\*\*([^*\[\]]+)\*\*(?:\s*\(\[[^\]]+\]\((https?://[^)\s]+)\)\))?') {
            $named += if ($Matches[2]) { '[{0}]({1})' -f $Matches[1], $Matches[2] } else { $Matches[1] }
        }
    } else { $others += $logins }
}
# Each name once (logins ignore case), and a sponsor only among the sponsors.
$seen = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
$sponsors = @($sponsors | Where-Object { $seen.Add($_) })
$named = @($named | Where-Object { $seen.Add($_) })
$others = @($others | Where-Object { $seen.Add($_) })
$avatar = '<a href="https://github.com/{0}"><img src="https://avatars.githubusercontent.com/{0}?s={1}" width="{2}" height="{2}" alt="{0}" title="{0}"></a>'
if ($sponsors -or $named) {
    $names = @($sponsors | ForEach-Object { '[{0}](https://github.com/{0})' -f $_ }) + $named
    $thanks += ''
    $thanks += "**Elite Nexus is possible because of its supporters**: thank you, $($names -join ', '), and everyone who sponsors anonymously or bought a coffee!"
    if ($sponsors) { $thanks += ''; $thanks += ($sponsors | ForEach-Object { $avatar -f $_, 128, 64 }) -join ' ' }
}
if ($others) {
    $thanks += ''
    $thanks += "Thanks also to these commanders for code, bug reports and ideas, and to many more on the Frontier Forums ([who did what](https://github.com/$Repo#thanks)):"
    $thanks += ''
    $thanks += ($others | ForEach-Object { $avatar -f $_, 80, 40 }) -join ' '
}

# The page ends with the support buttons and the supporters. If it would run past the fold with GitHub's list in
# front of them, the list goes last instead: a folded list of pull requests loses nothing, folded sponsors do.
$page = $notes
if ($generated) { $page += ''; $page += $generated }
$page += ''
$page += $thanks
$text = ($page -join "`n") + "`n"
if ($text.Length -gt $PageBudget -and $generated) {
    Write-Warning "The notes are $($text.Length) characters, and the page folds at about ${FoldAt}: GitHub's list of pull requests goes under the supporters."
    $page = $notes + '' + $thanks + '' + $generated
    $text = ($page -join "`n") + "`n"
}
$upToThanks = (($notes + '' + $thanks) -join "`n").Length
if ($text.Length -gt $PageBudget -and $upToThanks -gt $PageBudget) {
    Write-Warning "The notes are $($text.Length) characters and the supporters end at $upToThanks, past where the page folds (about $FoldAt): shorten the summary in $Changelog."
}

$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$dir = Split-Path -Parent $path
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force $dir | Out-Null }
[IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "Release notes: $($text.Length) characters (changelog part $((($notes -join "`n")).Length), supporters end at $upToThanks; the page folds at about $FoldAt) -> $Out"
exit 0
