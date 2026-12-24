<img src="docs/logo.svg" alt="" width="96" align="right">

# AudioRoute

Spielt mehrere Tonspuren gleichzeitig ab, jede auf einem anderen Lautsprecher oder
Kopfhörer. So läuft zum Beispiel ein Film auf Deutsch über die Lautsprecher und
gleichzeitig auf Englisch über Kopfhörer.

Für Linux und Windows.

![AudioRoute mit einem Film: oben das Bild, darunter drei Ausgaben auf Deutsch, Englisch und Französisch](docs/screenshot.png)

## So geht's

1. Eine Quelle öffnen, auf einem von drei Wegen:
   - **Film öffnen:** eine Datei mit mehreren Tonspuren. Jede Ausgabe bekommt eine
     andere Sprache.
   - **Einzelne Dateien:** mehrere Audiodateien, eine je Ausgabe.
   - **Stream öffnen:** eine Adresse aus dem Netzwerk oder Internet, auch live.
2. Für jede Ausgabe die Tonspur (Sprache) und das Gerät wählen.
3. Mit dem Testton (Notensymbol) prüfen, ob auf dem Gerät etwas ankommt. Jede Ausgabe
   hat ihre eigene kurze Melodie, damit man sie auseinanderhalten kann.
4. Wiedergabe starten. Alle Ausgaben laufen gemeinsam, das Filmbild erscheint oben
   im Fenster.

## Was noch geht

- Bis zu acht Ausgaben gleichzeitig.
- Versatz je Ausgabe, falls ein Gerät etwas früher oder später klingt, etwa bei
  Bluetooth-Kopfhörern.
- Startposition je Ausgabe auf einer Zeitleiste wie im Schnittprogramm.
- Lautstärke und Stumm je Ausgabe.
- Eine eigene Datei je Ausgabe, wenn die Sprachen in getrennten Dateien liegen.
- Fernbedienung: Auf Wunsch lässt sich die App vom Handy oder einem anderen Rechner im
  selben Netzwerk im Browser bedienen.

## Streams

Geöffnet werden Adressen mit `http`, `https`, `rtsp`, `rtmp`, `srt`, `udp`, `rtp` und
`mms`, zum Beispiel eine HLS-Adresse, die auf `.m3u8` endet. Bietet der Stream mehrere
Sprachen an, erscheinen sie wie bei einem Film als Tonspuren. Ist `yt-dlp` installiert,
gehen auch Seiten vieler Videoportale und Mediatheken.

Kopiergeschützte Streams (DRM), wie sie die großen Bezahldienste verwenden, lassen sich
nicht abspielen.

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
