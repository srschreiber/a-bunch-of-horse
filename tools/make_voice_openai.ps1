# Records the announcer, the taunts and every rival's catchphrase with OpenAI text-to-speech.
#
#   powershell -ExecutionPolicy Bypass -File tools\make_voice_openai.ps1            # everything
#   powershell -ExecutionPolicy Bypass -File tools\make_voice_openai.ps1 -Only go,taunt3,rivals/0
#
# Uses OPENAI_API_KEY if it's set, otherwise asks for a key (hidden, never saved). Costs a few cents.
# The text comes from the same places as the built-in voices: make_voice.ps1, TAUNTS in src/audio.rs and
# RIVAL_PHRASES in src/data.rs. Nothing in assets/voice changes unless every clip comes back.
# Players' own catchphrases are not made here: they stay on the robot voice.
param([string[]]$Only, [string]$Api = "https://api.openai.com/v1/audio/speech", [string]$Out)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = Split-Path $PSScriptRoot
if (-not $Out) { $Out = Join-Path $root "assets\voice" }
if ($Only) { $Only = @($Only | ForEach-Object { $_ -split "," }) }
function Read-Utf8($p) { [IO.File]::ReadAllText((Join-Path $root $p), [Text.Encoding]::UTF8) }

$jobs = New-Object System.Collections.ArrayList
function Add-Clip($file, $voice, $text, $how) { [void]$jobs.Add(@{ file = $file; voice = $voice; text = $text; how = $how }) }

# ---- announcer
# Every line has to sound like assets/voice/shot.wav ("Fine shootin', partner."): several takes are recorded
# and the closest one in pitch and tone is kept. shot itself is only re-recorded with -Only shot.
$narrator = "An old cowboy narrator with a very deep, gravelly, warm bass voice and a thick Texas twang. Dry, deadpan and unhurried, but not slow. He has seen everything and is mildly amused. Say it exactly like you would say: Fine shootin', partner."
# the carrot is announced by somebody else
$squeaky = "A tiny cartoon farmhand with an extremely high-pitched, squeaky, helium voice and a country accent. Beside themselves with excitement about a carrot. Very quick."
# how he says it
$drawl = @{
    go = "Well now. Here we go, partner."; fall1 = "Aaand he's down, partner."; fall2 = "Now that's gonna leave a mark."
    rocket = "Somebody done strapped a rocket to a horse. Lord help us."; poop = "Watch yer step out there, partner."
    flies = "Flies. Hate to see it, partner."; finallap = "Final lap, partner. Make it count."; win = "Well, I'll be. Ya won the whole damn thing."
    lose = "Dead last. Hang up them spurs, cowboy."; finish = "And that there's a finish."; bunch = "Well now. That's a bunch o' horse."
}
$block = [regex]::Match((Read-Utf8 "tools\make_voice.ps1"), '(?s)\$lines = \[ordered\]@\{(.*?)\n\}').Groups[1].Value
foreach ($m in [regex]::Matches($block, '(\w+)\s*=\s*"([^"]+)"')) {
    $id = $m.Groups[1].Value
    if ($id -eq "shot" -and $Only -notcontains "shot") { continue }
    $say = $m.Groups[2].Value
    if ($drawl[$id]) { $say = $drawl[$id] }
    if ($id -like "carrot*") { Add-Clip $id "coral" $say $squeaky; continue }
    Add-Clip $id "onyx" $say $narrator
}

# ---- title screen speech
$block = [regex]::Match((Read-Utf8 "src\data.rs"), '(?s)INTRO_LINES[^=]*= \[(.*?)\n\];').Groups[1].Value
$i = 0
foreach ($m in [regex]::Matches($block, '"([^"]+)"')) { Add-Clip "intro/$i" "onyx" $m.Groups[1].Value $narrator; $i++ }

# ---- taunts
$redneck = "A loud, cheerful country boy with a thick Southern accent, yelling across a racetrack from the back of a galloping horse. Big energy, quick, having the time of his life."
$block = [regex]::Match((Read-Utf8 "src\audio.rs"), '(?s)TAUNTS[^=]*= \[(.*?)\n\];').Groups[1].Value
$i = 0
foreach ($m in [regex]::Matches($block, '"([^"]+)"')) { Add-Clip "taunt$i" "ash" $m.Groups[1].Value $redneck; $i++ }

# ---- rivals (nobody uses the announcer's voice)
$cast = @{
    "Political Pete"    = @("echo", "A slick career politician giving a non-answer at a press conference. Smooth, insincere.")
    "Abraham Lincoln"   = @("ash", "A solemn 19th century statesman, a man with a low, weathered Kentucky voice, giving a historic speech. Grave and stately.")
    "Dale Earnhoof"     = @("ash", "A laid-back stock car driver with a Carolina accent. One flat word.")
    "Bucky McBuckface"  = @("verse", "An earnest young man who is tired of being asked about his name.")
    "Trailer Park Tina" = @("coral", "A raspy, fearless Southern woman making a threat with a smile.")
    "Cousin Earl"       = @("cedar", "A very slow, very deep backwoods voice. Friendly in an unsettling way.")
    "Whinnie the Pooh"  = @("ballad", "A sleepy, full, slightly guilty old man who has just eaten too much.")
    "Tractor Tom"       = @("cedar", "A stubborn old farmer denying the obvious.")
    "Saddle Sore Sue"   = @("shimmer", "A woman in real discomfort being very polite about it. Through gritted teeth.")
    "Biscuit"           = @("nova", "A tiny, delighted, squeaky voice. Pure joy.")
    "Sir Gallops-a-Lot" = @("ballad", "A pompous man who thinks he is a knight but is plainly from Alabama. Very pleased with himself.")
    "Hay Girl"          = @("nova", "A flirty, confident young woman. Drawn out, with a wink.")
    "Neigh Sayer"       = @("echo", "A bored, miserable man refusing. Completely flat.")
    "Glue Stick"        = @("verse", "A nervous man trying very hard to stay calm.")
    "Mane Event"        = @("coral", "A glamorous theatre star addressing her adoring public.")
    "Horse Lorde"       = @("shimmer", "A snooty Southern belle who thinks she is royalty, stating a technicality.")
    "Little Debbie"     = @("marin", "A sweet, chirpy Southern lady at a church picnic.")
    "Unstable Gary"     = @("verse", "A man who is clearly not doing better. Fast, wide-eyed, over-bright.")
    "Colt 45 (Juice)"   = @("ballad", "A very relaxed, slurring man insisting on something nobody believes.")
    "Hoof Hearted"      = @("cedar", "A smug man waiting for you to get the joke. Slow and deliberate.")
    "Spaghetti Legs"    = @("echo", "A wobbly, breathless man pretending everything is fine.")
    "Mr. Clip-Clop"     = @("echo", "A prim, precise gentleman. Each word perfectly separate.")
}
$block = [regex]::Match((Read-Utf8 "src\data.rs"), '(?s)RIVAL_PHRASES[^=]*= \[(.*?)\n\];').Groups[1].Value
$i = 0
foreach ($m in [regex]::Matches($block, '\("([^"]+)", "([^"]+)", -?\d+, -?\d+, (?:true|false)\)')) {
    $c = $cast[$m.Groups[1].Value]
    if (-not $c) { $c = @("ash", "A deadpan country rider.") }
    Add-Clip "rivals/$i" $c[0] ($m.Groups[2].Value -replace 'ing', "in'") ($c[1] + " Strong Southern country twang. Short, natural line reading, said out loud over the noise of a race.")
    $i++
}
if ($Only) { $jobs = @($jobs | Where-Object { $Only -contains $_.file }) }
if (-not $jobs.Count) { throw "No clips to record." }

Add-Type -TypeDefinition @'
using System; using System.IO; using System.Text;
public static class Pcm {
    // { median pitch in Hz, brightness } of a 16-bit mono 24 kHz clip
    public static double[] Voice(string path) {
        var b = File.ReadAllBytes(path); int at = b[0] == 82 && b[1] == 73 ? 44 : 0, n = (b.Length - at) / 4, rate = 12000;
        var x = new double[n];
        for (int i = 0; i < n; i++) x[i] = (BitConverter.ToInt16(b, at + i * 4) + BitConverter.ToInt16(b, at + i * 4 + 2)) / 65536.0;
        var f0 = new System.Collections.Generic.List<double>(); double d = 0, m = 1e-9;
        for (int i = 1; i < n; i++) { d += Math.Abs(x[i] - x[i - 1]); m += Math.Abs(x[i]); }
        int w = 600;
        for (int p = 0; p + w * 2 < n; p += 240) {
            double e = 0; for (int i = 0; i < w; i++) e += x[p + i] * x[p + i];
            if (e / w < 0.002) continue;
            double best = 0; int lag = 0;
            for (int l = rate / 320; l <= rate / 55; l++) {
                double c = 0, e2 = 1e-9; for (int i = 0; i < w; i++) { c += x[p + i] * x[p + i + l]; e2 += x[p + i + l] * x[p + i + l]; }
                c /= Math.Sqrt(e * e2); if (c > best + 0.02) { best = c; lag = l; }
            }
            if (best > 0.7) f0.Add((double)rate / lag);
        }
        f0.Sort();
        return new[] { f0.Count > 0 ? f0[f0.Count / 2] : 0.0, d / m };
    }
    // raw 24 kHz 16-bit mono -> trimmed, levelled wav
    public static void ToWav(string src, string dst) {
        var b = File.ReadAllBytes(src); int n = b.Length / 2, rate = 24000;
        var s = new float[n]; float peak = 0;
        for (int i = 0; i < n; i++) { s[i] = BitConverter.ToInt16(b, i * 2) / 32768f; peak = Math.Max(peak, Math.Abs(s[i])); }
        if (n < rate / 10 || peak < 0.01f) throw new Exception("empty clip");
        int a = 0, z = n - 1;
        while (a < z && Math.Abs(s[a]) < peak * 0.03f) a++;
        while (z > a && Math.Abs(s[z]) < peak * 0.03f) z--;
        a = Math.Max(0, a - rate / 40); z = Math.Min(n - 1, z + rate / 8);
        int len = z - a + 1;
        using (var w = new BinaryWriter(File.Create(dst))) {
            w.Write(Encoding.ASCII.GetBytes("RIFF")); w.Write(36 + len * 2); w.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16);
            w.Write(Encoding.ASCII.GetBytes("data")); w.Write(len * 2);
            for (int i = a; i <= z; i++) w.Write((short)(s[i] / peak * 0.92f * Math.Min(1f, (z - i) / 400f) * 32767));
        }
    }
}
'@

$key = $env:OPENAI_API_KEY
if (-not $key) {
    Write-Host ""
    Write-Host "Paste your OpenAI API key and press Enter. It stays hidden and is not saved." -ForegroundColor Yellow
    $sec = Read-Host "Key" -AsSecureString
    $key = (New-Object Net.NetworkCredential("", $sec)).Password
}
$key = "$key".Trim()
if (-not $key) { throw "No key given." }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("horse-voice-" + [Guid]::NewGuid().ToString("N"))
[void](New-Item -ItemType Directory -Force (Join-Path $tmp "rivals"), (Join-Path $tmp "intro"), (Join-Path $Out "intro"))
try {
    $like = [Pcm]::Voice((Join-Path $root "assets/voice/shot.wav"))
    $k = 0
    foreach ($j in $jobs) {
        $k++
        Write-Host ("[{0}/{1}] {2}: {3}" -f $k, $jobs.Count, $j.file, $j.text)
        $body = @{ model = "gpt-4o-mini-tts"; voice = $j.voice; input = $j.text; instructions = $j.how; response_format = "pcm" } | ConvertTo-Json
        $raw = Join-Path $tmp "raw.pcm"
        $wav = Join-Path $tmp ($j.file + ".wav")
        $takes = 1
        if ($j.voice -eq "onyx" -and $j.file -ne "shot") { $takes = 4 }
        if ($j.file -like "intro/*") { $takes = 2 }
        $bestScore = 1e9
        for ($take = 1; $take -le $takes; $take++) {
        for ($try = 1; ; $try++) {
            try {
                Invoke-WebRequest -UseBasicParsing -Uri $Api -Method Post -Headers @{ Authorization = "Bearer $key" } -ContentType "application/json" -Body ([Text.Encoding]::UTF8.GetBytes($body)) -OutFile $raw -TimeoutSec 60
                break
            } catch {
                $code = 0
                if ($_.Exception.Response) { $code = [int]$_.Exception.Response.StatusCode }
                if ($code -eq 401) { throw "OpenAI did not accept that key." }
                if ($try -ge 4) { throw "OpenAI request failed ($code): $($_.Exception.Message)  (429 usually means the account has no credit.)" }
                Start-Sleep -Seconds (4 * $try)
            }
        }
        $one = Join-Path $tmp "take.wav"
        [Pcm]::ToWav($raw, $one)
        $v = [Pcm]::Voice($one)
        $score = [Math]::Abs([Math]::Log([Math]::Max(1, $v[0]) / $like[0])) * 4 + [Math]::Abs([Math]::Log([Math]::Max(0.01, $v[1]) / $like[1]))
        if ($takes -eq 1 -or $score -lt $bestScore) { $bestScore = $score; Copy-Item -Force $one $wav }
        }
    }
    foreach ($j in $jobs) { Copy-Item -Force (Join-Path $tmp ($j.file + ".wav")) (Join-Path $Out ($j.file + ".wav")) }
    Write-Host "DONE: $($jobs.Count) clips recorded." -ForegroundColor Green
} catch {
    Write-Host "STOPPED: $($_.Exception.Message) Nothing was changed." -ForegroundColor Red
    exit 1
} finally {
    $key = $null
    Remove-Item -Recurse -Force $tmp
}
