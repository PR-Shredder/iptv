# Kijkluik

Mediaspeler voor je eigen IPTV-afspeellijsten, voor Windows en Android. Eén codebase in .NET MAUI (C#, .NET 9).

> **Status:** in ontwikkeling. De kern is getest en de Android-app bouwt. De schermen en het afspelen zijn nog niet op een toestel getest, en de Windows-versie is nog niet gebouwd.

De app bevat geen zenders, streams of afspeellijsten. Je voegt zelf een bron toe waarvoor je de rechten hebt.

## Wat de app kan

- Afspeellijsten: M3U/M3U8 via adres of bestand, en Xtream Codes (live, films, series)
- Zoeken, filteren op categorie, favorieten en recent bekeken
- Afspelen met LibVLC: HLS, MPEG-TS, mp4, mkv en RTSP
- Programmagids (XMLTV, ook `.gz`) per dag, plus "nu op" in de zenderlijst
- Films en series met poster, omschrijving en verder kijken
- Meerdere afspeellijsten, en profielen met eigen favorieten en kijkvoortgang

## Een afspeellijst toevoegen

1. Open **Beheer** en kies **Afspeellijst toevoegen**.
2. Kies de soort:
   - **M3U via internetadres**: plak het adres van je aanbieder.
   - **M3U-bestand op dit apparaat**: de app bewaart een eigen kopie van het bestand.
   - **Xtream Codes**: vul serveradres met poort, gebruikersnaam en wachtwoord in.
3. Een gidsadres (XMLTV) is meestal niet nodig: de app gebruikt het adres uit de M3U of van de Xtream-server.

De gids koppelt programma's aan zenders via `tvg-id`. Zenders zonder `tvg-id` krijgen geen gids.

## Bouwen

Nodig: [.NET 9 SDK](https://dotnet.microsoft.com/download/dotnet/9.0).

### Windows

Vereist Windows 10 (1809) of nieuwer, 64-bit.

```powershell
dotnet workload install maui
dotnet run --project Kijkluik -f net9.0-windows10.0.19041.0
```

Of open `Kijkluik.sln` in Visual Studio 2022 met de workload *.NET Multi-platform App UI* en kies **Windows Machine**.

Een uitvoerbare map maken (zonder MSIX):

```powershell
dotnet publish Kijkluik -f net9.0-windows10.0.19041.0 -c Release -p:WindowsAppSDKSelfContained=true --self-contained
```

### Android

Vereist Android 5.0 (API 21) of nieuwer. De eerste keer de Android SDK en JDK installeren:

```bash
dotnet workload install maui-android
dotnet build Kijkluik -f net9.0-android -t:InstallAndroidDependencies -p:AndroidSdkDirectory=<map>/android-sdk -p:JavaSdkDirectory=<map>/jdk -p:AcceptAndroidSDKLicenses=true
```

Met een aangesloten toestel (USB-foutopsporing aan):

```bash
dotnet build Kijkluik -f net9.0-android -t:Run
```

Een APK maken:

```bash
dotnet publish Kijkluik -f net9.0-android -c Release -p:AndroidPackageFormat=apk
```

Geef de paden van SDK en JDK mee zoals hierboven als `dotnet` ze niet vindt. Onderteken een uitgave met je [eigen sleutel](https://learn.microsoft.com/dotnet/maui/android/deployment/publish-cli).

### Tests

```bash
dotnet test Kijkluik.Tests
```

## Pakketten en native bibliotheken

NuGet haalt alles op, inclusief de native VLC-bestanden.

| Pakket | Waarvoor | Licentie |
| --- | --- | --- |
| Microsoft.Maui.Controls | UI | MIT |
| CommunityToolkit.Mvvm | MVVM | MIT |
| Microsoft.Extensions.Http | IHttpClientFactory | MIT |
| sqlite-net-pcl | Opslag | MIT |
| LibVLCSharp.MAUI | Videoweergave | LGPL 2.1+ |
| VideoLAN.LibVLC.Android | libvlc voor arm64 en x64 | LGPL 2.1+ |
| VideoLAN.LibVLC.Windows | libvlc voor x64 | LGPL 2.1+ |

Iconen: Font Awesome Free (lettertype onder OFL 1.1, zie `licenses/FontAwesome.txt`). Tekst: Open Sans (OFL 1.1).

## Indeling

- `Kijkluik.Core`: datamodel, SQLite-repositories, M3U-, Xtream- en XMLTV-verwerking. Zonder UI, dus los te testen.
- `Kijkluik`: MAUI Shell, viewmodels en schermen. Platformcode staat in `Platforms/<platform>`; de speler gebruikt daar partial classes.
- `Kijkluik.Tests`: tests voor de kern.

## Toetsen in de speler (Windows)

Spatie: pauze. Pijl links/rechts: 10 seconden terug/vooruit. F of F11: volledig scherm. Esc: terug.

## Goed om te weten

- `net9.0` in plaats van `net8.0`: LibVLCSharp.MAUI levert de Android- en Windows-weergave alleen voor .NET 9 en 10. De ondersteuning van Microsoft voor .NET 8 en 9 stopte op 10 november 2026.
- De app staat onversleuteld `http` toe, omdat veel aanbieders niets anders hebben.
- Wachtwoorden van Xtream staan leesbaar in de database, in de privémap van de app. Android-back-ups zijn daarom uitgeschakeld.
- Google Play eist ondersteuning voor geheugenpagina's van 16 KB. De gebruikte `VideoLAN.LibVLC.Android` 3.6.5 heeft die nog niet; op toestellen zelf installeren kan wel.
