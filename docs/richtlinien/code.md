# Richtlinie: Code

## Sprache

- Bezeichner, Commit-Betreff und Code-Kommentare: Englisch.
- Dokumentation: Englisch, nur diese Richtlinien sind deutsch (siehe `dokumentation.md`).
- Texte der Oberfläche: Deutsch und Englisch. Jeder neue Text bekommt beide Fassungen,
  in der Oberfläche in `src/i18n.ts`, bei Fehlern in `src-tauri/src/error.rs`. Im HTML
  steht die deutsche Fassung und der Schlüssel des Textes (`data-i18n…`).

## Rust (`src-tauri/`)

- Formatierung mit `cargo fmt`, Clippy ohne Warnungen (`-D warnings`). Beides prüft die CI.
- Kein `unwrap()` und kein `expect()` außerhalb von Tests. Fehler laufen über einen
  eigenen Fehlertyp (`thiserror`) und werden als `Result` bis zum Tauri-Command gereicht.
- Kein `unsafe` ohne Kommentar, der begründet, warum es korrekt ist.
- Zeiten intern in Sekunden als `f64`, so wie mpv sie liefert. Millisekunden nur beim
  Versatz und an der Grenze zur Oberfläche.
- Rechenlogik (Regelung, Nachrichtenformat) hängt nicht von Tauri, mpv oder
  Audiogeräten ab, damit sie ohne Hardware testbar bleibt.
- Tauri-Commands und REST-Routen sind dünn: Eingaben prüfen, `Player` aufrufen,
  Ergebnis zurückgeben. Jede Funktion gibt es auf beiden Wegen.

## TypeScript (`src/`)

- `strict` bleibt an, kein `any`.
- Aufrufe ins Backend (`invoke`) stehen gesammelt in einem Modul mit typisierten
  Funktionen, nicht verstreut in der Oberfläche.
- Die Oberfläche hält keinen eigenen Audio-Zustand. Maßgeblich ist das Backend;
  die Oberfläche zeigt an, was es meldet.

## Tests

- Jede Rechenlogik bekommt Unit-Tests.
- Tests dürfen kein Audiogerät und kein Bild voraussetzen; die CI hat keines. Tests mit
  echtem mpv laufen mit `--vo=null --ao=null` und sind als `ignored` markiert.
- Ein behobener Fehler bekommt einen Test, der ihn vorher gezeigt hätte.

## Abhängigkeiten

- Neue Abhängigkeit nur, wenn sie Windows und Linux unterstützt.
- `Cargo.lock` und `pnpm-lock.yaml` werden eingecheckt.

## Git

- `main` ist immer baubar. Größere Änderungen laufen über einen Branch und Pull Request.
- Commit-Betreff im Imperativ, höchstens etwa 70 Zeichen; das Warum steht im Text darunter.
- Ein Commit enthält eine zusammenhängende Änderung.
- Release: Version in `package.json`, `src-tauri/Cargo.toml` und
  `src-tauri/tauri.conf.json` anheben, den Abschnitt der Version in `CHANGELOG.md`
  schreiben und auf `main` pushen. Besteht die CI, baut GitHub die Version, setzt das Tag
  `vX.Y.Z` und veröffentlicht sie ohne weitere Freigabe; ab dann bieten installierte Apps
  das Update an. Eine Version auf `main` anzuheben heißt also, sie zu veröffentlichen.
- Vorabversion: genauso, mit einem Zusatz an der Version, etwa `1.5.0-SNAPSHOT` oder
  `1.5.0-beta.1` (`SNAPSHOT`, `alpha`, `beta` oder `rc`, bei Bedarf mit `.2`, `.3` …, denn
  jede Version wird nur einmal veröffentlicht). Ohne Zusatz ist es eine Vollversion.
  Nur Apps mit eingeschalteten Vorabversionen bieten sie an.
