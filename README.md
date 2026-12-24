<img src="docs/logo.svg" alt="" width="96" align="right">

# AudioRoute

Spielt mehrere Tonspuren gleichzeitig ab, jede auf einem anderen Lautsprecher oder
Kopfhörer. So läuft zum Beispiel ein Film auf Deutsch über die Lautsprecher und
gleichzeitig auf Englisch über Kopfhörer.

Für Linux und Windows.

## So geht's

1. Film oder Audiodatei öffnen.
2. Für jede Ausgabe die Tonspur (Sprache) und das Gerät wählen.
3. Mit „Testton“ prüfen, ob auf dem Gerät etwas ankommt.
4. Wiedergabe starten. Alle Ausgaben laufen gemeinsam, das Filmbild erscheint in
   einem eigenen Fenster.

## Was noch geht

- Bis zu acht Ausgaben gleichzeitig.
- Versatz je Ausgabe, falls ein Gerät etwas früher oder später klingt, etwa bei
  Bluetooth-Kopfhörern.
- Lautstärke und Stumm je Ausgabe.
- Eine eigene Datei je Ausgabe, wenn die Sprachen in getrennten Dateien liegen.
- Fernbedienung: Auf Wunsch lässt sich die App vom Handy oder einem anderen Rechner im
  selben Netzwerk im Browser bedienen.

## Installieren

Es gibt noch kein Release. Sobald das erste erscheint, liegen die Installer unter
[Releases](../../releases): `.deb`, `.rpm` und `.AppImage` für Linux, `.msi` und
Setup-`.exe` für Windows.

AudioRoute braucht den Player [mpv](https://mpv.io):

- Linux: Paket `mpv`. Die `.deb`- und `.rpm`-Pakete bringen es als Abhängigkeit mit.
- Windows: `mpv.exe` in den Ordner der Anwendung legen.

## Für Entwickler

```sh
pnpm install
pnpm tauri dev
```

- [Aufbau und Tests](docs/architektur.md)
- [REST-Schnittstelle](docs/rest-api.md)
- Richtlinien: [Code](docs/richtlinien/code.md),
  [Dokumentation](docs/richtlinien/dokumentation.md),
  [Ablage](docs/richtlinien/ablage.md)
