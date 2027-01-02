# PulseTv

Een mediaspeler voor je eigen IPTV-afspeellijsten, volledig in Rust, voor Windows, macOS en Android. Eén codebase, eigen naam en vormgeving.

De app bevat geen zenders, streams of andere inhoud. Je voegt zelf een lijst toe waar je recht op hebt.

## Wat de app kan

- M3U- en M3U8-lijsten van een internetadres of uit een bestand, en Xtream Codes-accounts met live-tv, films en series.
- Startscherm **Voor jou** met een grote afbeelding en rijen: laatst bekeken, favorieten, films, series en zenders.
- Live-tv naast de zenderlijst, met het programma van nu en straks. Klik op het beeld voor groot beeld.
- Live-tv **opnemen** met de rode knop, en terugkijken bij **Kijk terug**. Je kunt ondertussen door de app bladeren. De opname stopt als je van zender wisselt, de app sluit of hem op Android naar de achtergrond stuurt. Opnames staan in `Video's/PulseTv` (Windows), `Films/PulseTv` (Mac) of de app-map (Android).
- Een programma dat later komt opzoeken bij **Zoeken** of **Gids** en vooraf laten **opnemen**, ook terwijl je iets anders kijkt. De app moet dan open staan (op de computer mag hij geminimaliseerd zijn). Kijk je ondertussen iets anders, dan gebruikt dat twee verbindingen bij je aanbieder.
- Is je aanbieder een eigen **HSS-server** en mag je daar opnemen, dan neemt de server op: met de rode knop, vanuit **Gids** en vanuit **Zoeken**. De app mag dan dicht. Je kijkt de opname terug bij **Kijk terug**, onder **Op de server**. Daar zet je het ook uit, als je liever op dit apparaat opneemt.
- Een speler met zwevende glazen knoppen: 10 seconden terug of vooruit, pauze, een tijdbalk en volledig scherm.
- Geluidsspoor, ondertiteling, volume en het apparaat voor het geluid kiezen in de speler. De app onthoudt je keuze.
- **Direct geluid** stuurt Dolby en DTS onbewerkt naar een receiver of soundbar.
- De volgende aflevering start vanzelf. Bij de aftiteling staat er een knop om meteen door te gaan.
- **Intro overslaan**: de app vergelijkt beelden van afleveringen die je bekijkt. Na twee afleveringen van een seizoen, elk vanaf het begin, kent hij het intro; vanaf de derde staat de knop er. Bestanden met hoofdstukken hebben hem meteen.
- Sluit je het grote beeld, dan speelt het verder in een hoek van het scherm. Was het gepauzeerd, dan stopt het.
- Grootte op het scherm: van 60 tot 130%, bij Instellingen; kleiner toont op een grote tv meer tegelijk.
- Info over de stream: een balk met codec, fps, gemiste beelden, bitrate en geluid, aan en uit bij Beeld of met de toets I.
- Opschalen (staat standaard uit, aan te zetten bij Beeld in de speler): beeld met een lage resolutie wordt scherper vergroot met wat je videokaart zelf biedt: NVIDIA RTX Video of Intel Video Super Resolution (Windows), Apple MetalFX (macOS 13 of nieuwer). Op alle andere apparaten met AMD FSR 1; nieuwere FSR-versies hebben gegevens nodig die alleen games hebben.
- **Kwaliteit van opschalen**: een schuif van zacht naar scherp, met meer detail en diepte.
- Ruis verminderen, op elk apparaat.
- Korte of volledige namen van afleveringen, te kiezen bij **Beheer**.
- Filter op taal, als je aanbieder die in de naam of categorie zet, zoals `(TR)`, `(MULTI)` of `|DE|`.
- Zenderlijst met zoeken (hoofdletters en accenten maken niet uit), categorieën, favorieten en recent bekeken.
- Live-tv (HLS), films (mp4, mkv) en RTSP, afgespeeld door VLC.
- Programmagids (XMLTV, ook gecomprimeerd) van gisteren tot en met drie dagen vooruit.
- Films en series met poster en beschrijving. Je kijkt verder waar je gebleven was, ook bij series, en balkjes laten zien hoe ver je bent. De app opent waar je hem sloot.
- **Android TV**: PulseTv staat tussen de apps op je tv of tv-box, en je bedient alles met de afstandsbediening: pijltjes, OK en terug. Tijdens live-tv wissel je met omhoog en omlaag van zender, bij een film spring je met links en rechts 10 seconden. Met OK op de tijdbalk spoel je preciezer, en typen doe je op een toetsenbord in de app.
- Meerdere afspeellijsten en profielen. Elk profiel heeft eigen favorieten en kijkvoortgang.

## Taal

De app start in het Engels. Voor Nederlands kies je **Settings** (het tandwiel, op een telefoon in het profielmenu) en dan **Nederlands**. De namen hieronder zijn die van de Nederlandse versie.

## Een afspeellijst toevoegen

1. Kies **Beheer** en dan **Afspeellijst toevoegen**.
2. Kies het soort lijst:
   - **M3U-adres**: plak het adres van je aanbieder.
   - **M3U-bestand**: kies een `.m3u`- of `.m3u8`-bestand. De app bewaart een eigen kopie. Op Android zet je het bestand eerst via USB in `Android/data/nl.mijniptv.app/files`; daarna staat het in de lijst.
   - **Xtream Codes**: vul serveradres (met poort), gebruikersnaam en wachtwoord in. Heeft je lijst geen gebruikersnaam of wachtwoord, laat die velden dan leeg.
3. Heeft je lijst geen gids? Vul dan zelf het XMLTV-adres in.
4. Kies **Toevoegen**.

De gids ververst zichzelf bij het starten als hij ouder is dan 12 uur. De zenders vernieuw je met de knop naast de lijst bij **Beheer**.

## Bijwerken

Bij het starten vraagt de app aan `pulsetv.ondaylit.nl` of er een nieuwere versie is. Zo ja, dan verschijnt er een balk met **Bijwerken**. Op Windows kun je bij **Beheer** updates ook automatisch laten installeren. Op Android haalt de app een nieuwe versie zelf op en vraagt hij om te installeren; uitstellen kan, en uitzetten ook. Bij **Beheer** zie je welke versie je hebt en kun je zelf zoeken.

- **Windows:** de app downloadt de nieuwe versie, vervangt zichzelf en start opnieuw. De map moet beschrijfbaar zijn, dus zet hem niet in `Program Files`.
- **macOS:** je browser downloadt de nieuwe versie. Pak hem uit en vervang de app in Programma's.
- **Android:** je browser downloadt de nieuwe APK. Open die en bevestig de installatie.

Je afspeellijsten, favorieten en voortgang blijven staan. Voor de controle gaat er alleen een gewoon verzoek naar die site, zonder gegevens over jou of je lijsten.

## Bouwen

Je hebt [Rust](https://rustup.rs) 1.95 of nieuwer nodig. De bouwscripts halen VLC op bij NuGet; dat hoef je niet zelf te doen.

### Windows (x64)

Installeer de *Build Tools for Visual Studio* met "Desktopontwikkeling met C++" en daarna:

```powershell
powershell -ExecutionPolicy Bypass -File windows\build.ps1
```

De app staat in `target\PulseTv\`, met VLC in de map `libvlc` ernaast. Er is geen installatie nodig: start `mijn-iptv.exe` of zip de hele map.

Het installatieprogramma maak je daarna met [NSIS](https://nsis.sourceforge.io): `makensis -DVERSION=0.6.0 windows/setup.nsi`. Het installeert voor één gebruiker, zonder beheerdersrechten, in `%LOCALAPPDATA%\Programs\PulseTv`.

### macOS (Apple-chip: 11 of nieuwer, Intel: 10.13 of nieuwer)

```bash
xcode-select --install
macos/build.sh
```

Dit maakt één app voor beide soorten Macs (eenmalig nodig: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`). GitHub bouwt hem en test hem op beide soorten bij elke nieuwe versie, of als je bij **Actions** de workflow **macOS** start. Hij staat dan een dag onder **Artifacts**. `cargo run` op een Mac heeft `MIJN_IPTV_VLC` nodig, met de map `Contents/Resources/libvlc` uit een gebouwde app.

De app heeft geen handtekening van Apple, want die vraagt een betaald ontwikkelaarsaccount. De eerste keer openen gaat zo: probeer de app te openen, ga naar **Systeeminstellingen**, **Privacy en beveiliging**, en kies **Open toch**.

### Android (8.0 of nieuwer)

Nodig: Linux, macOS of WSL met JDK 17, `curl`, `zip` en `unzip`, en de Android-SDK met NDK:

```bash
sdkmanager "platforms;android-35" "build-tools;35.0.0" "platform-tools" "ndk;27.2.12479018"
rustup target add aarch64-linux-android
export ANDROID_HOME=<map van de SDK>
android/build.sh
adb install -r target/mijn-iptv.apk
```

`android/build.sh aarch64 armv7 x86_64` bouwt ook voor oudere toestellen en de emulator; voeg die doelen eerst toe met `rustup target add`.

Het script ondertekent met je lokale debugsleutel. Zet voor een eigen sleutel `MIJN_IPTV_KEYSTORE` en `MIJN_IPTV_KEYSTORE_PASSWORD`.

### Linux, om te ontwikkelen

```bash
sudo apt install libvlc5 vlc-plugin-base
cargo run
cargo test -- --include-ignored
```

### Een nieuwe versie uitbrengen

Verhoog `version` in `Cargo.toml` (en `Cargo.lock`, met `cargo check`) en push naar `main`. GitHub bouwt en test dan alles en bewaart het als release `v<versie>`. Download die bestanden en lever ze met `site/deliver.sh <versie> <map>` aan Daylit. Ze komen eerst op Test; met de knop in Mijn Daylit komen ze op [pulsetv.ondaylit.nl](https://pulsetv.ondaylit.nl) en ziet iedereen de nieuwe versie. De site bewaart de nieuwste en de vorige.

De **webversie** staat in `web/`: een pagina en een kleine server in Rust. De server leest de lijst en geeft de video door, omdat een browser op een https-site niets van http mag laden. Er is een toegangscode nodig en adressen in het eigen netwerk worden geweigerd. Films in MKV en geluid in AC3 spelen in de meeste browsers niet. De tests draai je met `cargo test` in `web/`.

Een testversie, **t.PulseTv**, maak je met `site/test.sh <nummer>` en lever je met `site/deliver.sh`, samen met de site en de webversie. Die staat als aparte app naast de gewone, met eigen gegevens, en haalt zijn updates van [t.pulsetv.ondaylit.nl](https://t.pulsetv.ondaylit.nl). De bestanden:

- `PulseTv-setup.exe`: het installatieprogramma voor Windows
- `PulseTv-windows-x64.zip`: de hele map, voor Windows zonder installatie
- `PulseTv-macos.zip` en `PulseTv-android.apk`: voor nieuwe installaties
- `mijn-iptv.exe` (zonder de VLC-map): voor updates in de app op Windows
- `MijnIPTV-macos.zip` en `mijn-iptv.apk`, alleen op GitHub: voor updates vanaf versie 0.8.0 of ouder

Eenmalig nodig: het geheim `ANDROID_KEYSTORE_BASE64` in **Settings**, **Secrets and variables**, **Actions**, met de uitvoer van `base64 -w0 <sleutelbestand>`. Gebruik altijd **dezelfde sleutel**, anders weigert Android de update. Zet de sleutel nooit in de repo.

Bijwerken op Windows vervangt alleen het programma. Heeft een versie een andere VLC nodig, dan moeten gebruikers het installatieprogramma opnieuw uitvoeren of de zip opnieuw uitpakken.

## Toetsen

| Toets | Doet |
| --- | --- |
| Tab, Enter | Door de app lopen en kiezen |
| Esc | Terug, of volledig scherm uit |
| Spatie | Pauzeren of verder |
| Pijl links, rechts | 10 seconden terug of vooruit |
| Pijl omhoog, omlaag, muiswiel | Volume |
| M | Dempen |
| S | Intro overslaan, als de knop er staat |
| N | Volgende aflevering |
| F of F11 | Volledig scherm (in de speler) |

## Indeling

| Bestand | Inhoud |
| --- | --- |
| `src/db.rs` | Datamodel en SQLite |
| `src/m3u.rs`, `xtream.rs`, `xmltv.rs` | Lezen van lijsten, accounts en gidsen |
| `src/import.rs` | Ophalen en opslaan |
| `src/vlc.rs` | Koppeling met libvlc |
| `src/intro.rs` | Intro en aftiteling herkennen |
| `src/player.rs`, `app.rs` | Afspeelscherm en de overige schermen |
| `src/update.rs` | Nieuwe versies zoeken en installeren |
| `src/enhance*.rs` | Ruis verminderen, en opschalen via NVIDIA, Intel of Apple |
| `src/yuv.rs` | Beeld als helderheid en kleur apart tekenen, op Android |
| `src/upscale.rs`, `glass.rs` | Opschalen met FSR 1 en matglas op de grafische kaart |
| `src/keyboard.rs` | Toetsenbord in de app, alleen op een tv |
| `src/loaded.rs` | Schat hoeveel van een film al geladen is |
| `src/remote.rs` | Bediening met een afstandsbediening. Op een computer te proberen met `PULSETV_TV=1` en de pijltjestoetsen |
| `src/swipe.rs` | Vegen over rijen: omhoog en omlaag verschuift de pagina |
| `src/platform.rs` | Verschillen tussen Windows, macOS en Android |
| `tests/core.rs` | Tests, met een kleine nagebootste server |

## Goed om te weten

- Films worden niet gedownload en opnemen kan niet.
- Beeld boven Full HD wordt verkleind naar Full HD, omdat elk beeld via de processor naar het scherm gaat.
- Op Android stopt het afspelen als je de app verlaat, en gaat het verder als je terugkomt.
- Op Android verbergt de speler de klok en de navigatiebalk, en draait het beeld mee met hoe je het toestel houdt. Eén tik toont of verbergt de knoppen; dubbeltikken links of rechts springt 10 seconden. Tablets krijgen de brede indeling van de computer.
- De APK werkt op 64-bits en 32-bits toestellen.
- Wachtwoorden van Xtream-accounts staan onversleuteld in de app-map op je apparaat. Veel aanbieders gebruiken `http`, dus ook onderweg zijn ze dan leesbaar.
- Google Play vraagt om bibliotheken met 16 KB-pagina's. De gebruikte VLC-versie voor Android (3.6.5) heeft die niet; zelf installeren kan wel.

## Licenties van onderdelen

- Video: [libvlc](https://www.videolan.org/vlc/libvlc.html), LGPL 2.1 of later. Los meegeleverd en dus te vervangen.
- Interface: [egui](https://github.com/emilk/egui), MIT of Apache 2.0.
- Opschalen: gebaseerd op AMD FidelityFX Super Resolution 1.0, MIT (`licenses/FSR.txt`).
- Iconen: Font Awesome Free, lettertype onder OFL 1.1 (`licenses/FontAwesome.txt`).
- Tekst: Open Sans, OFL 1.1.
- Overige Rust-pakketten staan in `Cargo.toml`.
