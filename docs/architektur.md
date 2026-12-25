# Architektur

## Aufgabe

Mehrere Tonspuren laufen gleichzeitig, jede auf einem eigenen Ausgabegerät des Rechners.
Typisch: ein Film mit zwei Sprachen, eine über die Lautsprecher, eine über Kopfhörer.
Zwei Ausgaben sind immer da, bis zu acht sind möglich.

## Bausteine

```
Oberfläche (src/, TypeScript)          gleiche Oberfläche im Browser
        │ Tauri-Commands                        │ REST (http.rs)
        └───────────────┬───────────────────────┘
                     player.rs
        ┌───────────────┼────────────────┐
  mpv (Ausgabe 1)   mpv (Ausgabe 2)   mpv (Ausgabe 3 …)
  Bild + Tonspur    nur Tonspur       nur Tonspur
  → Gerät 1         → Gerät 2         → Gerät 3
```

- **mpv spielt ab.** Ein mpv kann nur ein Ausgabegerät bedienen, deshalb läuft je
  Ausgabe ein eigener mpv-Prozess. Die App steuert beide über mpvs JSON-Schnittstelle
  (Unix-Socket unter Linux, Named Pipe unter Windows). mpv bringt ffmpeg mit und liest
  damit alle gängigen Film- und Tonformate samt AC3 und DTS.
- **Die Haupttonspur gibt den Takt vor.** Sie zeigt auch das Bild. Pause und Sprünge an
  ihr nehmen alle anderen Ausgaben mit. Am Anfang ist das Ausgabe 1; der Haken in der
  Leiste links macht eine andere dazu. Dabei wird der Versatz aller Ausgaben auf die neue
  Haupttonspur umgerechnet, und die alte und die neue starten ihren mpv neu, weil nur
  die Haupttonspur ein Bild hat.
- **Alle weiteren Ausgaben folgen.** Alle 100 ms vergleicht `player.rs` die Tonuhr
  (`audio-pts`) jeder Ausgabe mit der der Haupttonspur. `sync.rs` entscheidet: Abweichungen bis zu einer
  Viertelsekunde gleicht eine geänderte Abspielgeschwindigkeit aus, größere ein Sprung.
  Das Tempo weicht umso stärker ab, je größer der Fehler ist: unter 25 ms weniger als
  5 % und damit unhörbar, ab einer Zehntelsekunde bis zu 20 %, damit Ausgaben nicht
  lange auseinander zu hören sind. Die Tonhöhe bleibt dabei gleich. Der Versatz einer Ausgabe verschiebt nur ihr Soll.
- **Die Oberfläche hält keinen Zustand.** Sie fragt ihn viermal pro Sekunde ab und
  schickt Befehle. Im App-Fenster geht das über Tauri-Commands (`commands.rs`), im
  Browser über die REST-Schnittstelle (`http.rs`, siehe `rest-api.md`). Beide Wege
  rufen dieselben Funktionen von `Player` auf.

## Module im Backend (`src-tauri/src/`)

| Datei | Inhalt |
| --- | --- |
| `mpv/protocol.rs` | Nachrichtenformat von mpv, Tonspuren und Geräte auslesen. Reine Funktionen. |
| `mpv/process.rs` | Einen mpv-Prozess starten, verbinden, Befehle schicken. |
| `sync.rs` | Regelung: wann Geschwindigkeit, wann Sprung. Reine Funktionen. |
| `player.rs` | Die Ausgaben, Laden, Wiedergabe, Versatz, Gerätetest. |
| `source.rs` | Was eine Ausgabe spielt: Datei oder Stream. Prüft die Adresse. |
| `picture.rs` | Das Bildfenster im App-Fenster, in das mpv zeichnet. |
| `commands.rs` | Tauri-Commands, dünne Schicht. |
| `http.rs` | REST-Schnittstelle und Auslieferung der Oberfläche ins Netzwerk. |
| `login.rs` | Die freiwillige Anmeldung der Fernbedienung. |
| `tls.rs` | HTTPS für die Fernbedienung: Zertifikat und Verschlüsselung. |
| `files.rs` | Ordnerlisten für die Fernbedienung. |
| `settings.rs` | Dauerhafte Einstellungen. |
| `waveform.rs` | Wellenformen für die Clips: berechnen, im Speicher halten, im Cache ablegen. |
| `setup.rs` | Projektdatei: der Aufbau der Ausgaben, gespeichert in eine Datei und daraus geladen (die zwei Knöpfe neben „Öffnen“). |
| `error.rs` | Fehlertyp mit den Meldungen für den Anwender, deutsch und englisch. |
| `lang.rs` | Die Sprache der Oberfläche: `de` oder `en`. |
| `links.rs` | Welche Browser gerade an welche Ausgabe gekoppelt sind. |
| `listen.rs` | Ton für Browser, die mithören: die Tonspur als WAV-Datei schreiben und bereithalten. |

## Sprache

Die Oberfläche gibt es auf Deutsch und Englisch; umgestellt wird in den Einstellungen
der App (`language` in `settings.json`, am Anfang `de`). Die App hat eine Sprache für alle: Das
Fenster und jeder Browser an der Fernbedienung zeigen dieselbe. Sie steht im Zustand
unter `language`, und die Oberfläche folgt ihr.

- Alle Texte der Oberfläche stehen in `src/i18n.ts`, je Text beide Fassungen
  nebeneinander. Feste Texte im HTML nennen ihren Schlüssel in `data-i18n` (Inhalt),
  `data-i18n-title` (Tooltip) und `data-i18n-label` (`aria-label`); beim Umstellen
  werden sie neu gesetzt. Texte, die vom Zustand abhängen, holt sich `main.ts` mit `t()`.
- Meldungen des Backends (Fehler, Hinweise) gibt es in `error.rs` und `player.rs` in
  beiden Sprachen. Die REST-Schnittstelle antwortet in der Sprache der App. Ein
  Tauri-Command, der scheitert, liefert beide Fassungen (`{"de": …, "en": …}`), und
  das Fenster zeigt die seiner Sprache.
- Die Namen der Tonspur-Sprachen ("Deutsch", "German") und das Dezimalzeichen
  richten sich ebenfalls nach der Sprache.

## Koppeln: Mithören im Browser

Ein Handy oder Laptop, der die Fernbedienung offen hat, kann den Ton einer Ausgabe
selbst abspielen, etwa über Kopfhörer. Das ist am Anfang aus und wird am Rechner in den
Einstellungen erlaubt (`allow_listening` in `settings.json`); die Fernbedienung kann es
sich nicht selbst erlauben.

- `listen.rs` lässt mpv die Tonspur einmal in eine WAV-Datei schreiben (Stereo, 48 kHz),
  im Hintergrund wie bei der Wellenform. `http.rs` liefert sie in Teilen aus (`Range`),
  jede Antwort in einem eigenen Thread, damit ein langsamer Abruf die Fernbedienung
  nicht aufhält.
- Der Browser spielt die Datei mit einem `audio`-Element und hält sich selbst im Takt:
  Er fragt zweimal je Sekunde `/api/clock`, schätzt daraus die Uhr der App (die
  schnellsten Antworten zählen) und vergleicht sie mit seiner eigenen Stelle. Kleine
  Abweichungen gleicht er über die Abspielgeschwindigkeit aus (höchstens 3 %), große
  durch einen Sprung. Das ist dieselbe Idee wie bei den Ausgaben am Rechner
  (`sync.rs`), nur im Browser (`src/listen.ts`, `src/listening.ts`).
- Wie spät der Ton am Gerät wirklich ankommt, kann der Browser nicht messen. Dafür
  gibt es je Gerät eine einstellbare Verzögerung, die der Browser sich merkt.
- Damit der Ton nicht zugleich am Rechner läuft, gibt es dort das Gerät „Kein Ton am
  Rechner“ (`none`). mpv spielt dann mit seinem Null-Treiber: Die Tonuhr läuft weiter, und
  die Ausgabe bleibt im Takt. Neue Ausgaben beginnen so, nur Ausgabe 1 beginnt mit dem
  Systemstandard, damit ein geöffneter Film zu hören ist.
- Das Gerät ist an die Ausgabe gekoppelt: Stumm, Lautstärke, Versatz und Tonspur der
  Ausgabe gelten auch dort. Die eigene Lautstärke des Geräts kommt noch dazu.
- „Nur für Remote“ unter „Mehr“ schaltet den Ton einer Ausgabe am Rechner ab und behält ihr
  Gerät für später (`remote_only`). Der Schalter ist da, solange die Fernbedienung an ist.
- Ein gekoppelter Browser nennt bei jeder Frage nach der Uhr seine Ausgabe. `links.rs`
  zählt daraus, wie viele gekoppelt sind; wer vier Sekunden nicht fragt, zählt nicht mehr.
- Eigene Lautstärke, Verzögerung und Ausgang gelten nur für das Gerät, das mithört; der Browser
  merkt sie sich. Den Ausgang lassen Browser nur auf sicheren Seiten wählen (`https` oder
  `localhost`), über die Netzwerkadresse der Fernbedienung also nur mit HTTPS. Sonst wird er
  am Gerät selbst umgestellt.
- Grenzen: nur Dateien, keine Streams. Manche Handys halten den Ton an, wenn der
  Bildschirm gesperrt ist.

## HTTPS und Anmeldung der Fernbedienung

Beides ist am Anfang aus und wird nur im Fenster der App eingestellt.

- **HTTPS:** `tls.rs` nimmt die verschlüsselten Verbindungen an und reicht sie an den
  HTTP-Server (`tiny_http`) weiter, der dann nur auf `127.0.0.1` hört. Den eigenen Weg von
  `tiny_http` zu HTTPS nutzt die App nicht, weil er an einer veralteten Version von `rustls` hängt.
- Das Zertifikat stellt sich die App selbst aus und behält es, damit Browser nicht jedes
  Mal neu warnen. Ein neues gibt es, bevor es abläuft (nach gut zwei Jahren) oder wenn der
  Rechner eine Adresse bekommt, die nicht darin steht.
- **Anmeldung:** HTTP Basic mit einem Namen und einem Passwort. Gespeichert wird nur ein
  Hash (Argon2). Weil der Hash absichtlich teuer ist, merkt sich `login.rs` die zuletzt
  angenommene Anmeldung im Speicher.

## Wellenform in den Clips

Ist die Wellenform in den Einstellungen eingeschaltet (`show_waveform` in
`settings.json`, am Anfang aus), zeigt jeder Clip die Wellenform seiner Datei und Tonspur.
`waveform.rs` lässt dafür ein eigenes mpv die Tonspur so schnell wie möglich in eine
kleine Rohdatei schreiben (`--ao=pcm`, mono, 8 kHz, 8 Bit) und merkt sich je 25 ms den
lautesten Wert. Ein Film von anderthalb Stunden braucht etwa zwanzig Sekunden; deshalb
läuft das im Hintergrund, eine Datei nach der anderen, und das Ergebnis liegt danach im
Cache-Ordner der App. Die Oberfläche fragt, bis die Wellenform da ist, und zeichnet nur
den sichtbaren Teil des Clips. Streams haben keine Wellenform.

## Bild im Fenster

mpv kann in ein fremdes Fenster zeichnen (`--wid`). `picture.rs` legt dafür im
App-Fenster ein eigenes kleines Fenster an und gibt dessen Nummer an die Haupttonspur.
Das Bild ist damit kein Teil der Webseite, sondern liegt über ihr:

- Über den Ausgaben steht die Vorschau: oben der Name dessen, was die Haupttonspur
  spielt, darunter das Feld für das Bild (`#picture`), auch bevor etwas geladen ist. Hat die Quelle ein Bild, meldet sie die Lage des Feldes bei jeder
  Änderung (`set_picture_rect`), und `picture.rs` schiebt das Bildfenster genau darüber.
  Ohne Bild bleibt das Fenster weg und das Feld zeigt einen Hinweis.
- Was aus dem Fenster gescrollt ist oder unter der Wiedergabeleiste läge, wird
  abgeschnitten, nicht verkleinert.
- Das Bildfenster verdeckt alles darunter. Solange das Öffnen-Menü oder ein Dialog
  offen ist und in den Einstellungen meldet die Oberfläche deshalb „kein Platz“, und
  das Bild verschwindet so lange.
- Das Mausrad über dem Bild käme sonst nicht bei der Seite an. Das Bildfenster nimmt
  es deshalb selbst entgegen und lässt die Seite um denselben Weg scrollen; mpv
  bekommt keine Mauseingaben (`--input-cursor=no`).
- In der Fernbedienung im Browser gibt es kein Bild.
- In den Einstellungen lässt sich das Bild abschalten (`show_video` in `settings.json`).
  mpv spielt dann ohne Bildspur, das Feld verschwindet.

Das geht unter Linux nur mit X11. Auf einem Wayland-Desktop läuft die App deshalb über
XWayland (`GDK_BACKEND=x11`, gesetzt beim Start, wenn ein X-Server da ist), und mpv für
Ausgabe 1 ebenfalls. Gibt es kein X11, öffnet mpv wie zuvor ein eigenes Fenster. Die
dafür nötigen Crates `gtk` und `gdkx11` gibt es nur für Linux; Tauri bringt sie dort
ohnehin mit.

## Streams

Eine Quelle ist ein Pfad oder eine Stream-Adresse. `source.rs` lässt nur
Netzwerkprotokolle zu; mpv-eigene Quellen wie `av://` oder `edl://` bleiben gesperrt,
weil die Adresse über die Fernbedienung von einem anderen Rechner kommen kann.

Jede Ausgabe öffnet den Stream selbst, mit eigener Verbindung. Damit die Ausgaben
trotzdem dieselbe Zeit meinen, lässt mpv bei Streams die Zeitstempel des Streams
unverändert (`--rebase-start-time=no`). Jede Ausgabe merkt sich, bei welcher Zeit ihr
Stück des Streams beginnt (`start`) und wo der Nullpunkt ihrer Zeitachse liegt (`base`).
Spielen Ausgaben denselben Stream wie die Haupttonspur, teilen sie deren Nullpunkt. Das ist
bei Live-Streams nötig: Wer später einsteigt, beginnt an einer späteren Stelle.

Ein Stream gilt als live, sobald seine Länge nach dem Laden weiter wächst. Die
Wiedergabe beginnt dann an der Stelle, ab der alle Ausgaben Ton haben.

## Tests

- Unit-Tests liegen in den Modulen und brauchen weder mpv noch ein Audiogerät.
- `src-tauri/tests/playback.rs` steuert einen echten mpv ohne Bild und Ton
  (`--vo=null --ao=null`) mit einem per ffmpeg erzeugten Testfilm. Diese Tests sind
  als `ignored` markiert, weil sie mpv und ffmpeg brauchen:
  `cargo test -- --include-ignored`. Die CI führt sie aus.
- `tests/*.test.mjs` prüft die Hilfsfunktionen der Oberfläche: `pnpm test`.

## Bauen und veröffentlichen

Voraussetzungen zum Entwickeln: Node.js, pnpm, Rust, mpv, ffmpeg (nur für Tests) und
die [Tauri-Systempakete](https://tauri.app/start/prerequisites/).

Die Installer baut GitHub Actions (`.github/workflows/build.yml`):

- **Release:** Version in `package.json`, `src-tauri/Cargo.toml` und
  `src-tauri/tauri.conf.json` anheben, dann `git tag v0.1.0 && git push --tags`.
  Die Installer hängen danach an einem Release-Entwurf.
- **Testbuild:** Workflow „Build“ manuell starten; die Installer liegen als Artefakte
  am Workflow-Lauf.

## Bekannte Grenzen

- Unter Windows und auf Wayland ohne XWayland erscheint das Bild in einem eigenen
  mpv-Fenster statt im App-Fenster.
- Das Bild im App-Fenster hat keinen Vollbildmodus.
- Bei Streams trifft ein Sprung die Stelle weniger genau als bei Dateien, mit älterem
  mpv (0.34) um bis zu eine Viertelsekunde. Die Ausgabe gleicht das über das
  Tempo aus; das dauert dann ein bis zwei Sekunden.
- mpv muss vorhanden sein. Die Linux-Pakete (`.deb`, `.rpm`) verlangen es als
  Abhängigkeit; beim AppImage und unter Windows muss es selbst installiert werden
  (Windows: `mpv.exe` neben die Anwendung legen oder in den PATH aufnehmen).
- Unter Windows ist die Steuerung von mpv bisher nur kompiliert, nicht ausprobiert.
- Zwei Geräte haben eigene Taktgeber und melden ihre Verzögerung unterschiedlich genau
  (Bluetooth besonders ungenau). Der Versatz je Ausgabe gleicht das aus.
