# Audio Syncer

Desktop-Anwendung (Tauri + Rust) für Linux und Windows, die zwei Tonspuren gleichzeitig
auf zwei verschiedenen Ausgabegeräten wiedergibt. Gedacht für Filme mit mehreren
Sprachen: zum Beispiel Deutsch über die Lautsprecher und Englisch über Kopfhörer.

## Was sie kann

- Film- oder Audiodatei öffnen; die Tonspuren der Datei stehen zur Auswahl.
- Für Ausgabe A und Ausgabe B je eine Tonspur und ein Ausgabegerät des Systems wählen.
- Testton je Gerät, um zu prüfen, ob dort etwas ankommt.
- Beide Ausgaben starten gemeinsam und werden laufend beieinander gehalten.
- Das Bild eines Films erscheint in einem eigenen Fenster.
- **Expertenmodus:** Versatz zwischen den Ausgaben in Millisekunden, eigene Datei je
  Ausgabe, Lautstärke und Stumm je Ausgabe, Anzeige der gemessenen Abweichung.
- **Fernbedienung:** Auf Wunsch ist die App im lokalen Netzwerk im Browser bedienbar und
  per REST-Schnittstelle steuerbar, siehe [docs/rest-api.md](docs/rest-api.md).

## Voraussetzung

Die Wiedergabe übernimmt der Player [mpv](https://mpv.io), er muss installiert sein.

- Linux: Paket `mpv`. Die `.deb`- und `.rpm`-Pakete der App verlangen es automatisch.
- Windows: `mpv.exe` neben die Anwendung legen oder in den PATH aufnehmen.

## Entwickeln

Voraussetzungen: Node.js, pnpm, Rust, mpv, ffmpeg (nur für Tests) und die
[Tauri-Systempakete](https://tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev

pnpm test                                        # Hilfsfunktionen der Oberfläche
cd src-tauri && cargo test                       # Unit-Tests
cd src-tauri && cargo test -- --include-ignored  # zusätzlich Tests mit echtem mpv
```

Aufbau und Grenzen beschreibt [docs/architektur.md](docs/architektur.md).

## Fertige Installer

Die Installer baut GitHub Actions (`.github/workflows/build.yml`):

- **Release:** Version in `package.json`, `src-tauri/Cargo.toml` und
  `src-tauri/tauri.conf.json` anheben, dann `git tag v0.1.0 && git push --tags`.
  Die Installer hängen danach an einem Release-Entwurf.
- **Testbuild:** Workflow „Build“ manuell starten; die Installer liegen als
  Artefakte am Workflow-Lauf.

Linux: `.deb`, `.rpm`, `.AppImage`. Windows: `.msi` und Setup-`.exe`.

## Richtlinien

- [Code](docs/richtlinien/code.md)
- [Dokumentation](docs/richtlinien/dokumentation.md)
- [Ablage](docs/richtlinien/ablage.md)
