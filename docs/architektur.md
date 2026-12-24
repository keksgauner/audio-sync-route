# Architektur

## Aufgabe

Zwei Tonspuren laufen gleichzeitig, jede auf einem eigenen Ausgabegerät des Rechners.
Typisch: ein Film mit zwei Sprachen, eine über die Lautsprecher, eine über Kopfhörer.

## Bausteine

```
Oberfläche (src/, TypeScript)          gleiche Oberfläche im Browser
        │ Tauri-Commands                        │ REST (http.rs)
        └───────────────┬───────────────────────┘
                     player.rs
              ┌──────────┴──────────┐
        mpv (Ausgabe A)        mpv (Ausgabe B)
        Bild + Tonspur         nur Tonspur
        → Gerät 1              → Gerät 2
```

- **mpv spielt ab.** Ein mpv kann nur ein Ausgabegerät bedienen, deshalb läuft je
  Ausgabe ein eigener mpv-Prozess. Die App steuert beide über mpvs JSON-Schnittstelle
  (Unix-Socket unter Linux, Named Pipe unter Windows). mpv bringt ffmpeg mit und liest
  damit alle gängigen Film- und Tonformate samt AC3 und DTS.
- **Ausgabe A gibt den Takt vor.** Sie zeigt das Bild in einem eigenen Fenster. Wer dort
  pausiert oder springt, wird von Ausgabe B mitgenommen.
- **Ausgabe B folgt.** Alle 100 ms vergleicht `player.rs` die Tonuhren (`audio-pts`)
  beider Prozesse. `sync.rs` entscheidet: kleine Abweichungen gleicht eine minimal
  geänderte Abspielgeschwindigkeit aus (höchstens 5 %, mit Tonhöhenkorrektur), große
  ein Sprung. Der Versatz verschiebt nur das Soll von Ausgabe B.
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
| `player.rs` | Die zwei Ausgaben, Laden, Wiedergabe, Versatz, Gerätetest. |
| `commands.rs` | Tauri-Commands, dünne Schicht. |
| `http.rs` | REST-Schnittstelle und Auslieferung der Oberfläche ins Netzwerk. |
| `files.rs` | Ordnerlisten für die Fernbedienung. |
| `settings.rs` | Dauerhafte Einstellungen. |
| `error.rs` | Fehlertyp mit den Meldungen für den Anwender. |

## Tests

- Unit-Tests liegen in den Modulen und brauchen weder mpv noch ein Audiogerät.
- `src-tauri/tests/playback.rs` steuert einen echten mpv ohne Bild und Ton
  (`--vo=null --ao=null`) mit einem per ffmpeg erzeugten Testfilm. Diese Tests sind
  als `ignored` markiert, weil sie mpv und ffmpeg brauchen:
  `cargo test -- --include-ignored`. Die CI führt sie aus.
- `tests/*.test.mjs` prüft die Hilfsfunktionen der Oberfläche: `pnpm test`.

## Bekannte Grenzen

- Das Bild erscheint in einem eigenen mpv-Fenster, nicht eingebettet im App-Fenster.
- mpv muss vorhanden sein. Die Linux-Pakete (`.deb`, `.rpm`) verlangen es als
  Abhängigkeit; beim AppImage und unter Windows muss es selbst installiert werden
  (Windows: `mpv.exe` neben die Anwendung legen oder in den PATH aufnehmen).
- Unter Windows ist die Steuerung von mpv bisher nur kompiliert, nicht ausprobiert.
- Zwei Geräte haben eigene Taktgeber und melden ihre Verzögerung unterschiedlich genau
  (Bluetooth besonders ungenau). Der Versatz im Expertenmodus gleicht das aus.
