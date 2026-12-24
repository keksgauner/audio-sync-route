# Audio Syncer

Desktop-Anwendung (Tauri + Rust) für Linux und Windows, die zwei Audiosignale
zeitlich synchron wiedergibt.

Stand: Grundgerüst. Die Audio-Funktionen sind noch nicht umgesetzt.

## Entwickeln

Voraussetzungen: Node.js, pnpm, Rust und die
[Tauri-Systempakete](https://tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
```

## Fertige Installer

Die Installer baut GitHub Actions (`.github/workflows/build.yml`):

- **Release:** Version in `package.json`, `src-tauri/Cargo.toml` und
  `src-tauri/tauri.conf.json` anheben, dann `git tag v0.1.0 && git push --tags`.
  Die Installer hängen danach an einem Release-Entwurf.
- **Testbuild:** Workflow „Build“ manuell starten; die Installer liegen als
  Artefakte am Workflow-Lauf.

Linux: `.deb`, `.rpm`, `.AppImage`. Windows: `.msi` und Setup-`.exe`.
