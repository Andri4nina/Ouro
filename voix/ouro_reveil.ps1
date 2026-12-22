# Ouro's wake phrase, spotted on this PC by Windows' own French recogniser.
# Started once by Ouro: one wav path per line in, one confidence (0 to 1) per
# line out. Ends with its input. ASCII only (accents are written as codes).
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$fr = [Globalization.CultureInfo]'fr-FR'
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($fr)
$leve = "l$([char]0xE8)ve toi"
$phrases = New-Object System.Speech.Recognition.Choices
foreach ($name in 'ouro', 'houro', 'ourau') { $phrases.Add("$name $leve") }
$builder = New-Object System.Speech.Recognition.GrammarBuilder
$builder.Culture = $fr
$builder.Append($phrases)
$engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar($builder)))
[Console]::Out.WriteLine('ready')
while ($null -ne ($path = [Console]::In.ReadLine())) {
    $best = 0.0
    try {
        $engine.SetInputToWaveFile($path)
        while ($r = $engine.Recognize()) { if ($r.Confidence -gt $best) { $best = $r.Confidence } }
    } catch { }
    try { $engine.SetInputToNull() } catch { }
    [Console]::Out.WriteLine($best.ToString([Globalization.CultureInfo]::InvariantCulture))
}
