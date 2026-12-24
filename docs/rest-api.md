# REST-Schnittstelle

Die App kann im lokalen Netzwerk gesteuert werden: über die Fernbedienung im Browser
oder direkt über diese Schnittstelle, etwa aus Skripten.

## Einschalten

Unter „Einstellungen“ bei „Fernbedienung im Netzwerk“ den Haken setzen. Die App zeigt dann
die Adresse an, zum Beispiel `http://192.168.178.35:7420/`. Ein Klick darauf öffnet sie im
Browser des Rechners. Adresse und Port lassen sich dort einstellen: „Alle Netzwerke“,
eine bestimmte Adresse des Rechners oder „Nur dieser Rechner“; der Port ist 7420, solange
kein anderer gewählt ist (möglich sind 1024 bis 65535).
Die Einstellung bleibt über Neustarts erhalten.

**Es gibt keine Anmeldung.** Wer den Port erreicht, kann die Wiedergabe steuern und
Ordnerinhalte (Ordner und Mediendateien, keine Dateiinhalte) auflisten. Deshalb ist die
Schnittstelle standardmäßig aus. Nur in Netzwerken einschalten, denen du vertraust, und
den Port nicht ins Internet weiterleiten.

Aufrufe, die etwas ändern, werden abgelehnt (403), wenn sie von einer fremden Webseite
im Browser ausgehen. Skripte und `curl` sind davon nicht betroffen.

## Grundsätzliches

- Daten gehen als JSON hin und zurück.
- Ausgaben werden ab `0` gezählt: Ausgabe 1 hat die Nummer `0`, Ausgabe 2 die Nummer `1`
  und so weiter. Es gibt mindestens 2 und höchstens 8 Ausgaben.
- Ausgabe 1 gibt den Takt vor und zeigt das Bild; die anderen richten sich nach ihr.
- Fast alle Aufrufe antworten mit dem vollständigen Zustand (siehe unten).
- Fehler kommen mit passendem Statuscode und `{"error": "Text"}`:
  400 fehlerhafte Eingabe, 403 fremde Webseite, 404 unbekannte Adresse oder Ausgabe,
  422 nicht ausführbar (z. B. keine Datei geladen), 500 Problem mit mpv.

## Aufrufe

| Methode | Adresse | Inhalt | Wirkung |
| --- | --- | --- | --- |
| GET | `/api/state` | – | Zustand lesen |
| GET | `/api/devices` | – | Ausgabegeräte auflisten |
| POST | `/api/devices/test` | `{"name": "auto", "melody": 0}` | Testmelodie auf einem Gerät; `melody` (0 bis 7, freiwillig) wählt eine von acht, üblich ist die Nummer der Ausgabe. 422, wenn sich das Gerät nicht öffnen lässt |
| PUT | `/api/slots/{n}/file` | `{"path": "/pfad/film.mkv"}` | Datei oder Stream in eine Ausgabe laden; `path` ist ein Pfad oder eine Stream-Adresse (`https://…`) |
| DELETE | `/api/slots/{n}/file` | – | Ausgabe leeren |
| PATCH | `/api/slots/{n}` | beliebig aus `track`, `device`, `volume`, `muted`, `offsetMs` | Tonspur, Gerät, Lautstärke (0 bis 100), Stumm, Versatz in Millisekunden |
| POST | `/api/slots` | – oder `{"empty": true}` | Ausgabe hinzufügen; sie übernimmt die Quelle von Ausgabe 1 mit einer noch freien Tonspur, mit `empty` bleibt sie leer |
| POST | `/api/slots/{n}/move` | `{"to": 1}` | Ausgabe an eine andere Stelle setzen; die dazwischen rücken auf. Nicht für und nicht vor Ausgabe 1 (422) |
| DELETE | `/api/slots/{n}` | – | Ausgabe entfernen; spätere rücken auf. Nicht für Ausgabe 1 und nicht unter zwei Ausgaben (422) |
| PUT | `/api/video` | `{"show": false}` | Bild ein- oder ausblenden. Die App merkt sich nur die Wahl aus ihren eigenen Einstellungen, nicht die über diese Adresse |
| POST | `/api/play` | – | Wiedergabe starten |
| POST | `/api/pause` | – | Anhalten |
| POST | `/api/stop` | – | Anhalten und an den Anfang |
| POST | `/api/seek` | `{"seconds": 754.5}` | Zu einer Stelle springen |
| GET | `/api/files?path=/pfad` | – | Ordner auflisten; ohne `path` der persönliche Ordner |

Positiver Versatz: Die Ausgabe spielt später als Ausgabe 1. Negativer Versatz: Sie spielt
früher. Ausgabe 1 selbst hat keinen Versatz (422).

## Zustand

```json
{
  "slots": [
    {
      "path": "/filme/film.mkv",
      "fileName": "film.mkv",
      "isStream": false,
      "tracks": [
        { "id": 1, "lang": "deu", "title": "Deutsch", "codec": "ac3", "channels": 6 },
        { "id": 2, "lang": "eng", "title": null, "codec": "dts", "channels": 6 }
      ],
      "track": 1,
      "device": "auto",
      "volume": 100,
      "muted": false,
      "hasVideo": true,
      "duration": 6312.4,
      "offsetMs": 0,
      "driftMs": null
    },
    { "…": "Ausgabe 2 und weitere, gleicher Aufbau" }
  ],
  "playing": true,
  "position": 754.5,
  "duration": 6312.4,
  "live": false,
  "showVideo": true,
  "notice": null
}
```

- `position`, `duration`: Sekunden auf der Zeitachse von Ausgabe 1.
- `path`, `fileName`, `isStream`: Pfad der Datei oder Adresse des Streams, ein kurzer
  Name zum Anzeigen und ob es ein Stream ist. Erlaubt sind `http`, `https`, `rtsp`,
  `rtsps`, `rtmp`, `rtmps`, `rtp`, `udp`, `srt`, `mms` und `mmsh`; alles andere wird
  mit 422 abgelehnt.
- `live`: Ausgabe 1 spielt einen Live-Stream. Er hat kein festes Ende, `duration`
  wächst mit.
- `offsetMs`: Versatz der Ausgabe gegenüber Ausgabe 1.
- `driftMs`: gemessene Abweichung der Ausgabe von ihrem Soll, `null` solange sie nicht
  spielt und immer bei Ausgabe 1.
- `notice`: Hinweis an den Anwender, etwa wenn das Bildfenster geschlossen wurde.
- `device`: Gerätename aus `/api/devices`; `auto` ist der Systemstandard.

## Beispiel

```sh
BASE=http://192.168.178.35:7420
curl -X PUT   $BASE/api/slots/0/file -d '{"path":"/filme/film.mkv"}'
curl -X PUT   $BASE/api/slots/1/file -d '{"path":"/filme/film.mkv"}'
curl -X PATCH $BASE/api/slots/1 -d '{"track":2,"device":"pipewire/alsa_output.usb-headset"}'
curl -X POST  $BASE/api/slots                      # dritte Ausgabe
curl -X PATCH $BASE/api/slots/2 -d '{"offsetMs":120}'
curl -X POST  $BASE/api/play
```
