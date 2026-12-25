# Richtlinie: Dokumentation

## Grundsätze

- Dokumentation liegt im Repo neben dem Code und wird im selben Commit geändert
  wie das Verhalten, das sie beschreibt.
- Sprache: Englisch für alles, was nach außen geht: `README.md`, `CHANGELOG.md`,
  `docs/architecture.md`, `docs/rest-api.md`, `docs/features.md`, `CONTRIBUTING.md`, die Texte der Releases und die Beschreibung
  des Repos auf GitHub. Namen aus der Oberfläche stehen dort in ihrer englischen Fassung.
  Diese Richtlinien bleiben deutsch. Ganze Sätze, keine Abkürzungen ohne Erklärung.
- Beschrieben wird der aktuelle Stand. Geplantes wird ausdrücklich als geplant markiert.
- Nichts wiederholen, was der Code oder die Git-Historie schon sagt.

## Was wohin gehört

| Inhalt | Ort |
| --- | --- |
| Was die App ist, wie man sie startet und baut | `README.md` |
| Aufbau, Datenfluss, Audio-Pfad | `docs/architecture.md` |
| REST-Schnittstelle | `docs/rest-api.md` |
| Bedienung für Anwender | `docs/benutzung.md` |
| Entscheidungen mit Begründung | `docs/entscheidungen/NNNN-titel.md` |
| Regeln für die Arbeit am Projekt | `docs/richtlinien/` |
| Änderungen je Version | `CHANGELOG.md` |

Eine Datei wird erst angelegt, wenn es Inhalt für sie gibt.

## Entscheidungen

Eine Entscheidung wird festgehalten, wenn sie schwer umkehrbar ist oder jemand später
fragen würde, warum es so gelöst ist (z. B. Wahl einer Audio-Bibliothek, Dateiformat).
Aufbau: Ausgangslage, Entscheidung, verworfene Alternativen, Folgen. Dateien werden
fortlaufend nummeriert und nachträglich nicht umgeschrieben; eine neue Entscheidung
ersetzt die alte und verweist auf sie.

## Kommentare im Code

- Rust: öffentliche Typen und Funktionen bekommen `///`-Kommentare; bei Zeit- und
  Pegelwerten gehört die Einheit dazu (Sekunden, Millisekunden, Prozent).
- Kommentare erklären das Warum, nicht das Was.

## Changelog

Format nach „Keep a Changelog“, englisch, mit den Abschnitten Added, Changed, Fixed.
Einträge aus Sicht der Anwender, nicht als Commit-Liste. Der Abschnitt einer Version wird
beim Release zum Text des Releases auf GitHub; ohne ihn bricht der Build ab. Darunter hängt
der Build die Tabelle aus `.github/release-downloads.md`, welche Datei zu welchem System gehört.
