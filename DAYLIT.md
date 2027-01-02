# Wat er nieuw is op branch `daylit`

Dit bestand hoort bij de branch `daylit` en wordt bij elke levering vernieuwd. Gebouwd op versie 0.9.7; `main` is er al in samengevoegd.

## Nieuw (2-1-2027)

- **Videochip op Android:** de app vroeg VLC nooit om de videochip, dus de processor deed al het werk. Op de Xsarius bleven er van 60 beelden per seconde 15 over. Nu doet de chip het, en wat de chip niet kan doet de processor. Uit te zetten bij Instellingen. Zie `HARDWARE` in `src/vlc.rs`.
- **Android werkt zichzelf bij:** de app haalt een nieuwe versie op en vraagt dan om te installeren, met 30 seconden bedenktijd. Uitstellen kan met 4 uur of een dag. Hij vraagt het nooit tijdens kijken of opnemen, en niet als er binnen 15 minuten een opname begint. Zie `ask_update` in `src/app.rs` en `fetch_update` in `src/platform.rs`.
- **Afspeellijst blijft actueel:** de app werkt de lijst elke dag bij. Start een film niet, dan gebeurt dat meteen en probeert de app het daarna zelf opnieuw. Zie `refresh_old_list` in `src/app.rs`.
- **Afleveringen in rijen en kolommen:** lange seizoenen staan in delen van 24. De pagina opent bij de aflevering waar je gebleven was.
- **Favorieten leren mee:** wat je het meest kijkt staat vooraan. In de lijst kies je Meest bekeken, Laatst bekeken of A tot Z, en de categorieën zijn alleen die van je favorieten. Aan het eind van een volle rij staat een kaart "Alles".
- **Buffer in kleur in de infobalk:** groen, oranje of rood, bij films en afleveringen.
- **Toetsenbord op de tv:** toont voor welk veld je typt.
- **Bovenbalk:** wat erachter langs schuift is niet meer te lezen.

Het werk staat in losse commits, een per onderdeel. Er is een nieuwe test die met een nagebootste afstandsbediening over schermen loopt (`a_viewer_never_loses_the_choice`).

## Versie

0.9.8, staat al in `Cargo.toml` en `Cargo.lock`. Samenvoegen met `main` en pushen is genoeg om te bouwen.

## Getest

Alle tests zijn groen. De schermen zijn bekeken in de tv-stand op Linux, met een nagebootste aanbieder. De APK bouwt voor beide processors (arm64 en armv7).

## Niet getest, dus controleren na het bouwen

- Xsarius: een zender van 50 beelden per seconde en NL | OPENHAARD (60). Met Info over de stream aan staat er "videochip aan", en gemist loopt na de start niet verder op.
- Xsarius en telefoon: klopt de kleur van het beeld met de videochip? Zo niet, zet "Videochip gebruiken" uit en laat het weten.
- "videochip aan" in de infobalk is de instelling. Weigert de chip, dan neemt de processor het over zonder dat de balk het zegt; aan "getoond" en "gemist" is dat te zien.
- Android: het bijwerken is op een emulator gelukt tot en met de installer van Android, met een eigen testserver. Op een echt toestel kan het pas met de versie hierna. Android vraagt elke keer om bevestiging, en de eerste keer ook of PulseTv apps mag installeren.
