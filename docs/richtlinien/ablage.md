# Richtlinie: Ablage

## Im Repository

```
.github/workflows/   CI und Installer-Builds
docs/                Dokumentation (siehe dokumentation.md)
src/                 Oberfläche (TypeScript)
src-tauri/           Rust-Backend
  src/               Quellcode
  icons/             App-Symbole
  capabilities/      Tauri-Berechtigungen
```

Geplante Gliederung des Backends, sobald die Module entstehen:

```
src-tauri/src/
  commands.rs   Tauri-Commands (dünne Schicht)
  audio/        Dekodieren, Geräte, Mixer, Resampling
  sync/         Versatz-Erkennung
  project/      Projektdatei lesen und schreiben
  error.rs      Fehlertyp
```

## Was nicht ins Repository gehört

- Build-Ergebnisse (`dist/`, `src-tauri/target/`) und `node_modules/`.
- Audiodateien. Tests erzeugen ihre Signale selbst. Wird doch einmal eine echte
  Aufnahme gebraucht, dann nur wenige Sekunden lang und unter
  `src-tauri/tests/fixtures/`.
- Zugangsdaten, Schlüssel, Signier-Zertifikate. Die liegen als GitHub-Secrets vor.
- Persönliche Editor-Einstellungen.

## Daten der App auf dem Rechner des Anwenders

Pfade werden nie fest eingetragen, sondern über die Pfad-Schnittstelle von Tauri ermittelt.

| Daten | Linux | Windows |
| --- | --- | --- |
| Einstellungen | `~/.config/com.keksgauner.audiosyncer/` | `%APPDATA%\com.keksgauner.audiosyncer\` |
| Cache (z. B. berechnete Wellenformen) | `~/.cache/com.keksgauner.audiosyncer/` | `%LOCALAPPDATA%\com.keksgauner.audiosyncer\` |
| Protokolle | im Datenverzeichnis unter `logs/` | im Datenverzeichnis unter `logs\` |

- Der Cache darf jederzeit gelöscht werden; die App baut ihn neu auf.
- Die App schreibt nichts in ihr Installationsverzeichnis.

## Projektdateien

- Der Anwender bestimmt den Speicherort. Endung: `.asproj`, Inhalt: JSON.
- Die Datei enthält ein Feld `version` für das Format. Ältere Versionen werden beim
  Öffnen umgewandelt, unbekannte neuere mit einer klaren Meldung abgelehnt.
- Audiodateien werden nicht kopiert, sondern verwiesen: als Pfad relativ zur
  Projektdatei, wenn sie im selben Ordnerbaum liegen, sonst absolut.
- Die Original-Audiodateien werden nie verändert. Exporte entstehen als neue Datei.
- Geschrieben wird erst in eine temporäre Datei und dann umbenannt, damit ein
  Absturz keine halbe Projektdatei hinterlässt.
