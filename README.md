# Audio Syncer

Desktop-Anwendung (Tauri + Rust) für Linux und Windows, die zwei Audiosignale
zeitlich synchron wiedergibt.

## Stand

Umgesetzt:

- Zwei Audiodateien laden (Auswahl oder Ziehen auf die Spur) und synchron abspielen.
- Versatz automatisch erkennen (GCC-PHAT, `src/sync.ts`) und manuell nachstellen.
- Zwei Ansichten: **Einfach** (laden, synchronisieren, abspielen) und **Experte**
  (zusätzlich Versatz in Millisekunden, Suchbereich, Lautstärke, Stumm und Solo je Spur).

Die Wiedergabe läuft vorläufig über die Web Audio API der Oberfläche (`src/engine.ts`).
Geplant ist ein Audio-Kern in Rust, der sie ersetzt und den Live-Modus mit zwei
Mikrofonen ermöglicht.

Noch nicht umgesetzt: Projekt speichern, Export, Live-Modus.

## Entwickeln

Voraussetzungen: Node.js, pnpm, Rust und die
[Tauri-Systempakete](https://tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
pnpm test        # Tests der Versatz-Erkennung
```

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
