# Wat er nieuw is op branch `daylit`

Dit bestand hoort bij de branch `daylit` en wordt bij elke levering vernieuwd. Gebouwd op versie 0.9.6.

## Nieuw (2-1-2027)

- **Beelden in de rij:** op een tv-kastje wachten hoogstens drie beelden op hun beurt. Eerst was er plek voor één, en ging een beeld verloren als er twee vlak na elkaar kwamen. Zie `Front` in `src/vlc.rs`.
- **Scherm aanpassen aan de video (alleen tv):** in de speler ververst het scherm net zo vaak als de video beelden heeft, of een geheel aantal keer. Uit te zetten bij Instellingen. Zie `match_rate` in `src/platform.rs`.
- **Wat al geladen is:** lichtrood op de tijdbalk en in seconden in de infobalk. Het is een schatting uit de bytes die VLC telt, zie `src/loaded.rs`. VLC mag nu 32 MB vooruit lezen in plaats van 16 MB. De infobalk toont op Android ook de verversing van het scherm.
- **Spoelen met de afstandsbediening:** OK op de tijdbalk, dan links en rechts voor 5 seconden. Vasthouden gaat steeds sneller. OK is klaar, Terug gaat naar de oude plek.
- **Klein beeld:** na Terug staat de keuze op de sluitknop. Vanaf de rechterkant van een scherm gaat rechts er weer heen.
- **Toetsenbord in de app, alleen op een tv:** zie `src/keyboard.rs`. Bij Zoeken staat het naast de resultaten. Alle velden lopen via `remote::text_field`.
- **Afstandsbediening:** menu's sluiten na OK. De toetsen vooruit, terug, play, pauze, stop, volgende en zender op en neer werken. De rand om de keuze is ook op witte knoppen te zien.

## Voorgestelde versie

0.9.7

## Controleren na het bouwen

- Xsarius: 24, 25 en 50 fps in Full HD, elk een paar minuten. Gemist loopt na de start niet verder op, en beeld en geluid blijven gelijk.
- Xsarius: bij Info over de stream staat "scherm 24 Hz" of "50 Hz" als de tv dat kan.
- Xsarius: voeg met alleen de afstandsbediening een afspeellijst toe, zoek een film, spoel erin, ga terug en sluit het kleine beeld.
- Telefoon: het eigen toetsenbord verschijnt niet, en vegen en tikken werken als voorheen.

