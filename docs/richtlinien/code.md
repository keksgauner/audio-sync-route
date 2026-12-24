# Richtlinie: Code

## Sprache

- Bezeichner, Commit-Betreff und Code-Kommentare: Englisch.
- Texte der Oberfläche und Dokumentation: Deutsch.

## Rust (`src-tauri/`)

- Formatierung mit `cargo fmt`, Clippy ohne Warnungen (`-D warnings`). Beides prüft die CI.
- Kein `unwrap()` und kein `expect()` außerhalb von Tests. Fehler laufen über einen
  eigenen Fehlertyp (`thiserror`) und werden als `Result` bis zum Tauri-Command gereicht.
- Kein `unsafe` ohne Kommentar, der begründet, warum es korrekt ist.
- **Audio-Callback ist echtzeitkritisch:** dort keine Speicheranforderung, keine Locks,
  keine Datei- oder Netzwerkzugriffe, kein Logging. Daten gehen über lock-freie
  Ringpuffer oder Atomics hinein und heraus.
- Zeitangaben intern in Samples (`u64`/`i64`) rechnen, nicht in Gleitkomma-Sekunden.
  Millisekunden nur an der Grenze zur Oberfläche.
- Rechenlogik (Versatz-Erkennung, Mixer, Resampling) hängt nicht von Tauri oder von
  Audiogeräten ab, damit sie ohne Hardware testbar bleibt.
- Tauri-Commands sind dünn: Eingaben prüfen, Kern aufrufen, Ergebnis zurückgeben.

## TypeScript (`src/`)

- `strict` bleibt an, kein `any`.
- Aufrufe ins Backend (`invoke`) stehen gesammelt in einem Modul mit typisierten
  Funktionen, nicht verstreut in der Oberfläche.
- Die Oberfläche hält keinen eigenen Audio-Zustand. Maßgeblich ist das Backend;
  die Oberfläche zeigt an, was es meldet.

## Tests

- Jede Rechenlogik bekommt Unit-Tests mit erzeugten Signalen (z. B. Sinus, Rauschen
  mit bekanntem Versatz), nicht mit eingecheckten Audiodateien.
- Tests dürfen kein Audiogerät voraussetzen; die CI hat keines.
- Ein behobener Fehler bekommt einen Test, der ihn vorher gezeigt hätte.

## Abhängigkeiten

- Neue Abhängigkeit nur, wenn sie Windows und Linux unterstützt.
- `Cargo.lock` und `pnpm-lock.yaml` werden eingecheckt.

## Git

- `main` ist immer baubar. Größere Änderungen laufen über einen Branch und Pull Request.
- Commit-Betreff im Imperativ, höchstens etwa 70 Zeichen; das Warum steht im Text darunter.
- Ein Commit enthält eine zusammenhängende Änderung.
- Release: Version in `package.json`, `src-tauri/Cargo.toml` und
  `src-tauri/tauri.conf.json` anheben, dann Tag `vX.Y.Z` pushen.
