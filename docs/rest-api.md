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

**HTTPS** ist freiwillig. Die App stellt sich das Zertifikat selbst aus, deshalb warnt jeder
Browser beim ersten Öffnen; `curl` braucht `-k`. Wer dann noch `http://` aufruft, wird
umgeleitet.

**Die Anmeldung** ist ebenfalls freiwillig (HTTP Basic, `curl -u name:passwort`). Ist sie an,
antwortet alles ohne gültige Anmeldung mit 401. Ohne HTTPS geht das Passwort
unverschlüsselt durchs Netzwerk.

**Ohne Anmeldung gilt:** Wer den Port erreicht, kann die Wiedergabe steuern und
Ordnerinhalte (Ordner und Mediendateien, keine Dateiinhalte) auflisten. Deshalb ist die
Schnittstelle standardmäßig aus. Nur in Netzwerken einschalten, denen du vertraust, und
den Port nicht ins Internet weiterleiten.

Aufrufe, die etwas ändern, werden abgelehnt (403), wenn sie von einer fremden Webseite
im Browser ausgehen. Skripte und `curl` sind davon nicht betroffen.

## Grundsätzliches

- Daten gehen als JSON hin und zurück.
- Ausgaben werden ab `0` gezählt: Ausgabe 1 hat die Nummer `0`, Ausgabe 2 die Nummer `1`
  und so weiter. Es gibt mindestens 2 und höchstens 8 Ausgaben.
- Eine Ausgabe ist die Haupttonspur: Sie gibt den Takt vor und zeigt das Bild, die
  anderen richten sich nach ihr. Am Anfang ist das Ausgabe 1; welche es ist, steht im
  Zustand unter `master`.
- Fast alle Aufrufe antworten mit dem vollständigen Zustand (siehe unten).
- Fehler kommen mit passendem Statuscode und `{"error": "Text"}`, der Text in der
  Sprache der App (`language` im Zustand):
  400 fehlerhafte Eingabe, 401 Anmeldung fehlt oder ist falsch (ohne Text), 403 fremde Webseite, 404 unbekannte Adresse oder Ausgabe,
  422 nicht ausführbar (z. B. keine Datei geladen), 500 Problem mit mpv.

## Aufrufe

| Methode | Adresse | Inhalt | Wirkung |
| --- | --- | --- | --- |
| GET | `/api/state` | – | Zustand lesen |
| GET | `/api/devices` | – | Ausgabegeräte auflisten |
| POST | `/api/devices/test` | `{"name": "auto", "melody": 0}` | Testmelodie auf einem Gerät; `melody` (0 bis 7, freiwillig) wählt eine von acht, üblich ist die Nummer der Ausgabe. 422, wenn sich das Gerät nicht öffnen lässt |
| GET | `/api/slots/{n}/waveform` | – | Wellenform dessen, was die Ausgabe spielt (siehe unten) |
| GET | `/api/clock` | – | Wiedergabeposition in diesem Augenblick: `{"playing": true, "position": 12.34}`. Der Zustand nennt nur die Position der letzten Messung. Mit `?slot=1&browser=kennung` zählt der Aufrufer für vier Sekunden als gekoppelt |
| GET | `/api/slots/{n}/listen` | – | Ton dessen, was die Ausgabe spielt, als Datei für einen Browser (siehe „Mithören“) |
| GET | `/api/listen/{datei}` | – | Die Tondatei (WAV). Versteht `Range`, damit der Browser springen kann |
| PUT | `/api/slots/{n}/file` | `{"path": "/pfad/film.mkv"}` | Datei oder Stream in eine Ausgabe laden; `path` ist ein Pfad oder eine Stream-Adresse (`https://…`) |
| DELETE | `/api/slots/{n}/file` | – | Ausgabe leeren |
| PATCH | `/api/slots/{n}` | beliebig aus `track`, `device`, `volume`, `muted`, `remoteOnly`, `offsetMs`, `name` | Tonspur, Gerät, Lautstärke (0 bis 100), Stumm, nur für Remote, Versatz in Millisekunden, Name (höchstens 40 Zeichen; leer gibt der Ausgabe ihre Nummer zurück) |
| POST | `/api/slots` | – oder `{"empty": true}` | Ausgabe hinzufügen; sie übernimmt die Quelle der Haupttonspur mit einer noch freien Tonspur, mit `empty` bleibt sie leer |
| POST | `/api/slots/{n}/move` | `{"to": 1}` | Ausgabe an eine andere Stelle setzen; die dazwischen rücken auf. Die Haupttonspur bleibt Haupttonspur, wohin sie auch rückt |
| PUT | `/api/master` | `{"slot": 1}` | Ausgabe zur Haupttonspur machen. Der Versatz aller Ausgaben wird auf sie umgerechnet, sodass alles so klingt wie zuvor |
| DELETE | `/api/slots/{n}` | – | Ausgabe entfernen; spätere rücken auf. Nicht für die Haupttonspur und nicht unter zwei Ausgaben (422) |
| PUT | `/api/language` | `{"language": "en"}` | Sprache der Oberfläche und der Meldungen: `de` oder `en`. Gilt für das Fenster und alle Browser. Gemerkt wird wie beim Bild nur die Wahl aus den Einstellungen der App |
| PUT | `/api/waveform` | `{"show": true}` | Wellenformen in den Clips ein- oder ausschalten; am Anfang sind sie aus. Gemerkt wird wie beim Bild nur die Wahl aus den Einstellungen der App |
| PUT | `/api/video` | `{"show": false}` | Bild ein- oder ausblenden. Die App merkt sich nur die Wahl aus ihren eigenen Einstellungen, nicht die über diese Adresse |
| POST | `/api/play` | – | Wiedergabe starten |
| POST | `/api/pause` | – | Anhalten |
| POST | `/api/stop` | – | Anhalten und an den Anfang |
| POST | `/api/seek` | `{"seconds": 754.5}` | Zu einer Stelle springen |
| GET | `/api/files?path=/pfad` | – | Ordner auflisten; ohne `path` der persönliche Ordner |

Positiver Versatz: Die Ausgabe spielt später als die Haupttonspur. Negativer Versatz: Sie
spielt früher. Die Haupttonspur selbst hat keinen Versatz (422).

## Wellenform

Die Wellenform einer Datei wird im Hintergrund berechnet. Die Antwort hat ein Feld
`status`:

- `{"status": "pending"}`: Sie wird noch berechnet; später erneut fragen.
- `{"status": "none"}`: Es gibt keine: bei einem Stream, einer leeren Ausgabe oder
  solange Wellenformen ausgeschaltet sind (`showWaveform` im Zustand).
- `{"status": "ready", "bucketMs": 25, "peaks": "…"}`: `peaks` ist Base64 mit einem Byte
  je Stück von `bucketMs` Millisekunden, von `0` (still) bis `255` (voller Pegel).

## Mithören

Ein Browser an der Fernbedienung kann sich an eine Ausgabe koppeln und ihren Ton selbst
abspielen. Die Datei enthält den Ton in voller Lautstärke; `volume` und `muted` der Ausgabe
wendet der Browser selbst an. Das muss
am Rechner in den Einstellungen erlaubt sein (`allowListening` im Zustand); über die
REST-Schnittstelle lässt es sich nicht einschalten. Es geht mit Dateien, nicht mit Streams.

`GET /api/slots/{n}/listen` antwortet mit einem Feld `status`:

- `{"status": "pending"}`: Die Datei wird noch geschrieben; später erneut fragen.
- `{"status": "none"}`: Es gibt keinen Ton: nicht erlaubt, ein Stream oder nichts geladen.
- `{"status": "ready", "file": "….wav"}`: Die Datei liegt unter `/api/listen/….wav`.

Die Datei beginnt am Anfang der Quelle. Die Stelle, die gerade zu hören sein soll, ist
`position` aus `/api/clock` minus `offsetMs` der Ausgabe.

## Zustand

```json
{
  "slots": [
    {
      "name": null,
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
      "remoteOnly": false,
      "linked": 0,
      "hasVideo": true,
      "duration": 6312.4,
      "offsetMs": 0,
      "driftMs": null
    },
    { "…": "Ausgabe 2 und weitere, gleicher Aufbau" }
  ],
  "master": 0,
  "playing": true,
  "position": 754.5,
  "duration": 6312.4,
  "live": false,
  "showVideo": true,
  "showWaveform": false,
  "language": "de",
  "allowListening": false,
  "notice": null
}
```

- `master`: Nummer der Haupttonspur in `slots`.
- `name`: Name, den der Anwender der Ausgabe gegeben hat, sonst `null`.
- `position`, `duration`: Sekunden auf der Zeitachse der Haupttonspur.
- `path`, `fileName`, `isStream`: Pfad der Datei oder Adresse des Streams, ein kurzer
  Name zum Anzeigen und ob es ein Stream ist. Erlaubt sind `http`, `https`, `rtsp`,
  `rtsps`, `rtmp`, `rtmps`, `rtp`, `udp`, `srt`, `mms` und `mmsh`; alles andere wird
  mit 422 abgelehnt.
- `live`: Die Haupttonspur spielt einen Live-Stream. Er hat kein festes Ende, `duration`
  wächst mit.
- `remoteOnly`: Die Ausgabe ist nur in gekoppelten Browsern zu hören; `device` bleibt für
  später gemerkt.
- `linked`: Wie viele Browser gerade an die Ausgabe gekoppelt sind.
- `offsetMs`: Versatz der Ausgabe gegenüber der Haupttonspur.
- `driftMs`: gemessene Abweichung der Ausgabe von ihrem Soll, `null` solange sie nicht
  spielt und immer bei der Haupttonspur.
- `notice`: Hinweis an den Anwender, etwa wenn das Bildfenster geschlossen wurde.
- `device`: Gerätename aus `/api/devices`; `auto` ist der Systemstandard, `none` heißt: kein
  Ton am Rechner. Die Ausgabe läuft dann lautlos im Takt mit, etwa für einen Browser, der
  mithört. So beginnt jede Ausgabe außer der ersten.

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
