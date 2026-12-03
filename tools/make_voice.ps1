# Regenerates the announcer lines in assets/voice/ (Windows only, built-in TTS, no downloads).
# Voice: an old, gravel-throated cowboy narrator. Windows "David" read low and a bit quick via SSML
# (the pitch-down resample below slows it back to a normal pace), warmed with a low-pass, and
# roughened with soft clipping.
#
#   powershell -ExecutionPolicy Bypass -File tools\make_voice.ps1            # all lines
#   powershell -ExecutionPolicy Bypass -File tools\make_voice.ps1 bunch kick # just these
#
# Catchphrases and taunts are NOT made here: they stay on the plain robot voice (catchphrase.rs).

param([string[]]$Only)

$lines = [ordered]@{
    go       = "Well. Here we go."
    fall1    = "Aaand... he's down."
    fall2    = "Now that... is gonna leave a mark."
    rocket   = "Somebody strapped a rocket... to a horse. Lord help us."
    buffalo  = "That ain't a horse, son. That's a buffalo."
    poop     = "Watch your step out there."
    flies    = "Flies. Hate to see it."
    shot     = "Fine shootin', partner."
    finallap = "Final lap. Make it count."
    win      = "Well, I'll be. You won the whole damn thing."
    lose     = "Dead last. Hang up the spurs, cowboy."
    finish   = "And that's a finish."
    kick     = "Never stand behind a horse."
    bunch    = "Well now. That's a bunch of horse."
    carrot   = "Carrot's ready, partner."
    carrot2  = "That carrot's good to go."
}

$voiceDir = Join-Path $PSScriptRoot "..\assets\voice"
Add-Type -AssemblyName System.Speech
Add-Type -TypeDefinition @'
using System;
using System.IO;
public static class Gravel {
    // Read a 16-bit mono PCM wav -> floats.
    static float[] Read(string path, out int rate) {
        var b = File.ReadAllBytes(path);
        int p = 12; rate = 22050; int dataAt = -1, dataLen = 0;
        while (p + 8 <= b.Length) {
            string id = System.Text.Encoding.ASCII.GetString(b, p, 4);
            int len = BitConverter.ToInt32(b, p + 4);
            if (id == "fmt ") rate = BitConverter.ToInt32(b, p + 12);
            if (id == "data") { dataAt = p + 8; dataLen = Math.Min(len, b.Length - p - 8); break; }
            p += 8 + len + (len & 1);
        }
        var s = new float[dataLen / 2];
        for (int i = 0; i < s.Length; i++) s[i] = BitConverter.ToInt16(b, dataAt + i * 2) / 32768f;
        return s;
    }
    static void Write(string path, float[] s, int rate) {
        using (var w = new BinaryWriter(File.Create(path))) {
            w.Write(System.Text.Encoding.ASCII.GetBytes("RIFF")); w.Write(36 + s.Length * 2);
            w.Write(System.Text.Encoding.ASCII.GetBytes("WAVEfmt ")); w.Write(16); w.Write((short)1); w.Write((short)1);
            w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16);
            w.Write(System.Text.Encoding.ASCII.GetBytes("data")); w.Write(s.Length * 2);
            foreach (var v in s) w.Write((short)Math.Max(-32767, Math.Min(32767, v * 32767)));
        }
    }
    public static void Process(string inPath, string outPath, double pitch, double grit) {
        int rate; var x = Read(inPath, out rate);
        // pitch down by resampling (also slows it: drawl)
        int n = (int)(x.Length / pitch);
        var y = new float[n];
        for (int i = 0; i < n; i++) {
            double t = i * pitch; int k = (int)t; double f = t - k;
            float a = x[Math.Min(k, x.Length - 1)], c = x[Math.Min(k + 1, x.Length - 1)];
            y[i] = (float)(a + (c - a) * f);
        }
        // gravel: soft clip with a slow, irregular amplitude flutter (vocal fry), then warm low-pass
        var rnd = new Random(7); double lp = 0, lp2 = 0, fl = 1, flT = 1;
        double cut = Math.Exp(-2 * Math.PI * 3600.0 / rate);
        float peak = 1e-4f;
        for (int i = 0; i < n; i++) {
            if (i % (rate / 90) == 0) flT = 1 - grit * 0.5 * rnd.NextDouble();
            fl += (flT - fl) * 0.02;
            double v = y[i] * 2.2 * fl;
            v = Math.Tanh(v * (1 + grit * 2)) / Math.Tanh(1 + grit * 2);
            lp = (1 - cut) * v + cut * lp; lp2 = (1 - cut) * lp + cut * lp2;
            y[i] = (float)lp2; peak = Math.Max(peak, Math.Abs(y[i]));
        }
        for (int i = 0; i < n; i++) y[i] = y[i] / peak * 0.9f;
        // trim the TTS's leading/trailing silence (keep 40 ms / 120 ms)
        int a0 = 0, a1 = n - 1;
        while (a0 < n && Math.Abs(y[a0]) < 0.03f) a0++;
        while (a1 > a0 && Math.Abs(y[a1]) < 0.03f) a1--;
        a0 = Math.Max(0, a0 - rate / 25); a1 = Math.Min(n - 1, a1 + rate / 8);
        var z = new float[a1 - a0 + 1];
        Array.Copy(y, a0, z, 0, z.Length);
        for (int i = 0; i < 200 && i < z.Length; i++) z[z.Length - 1 - i] *= i / 200f;
        Write(outPath, z, rate);
    }
}
'@

$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$s.SelectVoice("Microsoft David Desktop")
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(22050, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$tmp = Join-Path $env:TEMP "horse_voice_raw.wav"
foreach ($k in $lines.Keys) {
    if ($Only -and ($Only -notcontains $k)) { continue }
    $text = [System.Security.SecurityElement]::Escape($lines[$k])
    $ssml = "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><prosody pitch='x-low' rate='+50%'>$text</prosody></speak>"
    $s.SetOutputToWaveFile($tmp, $fmt)
    $s.SpeakSsml($ssml)
    $s.SetOutputToNull()
    $out = Join-Path $voiceDir "$k.wav"
    [Gravel]::Process($tmp, $out, 0.84, 0.35)
    "$k -> $out"
}
$s.Dispose()
try { Remove-Item -LiteralPath $tmp -ErrorAction Stop } catch {}
