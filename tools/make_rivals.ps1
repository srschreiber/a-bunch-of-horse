# Records every rival's catchphrase (T in a race) with Windows' built-in voices, each at its own pitch and speed.
# Reads the names and phrases from RIVAL_PHRASES in src/data.rs, in order: assets/voice/rivals/0.wav, 1.wav, ...
Add-Type -AssemblyName System.Speech
$root = Split-Path $PSScriptRoot
$src = [IO.File]::ReadAllText((Join-Path $root "src\data.rs"), [Text.Encoding]::UTF8)
$block = [regex]::Match($src, 'RIVAL_PHRASES[^=]*= \[(.*?)\n\];', 'Singleline').Groups[1].Value
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$installed = @($s.GetInstalledVoices() | % { $_.VoiceInfo.Name })
$i = 0
foreach ($m in [regex]::Matches($block, '\("([^"]+)", "([^"]+)", (-?\d+), (-?\d+), (true|false)\)')) {
    $text = [Security.SecurityElement]::Escape($m.Groups[2].Value)
    $want = if ($m.Groups[5].Value -eq 'true') { 'Zira' } else { 'David' }
    $voice = $installed | ? { $_ -match $want } | Select -First 1
    if ($voice) { $s.SelectVoice($voice) }
    $p = [int]$m.Groups[3].Value; $r = [int]$m.Groups[4].Value
    $ssml = "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><prosody pitch='{0:+0;-0;+0}%' rate='{1:+0;-0;+0}%'>$text</prosody></speak>" -f $p, $r
    $s.SetOutputToWaveFile((Join-Path $root "assets\voice\rivals\$i.wav"), (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 22050, 'Sixteen', 'Mono'))
    $s.SpeakSsml($ssml)
    $i++
}
$s.Dispose(); "$i clips"
