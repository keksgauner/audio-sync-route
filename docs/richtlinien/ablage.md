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

Die Gliederung des Backends beschreibt `docs/architecture.md`.

## Was nicht ins Repository gehört

- Build-Ergebnisse (`dist/`, `src-tauri/target/`) und `node_modules/`.
- mpv für Windows (`src-tauri/mpv/`). Der Build lädt es für die Installer herunter.
- Audio- und Filmdateien. Tests erzeugen ihre Testdateien selbst (per ffmpeg).
- Zugangsdaten, Schlüssel, Signier-Zertifikate. Die liegen als GitHub-Secrets vor. Der
  private Schlüssel für Updates (`TAURI_SIGNING_PRIVATE_KEY`) gehört zusätzlich in eine
  Sicherung außerhalb von GitHub: Geht er verloren, nimmt keine installierte App mehr
  Updates an. Nur der öffentliche steht in `tauri.conf.json`.
- Persönliche Editor-Einstellungen.

## Daten der App auf dem Rechner des Anwenders

Pfade werden nie fest eingetragen, sondern über die Pfad-Schnittstelle von Tauri ermittelt.

| Daten | Linux | Windows |
| --- | --- | --- |
| Einstellungen (`settings.json`) | `~/.config/de.keksgauner.syncroute/` | `%APPDATA%\de.keksgauner.syncroute\` |
| Zertifikat der Fernbedienung samt Schlüssel (`remote-certificate.json`) | wie Einstellungen | wie Einstellungen |
| Von der App geladene Programme (`tools/`: yt-dlp, unter Windows mpv) | `~/.local/share/de.keksgauner.syncroute/` | `%APPDATA%\de.keksgauner.syncroute\` |
| Cache (z. B. berechnete Wellenformen) | `~/.cache/de.keksgauner.syncroute/` | `%LOCALAPPDATA%\de.keksgauner.syncroute\` |
| Daten der Web-Ansicht (z. B. gemerkte Zoomstufe, Darstellung) | `~/.local/share/de.keksgauner.syncroute/` | `%LOCALAPPDATA%\de.keksgauner.syncroute\` |
| Zuletzt eingestellter Zustand (`last.srproj`) | `~/.local/share/de.keksgauner.syncroute/` | `%APPDATA%\de.keksgauner.syncroute\` |
| Über den Browser hochgeladene Dateien (`uploads/`) | `~/.local/share/de.keksgauner.syncroute/` | `%APPDATA%\de.keksgauner.syncroute\` |
| Protokolle | im Datenverzeichnis unter `logs/` | im Datenverzeichnis unter `logs\` |

- Der Cache darf jederzeit gelöscht werden; die App baut ihn neu auf. Wellenformen
  liegen dort unter `waveforms/`, eine Datei je Quelle und Tonspur.
- Unter `listen/` liegt der Ton für Browser, die mithören: je Quelle und Tonspur eine
  WAV-Datei, etwa 700 MB je Stunde. Diese Dateien gehören zur Sitzung: Beim Start der
  App wird der Ordner geleert, und es bleiben höchstens acht Dateien liegen, eine je Ausgabe.
- Unter `pictures/` liegt das Bild von Streams für Browser. Es gilt dasselbe: beim Start
  geleert, höchstens acht Dateien.
- Unter `downloads/` liegen Videos von Videoportalen: je Video ein Ordner mit Bild, Ton je
  Sprache und `video.json`. Sie bleiben über die Sitzung hinaus: was im Pool ist immer, sonst die
  zuletzt benutzten (einstellbar, von Haus aus zehn), höchstens sieben Tage nach der letzten Nutzung; was unfertig ist, entfernt die App beim Start.
- Hochgeladene Dateien bleiben, bis der Anwender sie aus dem Pool nimmt; die App löscht
  sie nicht von selbst. Unfertige (`.part`) entfernt sie beim Start.
- Das Protokoll `app.log` wird ab 2 MB zu `app.old.log`. Zugangsdaten und Abfragen in
  Adressen stehen nicht darin.
- Die App schreibt nichts in ihr Installationsverzeichnis.

## Projektdateien

- Der Anwender bestimmt den Speicherort. Endung: `.srproj`, Inhalt: JSON.
- Die Datei hält den Aufbau der Ausgaben: je Ausgabe Name, Gerät, Lautstärke, Stumm, nur für Remote,
  Versatz, Quelle und Tonspur, dazu welche die Haupttonspur ist, und die Quellen im Pool.
- Die Datei enthält ein Feld `version` für das Format. Ältere Versionen werden beim
  Öffnen umgewandelt, unbekannte neuere mit einer klaren Meldung abgelehnt.
- Audiodateien werden nicht kopiert, sondern verwiesen: als Pfad relativ zur
  Projektdatei, wenn sie im selben Ordnerbaum liegen, sonst absolut.
- Die Original-Audiodateien werden nie verändert. Exporte entstehen als neue Datei.
- Geschrieben wird erst in eine temporäre Datei und dann umbenannt, damit ein
  Absturz keine halbe Projektdatei hinterlässt.
