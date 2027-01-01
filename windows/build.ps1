# Bouwt target\MijnIPTV\: de app met VLC ernaast, klaar om te starten of te zippen.
$ErrorActionPreference = "Stop"
$vlcVersion = "3.0.24"
$target = "x86_64-pc-windows-msvc"
Set-Location (Join-Path $PSScriptRoot "..")

# Zo heeft de app geen Visual C++-pakket nodig op de pc van de gebruiker.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release --target $target
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$vlc = "target\libvlc-windows-$vlcVersion"
if (-not (Test-Path $vlc)) {
    Invoke-WebRequest "https://www.nuget.org/api/v2/package/VideoLAN.LibVLC.Windows/$vlcVersion" -OutFile "$vlc.zip"
    Expand-Archive "$vlc.zip" "$vlc.tmp" -Force
    Move-Item "$vlc.tmp" $vlc
}

$out = "target\MijnIPTV"
if (Test-Path $out) { Remove-Item $out -Recurse }
New-Item $out -ItemType Directory | Out-Null
Copy-Item "target\$target\release\mijn-iptv.exe" $out
Copy-Item "$vlc\build\x64" "$out\libvlc" -Recurse
Write-Host "Klaar: $out\mijn-iptv.exe"
