# REST-Schnittstelle

Die App kann im lokalen Netzwerk gesteuert werden: über die Fernbedienung im Browser
oder direkt über diese Schnittstelle, etwa aus Skripten.

## Einschalten

Im Expertenmodus unter „Fernbedienung im Netzwerk“ den Haken setzen. Die App zeigt dann
die Adresse an, zum Beispiel `http://192.168.178.35:7420/`. Der Port ist fest 7420.
Die Einstellung bleibt über Neustarts erhalten.

**Es gibt keine Anmeldung.** Wer den Port erreicht, kann die Wiedergabe steuern und
Ordnerinhalte (Ordner und Mediendateien, keine Dateiinhalte) auflisten. Deshalb ist die
Schnittstelle standardmäßig aus. Nur in Netzwerken einschalten, denen du vertraust, und
den Port nicht ins Internet weiterleiten.

Aufrufe, die etwas ändern, werden abgelehnt (403), wenn sie von einer fremden Webseite
im Browser ausgehen. Skripte und `curl` sind davon nicht betroffen.

## Grundsätzliches

- Daten gehen als JSON hin und zurück.
- Ausgabe A hat die Nummer `0`, Ausgabe B die Nummer `1`.
- Fast alle Aufrufe antworten mit dem vollständigen Zustand (siehe unten).
- Fehler kommen mit passendem Statuscode und `{"error": "Text"}`:
  400 fehlerhafte Eingabe, 403 fremde Webseite, 404 unbekannte Adresse oder Ausgabe,
  422 nicht ausführbar (z. B. keine Datei geladen), 500 Problem mit mpv.

## Aufrufe

| Methode | Adresse | Inhalt | Wirkung |
| --- | --- | --- | --- |
| GET | `/api/state` | – | Zustand lesen |
| GET | `/api/devices` | – | Ausgabegeräte auflisten |
| POST | `/api/devices/test` | `{"name": "auto"}` | Testton auf einem Gerät; 422, wenn es sich nicht öffnen lässt |
| PUT | `/api/slots/{n}/file` | `{"path": "/pfad/film.mkv"}` | Datei in eine Ausgabe laden |
| DELETE | `/api/slots/{n}/file` | – | Ausgabe leeren |
| PATCH | `/api/slots/{n}` | beliebig aus `track`, `device`, `volume`, `muted` | Tonspur, Gerät, Lautstärke (0 bis 100), Stumm |
| PUT | `/api/offset` | `{"offsetMs": 120}` | Versatz von Ausgabe B in Millisekunden |
| PUT | `/api/video` | `{"show": false}` | Bild ein- oder ausblenden |
| POST | `/api/play` | – | Wiedergabe starten |
| POST | `/api/pause` | – | Anhalten |
| POST | `/api/stop` | – | Anhalten und an den Anfang |
| POST | `/api/seek` | `{"seconds": 754.5}` | Zu einer Stelle springen |
| GET | `/api/files?path=/pfad` | – | Ordner auflisten; ohne `path` der persönliche Ordner |

Positiver Versatz: Ausgabe B startet später. Negativer Versatz: Ausgabe A startet später.

## Zustand

```json
{
  "slots": [
    {
      "path": "/filme/film.mkv",
      "fileName": "film.mkv",
      "tracks": [
        { "id": 1, "lang": "deu", "title": "Deutsch", "codec": "ac3", "channels": 6 },
        { "id": 2, "lang": "eng", "title": null, "codec": "dts", "channels": 6 }
      ],
      "track": 1,
      "device": "auto",
      "volume": 100,
      "muted": false,
      "hasVideo": true,
      "duration": 6312.4
    },
    { "…": "Ausgabe B, gleicher Aufbau" }
  ],
  "playing": true,
  "position": 754.5,
  "duration": 6312.4,
  "offsetMs": 0,
  "driftMs": 0.4,
  "showVideo": true,
  "notice": null
}
```

- `position`, `duration`: Sekunden auf der Zeitachse von Ausgabe A.
- `driftMs`: gemessene Abweichung von Ausgabe B vom Soll, `null` solange B nicht spielt.
- `notice`: Hinweis an den Anwender, etwa wenn das Bildfenster geschlossen wurde.
- `device`: Gerätename aus `/api/devices`; `auto` ist der Systemstandard.

## Beispiel

```sh
BASE=http://192.168.178.35:7420
curl -X PUT   $BASE/api/slots/0/file -d '{"path":"/filme/film.mkv"}'
curl -X PUT   $BASE/api/slots/1/file -d '{"path":"/filme/film.mkv"}'
curl -X PATCH $BASE/api/slots/1 -d '{"track":2,"device":"pipewire/alsa_output.usb-headset"}'
curl -X POST  $BASE/api/play
```
