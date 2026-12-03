# Critic harness: plays the game on autoplay (sped up), then reports balance numbers.
#
#   powershell -ExecutionPolicy Bypass -File tools\critic.ps1 -Minutes 6 -Scale 4 -Out C:\temp\critic1
#
# Reads the [horse] log lines the game prints under HORSE_AUTOPLAY:
#   RESULT (one per horse per race), rear start, hurdle knocked, cow hit, wall hit, item used.
# "roster" is the AI's skill rank (0 = weakest rival, 4 = strongest; the player is the last index).

param(
    [double]$Minutes = 6,
    [double]$Scale = 4,
    [string]$Out = (Join-Path $env:TEMP "horse_critic"),
    [string]$Exe = "C:\Users\sam r\.cargo\targets\horse\debug\horse.exe",
    [switch]$Shots,
    [string]$Log
)

if (-not $Log) {
    New-Item -ItemType Directory -Force $Out | Out-Null
    $env:HORSE_AUTOPLAY = "1"; $env:HORSE_MUTE = "1"; $env:HORSE_TIMESCALE = "$Scale"
    Remove-Item Env:HORSE_CLOSEUP, Env:HORSE_BREED -ErrorAction SilentlyContinue
    if ($Shots) { $env:HORSE_SHOTS = $Out } else { Remove-Item Env:HORSE_SHOTS -ErrorAction SilentlyContinue }
    $Log = Join-Path $Out "log.txt"
    $p = Start-Process -FilePath $Exe -WorkingDirectory (Split-Path $PSScriptRoot) -WindowStyle Hidden -PassThru -RedirectStandardOutput $Log -RedirectStandardError (Join-Path $Out "err.txt")
    try { $p.PriorityClass = "BelowNormal" } catch {}
    Start-Sleep -Seconds ([int]($Minutes * 60))
    Stop-Process $p -Force -ErrorAction SilentlyContinue
    Start-Sleep 1
}

$lines = Get-Content $Log
$rid = 0
$res = foreach ($l in $lines) {
    if ($l -match "RESULT race=\d+ place=1 ") { $rid++ }
    if ($l -match 'RESULT race=(\d+) place=(\d+) name="([^"]*)" player=(\w+) roster=(\d+) skill=([-\d.]+) time=([-\d.]+) combat=(\d+) falls=(\d+) hp=([-\d.]+) top=([\d.]+)(?: grass=([\d.]+))?') {
        [pscustomobject]@{ Race = $rid; RunRace = [int]$matches[1]; Place = [int]$matches[2]; Name = $matches[3]; Player = $matches[4] -eq 'true'; Roster = [int]$matches[5]; Skill = [double]$matches[6]; Time = [double]$matches[7]; Combat = [int]$matches[8]; Falls = [int]$matches[9]; Hp = [double]$matches[10]; Top = [double]$matches[11]; Grass = $(if ($matches[12]) { [double]$matches[12] } else { 0.0 }) }
    }
}
$nRaces = @($res | Where-Object Place -eq 1).Count
$maxPlace = ($res | Measure-Object Place -Maximum).Maximum
"=== HORSE critic report: $nRaces races ==="
if ($nRaces -eq 0) { "no races finished"; return }

"`n-- Skill vs luck: finishing place by AI driving skill (-1 = you) --"
$res | Group-Object Skill | Sort-Object { [double]$_.Name } | ForEach-Object {
    $g = $_.Group
    $wins = @($g | Where-Object Place -eq 1).Count
    $last = @($g | Where-Object Place -eq $maxPlace).Count
    "skill {0,4} {1,-7} avgPlace {2:N2}  wins {3,2} ({4,3:N0}%)  last {5,2}  avgTop {6:N1}  avgCombat {7,5:N0}  falls/race {8:N2}  grass s/race {9:N1}" -f $_.Name, ($(if ($g[0].Player) { "(you)" } else { "" })), ($g | Measure-Object Place -Average).Average, $wins, (100 * $wins / $g.Count), $last, ($g | Measure-Object Top -Average).Average, ($g | Measure-Object Combat -Average).Average, ($g | Measure-Object Falls -Average).Average, ($g | Measure-Object Grass -Average).Average
}
# Spearman-ish: correlation between roster rank and place among AIs
$ai = $res | Where-Object { -not $_.Player }
if ($ai.Count -gt 3) {
    $mx = ($ai | Measure-Object Skill -Average).Average; $my = ($ai | Measure-Object Place -Average).Average
    $cov = 0; $vx = 0; $vy = 0
    foreach ($r in $ai) { $cov += ($r.Skill - $mx) * ($r.Place - $my); $vx += [math]::Pow($r.Skill - $mx, 2); $vy += [math]::Pow($r.Place - $my, 2) }
    "corr(skill, place) among AIs = {0:N2}   (-1 = pure skill, 0 = pure luck; aim for about -0.5 to -0.7)" -f ($cov / [math]::Sqrt($vx * $vy + 1e-9))
}
$winners = $res | Where-Object Place -eq 1
$upsets = @($winners | Where-Object { -not $_.Player -and $_.Skill -le 0.35 }).Count
"upsets (an AI of skill 0.35 or less won): $upsets / $nRaces"
$times = $winners | Where-Object Time -gt 0
if ($times) { "winning time avg {0:N1}s" -f ($times | Measure-Object Time -Average).Average }
$gaps = foreach ($r in 1..($res | Measure-Object Race -Maximum).Maximum) {
    $rr = $res | Where-Object { $_.Race -eq $r -and $_.Time -gt 0 } | Sort-Object Place
    if ($rr.Count -ge 2) { $rr[1].Time - $rr[0].Time }
}
if ($gaps) { "1st->2nd gap avg {0:N1}s (close racing < 3s)" -f ($gaps | Measure-Object -Average).Average }

"`n-- Combat --"
$pw = $res | Group-Object Race | ForEach-Object { $_.Group | Sort-Object Combat -Descending | Select-Object -First 1 }
"points leader also won the race: {0} / {1}" -f @($pw | Where-Object Place -eq 1).Count, @($pw).Count
"avg combat points per horse per race: {0:N0}" -f ($res | Measure-Object Combat -Average).Average

"`n-- Hazards (per race, whole field) --"
$count = { param($pat) @($lines | Where-Object { $_ -match $pat }).Count }
"hurdles knocked: {0:N1}   cows hit: {1:N1}   wall hits: {2:N1}   wall wipeouts: {3:N1}" -f ((& $count 'hurdle knocked') / $nRaces), ((& $count 'cow hit:') / $nRaces), ((& $count 'wall hit:') / $nRaces), ((& $count 'wipeout=true') / $nRaces)

"`n-- Rearing start --"
$lines | Where-Object { $_ -match 'rear start' } | ForEach-Object { if ($_ -match ': off=([-\d.]+) (.*)$') { $matches[2].Split('.')[0].Split('!')[0] } } | Group-Object | ForEach-Object { "{0,-22} {1}" -f $_.Name, $_.Count }

"`n-- Items: what gets used, and by whom (place when used) --"
$items = foreach ($l in $lines) { if ($l -match 'item used: .* (\w+) place=(\d+)') { [pscustomobject]@{ Item = $matches[1]; Place = [int]$matches[2] } } }
$items | Group-Object Item | Sort-Object Count -Descending | ForEach-Object { "{0,-14} x{1,-3} avg place when used {2:N1}" -f $_.Name, $_.Count, ($_.Group | Measure-Object Place -Average).Average }

"`n-- Your horse (autoplay driver) --"
$res | Where-Object Player | ForEach-Object { "race {0}: place {1}  combat {2}  falls {3}  top {4:N1}" -f $_.Race, $_.Place, $_.Combat, $_.Falls, $_.Top }
$runs = $lines | Where-Object { $_ -match 'run over' }
$runs

"`n-- Grid position (slot 0 = pole; humans start at the back) --"
$res | Group-Object Roster | Sort-Object { [int]$_.Name } | ForEach-Object { "slot {0}: avgPlace {1:N2}  wins {2}" -f $_.Name, ($_.Group | Measure-Object Place -Average).Average, @($_.Group | Where-Object Place -eq 1).Count }

"`n-- Shortcuts: does taking one pay off? --"
$took = @{}; $inRes = $false
$sc = foreach ($l in $lines) {
    if ($l -match '\[horse\] (.+) took the (GOAT TRAIL|OLD HIGHWAY)') { if ($inRes) { $took = @{}; $inRes = $false }; $took[$matches[1]] = $matches[2] }
    elseif ($l -match 'RESULT race=\d+ place=(\d+) name="([^"]*)"') { $inRes = $true; [pscustomobject]@{ Place = [int]$matches[1]; Way = $(if ($took[$matches[2]]) { $took[$matches[2]] } else { "main road only" }) } }
}
$sc | Group-Object Way | ForEach-Object { "{0,-15} n={1,-4} avgPlace {2:N2}  wins {3}" -f $_.Name, $_.Count, ($_.Group | Measure-Object Place -Average).Average, @($_.Group | Where-Object Place -eq 1).Count }

# The fair test: time over the stretch a shortcut skips, shortcut vs main road, scaled to a common top speed
# (so it doesn't matter which horses chose which way).
"`n-- Shortcut stretch times (scaled to top speed 30) --"
$seg = foreach ($l in $lines) { if ($l -match 'segment (.+) via=(\w+) t=([\d.]+) top=([\d.]+) skill=([\d.]+)') { [pscustomobject]@{ Kind = $matches[1]; Via = $matches[2]; T = [double]$matches[3] * [double]$matches[4] / 30.0 } } }
$seg | Group-Object Kind | ForEach-Object {
    $k = $_.Name; $g = $_.Group
    $sh = @($g | Where-Object Via -eq 'shortcut'); $mn = @($g | Where-Object Via -eq 'main')
    if ($sh.Count -and $mn.Count) {
        $a = ($sh | Measure-Object T -Average).Average; $b = ($mn | Measure-Object T -Average).Average
        "{0,-12} shortcut {1:N1}s (n={2})  main road {3:N1}s (n={4})  -> shortcut saves {5:N1}s" -f $k, $a, $sh.Count, $b, $mn.Count, ($b - $a)
    } else { "{0,-12} shortcut n={1}  main n={2} (not enough data)" -f $k, $sh.Count, $mn.Count }
}

"`n-- Terrain (per track built) --"
$lines | Where-Object { $_ -match 'trackcheck' } | Select-Object -Unique

# The fun check: mostly racing, skill matters, the odd ambush, not getting hit non-stop.
"`n-- Fun check --"
$hitLines = @($lines | Where-Object { $_ -match '\[horse\] hit: (.+) place=(\d+)' })
$hits = foreach ($l in $hitLines) { if ($l -match '\[horse\] hit: (.+) place=(\d+)') { [pscustomobject]@{ Name = $matches[1]; Place = [int]$matches[2] } } }
$youHits = @($hits | Where-Object Name -eq 'YOU').Count / $nRaces
$allHits = @($hits).Count / $nRaces / [math]::Max(1, $maxPlace)
$midHits = @($hits | Where-Object { $_.Place -ge 6 }).Count / $nRaces / [math]::Max(1, $maxPlace - 5)
$youFalls = ($res | Where-Object Player | Measure-Object Falls -Average).Average
"hits taken per race: you {0:N1}   average rider {1:N1}   mid/back-pack rider (6th+) {2:N1}" -f $youHits, $allHits, $midHits
$corr = 0; if ($ai.Count -gt 3) { $corr = $cov / [math]::Sqrt($vx * $vy + 1e-9) }
$checks = @(
    @{ Name = 'skill decides (corr <= -0.4)'; Ok = $corr -le -0.4; Val = '{0:N2}' -f $corr },
    @{ Name = 'you get hit now and then, not non-stop (<= 6 hits/race)'; Ok = $youHits -le 6; Val = '{0:N1}' -f $youHits },
    @{ Name = 'mid-pack riders not pummelled (<= 5 hits/race)'; Ok = $midHits -le 5; Val = '{0:N1}' -f $midHits },
    @{ Name = 'you mostly stay up (<= 1.5 falls/race)'; Ok = $youFalls -le 1.5; Val = '{0:N2}' -f $youFalls }
)
foreach ($c in $checks) { "{0,-4} {1,-58} {2}" -f $(if ($c.Ok) { 'OK' } else { 'FIX' }), $c.Name, $c.Val }