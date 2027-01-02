# Van Daylit: wat er nieuw is op branch `daylit`

Dit bestand hoort bij de branch `daylit` en wordt bij elke levering vernieuwd. Gebouwd op versie 0.9.5.

## Nieuw (2-1-2027)

- **Info over de stream:** een grijze balk bovenin met beeldcodec en formaat, fps van de zender en wat er echt getoond wordt, gemiste beelden, bitrate, geluid, hoe vaak er gewacht is, fouten, en hoe lang een beeld onderweg is naar de grafische chip. Aan en uit bij Beeld in de speler, of met de toets I. De tekst wordt rood als er te weinig beelden op het scherm komen.
- **Lichter tekenen op Android (telefoon, tablet en tv-kastje):** het beeld gaat als helderheid en kleur apart naar de grafische chip (`src/yuv.rs`), 3 MB in plaats van 8 MB per beeld. Dit is bedoeld tegen het overslaan van beelden op de Xsarius. Met opschalen of ruis verminderen aan werkt het zoals voorheen. Windows, macOS en Linux veranderen niet.

## Voorgestelde versie

0.9.6

## Controleren na het bouwen

- Android: live tv, film en serie tonen de juiste kleuren, ook klein naast de lijst en met afgeronde hoeken.
- Android: opschalen aan- en uitzetten tijdens het kijken; het beeld start dan even opnieuw op dezelfde plek.
- Xsarius: zet de balk aan op een Full HD-zender. "Getoond" hoort gelijk te zijn aan de fps. Geef de hele regel uit de balk door, ook van een zender die hapert.
- Intro overslaan bij een serie werkt nog op Android.
- Windows en macOS: de balk werkt, verder is er niets anders.

## Nog niet getest door Daylit

Op een echte Android-telefoon en op de Xsarius. Wel op Linux, in dezelfde stand als op een tv-kastje.
