# Muted autoplay run that saves screenshots. Usage: .\shots.ps1 <exe> <shots-folder> [seconds] [extra env NAME=VALUE ...]
param([string]$Exe, [string]$Out, [int]$Secs = 120, [string[]]$Extra = @())
New-Item -ItemType Directory -Force $Out | Out-Null
$env:HORSE_AUTOPLAY = "1"
$env:HORSE_MUTE = "1"
$env:HORSE_NO_STEAM = "1"
$env:HORSE_SHOTS = $Out
foreach ($kv in $Extra) { $k, $v = $kv -split '=', 2; Set-Item "env:$k" $v }
$p = Start-Process $Exe -WorkingDirectory (Split-Path $Exe) -PassThru -RedirectStandardError "$Out\log.txt" -RedirectStandardOutput "$Out\out.txt"
if (-not $p.WaitForExit($Secs * 1000)) { Stop-Process $p -Force }
"done: $((Get-ChildItem $Out -Filter *.png).Count) shots"
