// The texts of the interface in German and English, and the language in use.
// Each text stands with both versions side by side, so none can be forgotten.
// No DOM at load time, so Node can run this file directly in the tests.

export type Language = 'de' | 'en';

export const LANGUAGES: readonly Language[] = ['de', 'en'];

/** `{name}` in a text is filled in by `t`. First German, then English. */
export const TEXTS = {
  // Header
  back: ['Zurück', 'Back'],
  open: ['Öffnen', 'Open'],
  add: ['Hinzufügen', 'Add'],
  openFilm: ['Film öffnen', 'Open film'],
  openFiles: ['Dateien', 'Files'],
  openStream: ['Adressen', 'Addresses'],
  waysInfo: ['Was passiert damit?', 'What happens with it?'],
  waysDesktop: [
    'Film öffnen: eine Datei mit mehreren Tonspuren. Ersetzt alles, was geladen ist; jede Ausgabe bekommt eine andere Sprache. Dateien und Adressen kommen in den Pool. Ist noch nichts geladen, liegen sie gleich auf den Ausgaben bereit.',
    'Open film: one file with several audio tracks. Replaces all that is loaded; every output gets another language. Files and addresses go into the pool. If nothing is loaded yet, they are put on the outputs at once.',
  ],
  waysBrowser: [
    'Dateien von diesem Gerät werden auf den Rechner geladen und kommen in den Pool, Adressen ebenso. Ist noch nichts geladen, liegen sie gleich auf den Ausgaben bereit. Dateien lassen sich auch ins Fenster ziehen.',
    'Files from this device are uploaded to the computer and go into the pool, addresses too. If nothing is loaded yet, they are put on the outputs at once. Files can also be dragged into the window.',
  ],
  uploadLimit: ['Dateien bis {size} GB', 'Files up to {size} GB'],
  uploadTooLarge: ['{name} ist zu groß. Erlaubt sind höchstens {size} GB.', '{name} is too large. At most {size} GB are allowed.'],
  maxUpload: ['Größte Datei beim Hochladen', 'Largest file to upload'],
  maxUploadAny: ['Beliebig groß', 'Any size'],
  setupMenu: ['Ausgaben speichern, laden oder zurücksetzen', 'Save, load or reset the outputs'],
  saveSetup: ['Ausgaben speichern', 'Save outputs'],
  saveSetupHint: ['Schreibt Ausgaben, Geräte und Quellen in eine Datei.', 'Writes outputs, devices and sources to a file.'],
  loadSetup: ['Ausgaben laden', 'Load outputs'],
  loadSetupHint: ['Liest sie aus einer Datei und ersetzt die jetzigen.', 'Reads them from a file and replaces the current ones.'],
  resetAll: ['Zurücksetzen', 'Reset'],
  resetAllHint: [
    'Entfernt alles Geladene und stellt die Ausgaben wie beim Start her. Einstellungen und hochgeladene Dateien bleiben.',
    'Removes everything loaded and puts the outputs back as at the start. Settings and uploaded files stay.',
  ],
  resetConfirm: ['Wirklich zurücksetzen?', 'Really reset?'],
  settings: ['Einstellungen', 'Settings'],

  // Sources
  noSource: ['Keine Quelle geladen', 'No source loaded'],
  noSourceShort: ['Keine Quelle', 'No source'],
  unnamedSource: ['Quelle ohne Namen', 'Unnamed source'],
  noTrack: ['Keine Tonspur gefunden', 'No audio track found'],
  loading: ['Lade …', 'Loading …'],
  loadingOutput: ['Lade {name} …', 'Loading {name} …'],
  loadingStep: ['Lade Ausgabe {step} von {total} …', 'Loading output {step} of {total} …'],
  loadingOutputs: ['Lade Ausgaben …', 'Loading outputs …'],
  preparingOutputs: ['Bereite Ausgaben vor …', 'Preparing outputs …'],
  droppedOne: [
    'Es sind höchstens {max} Ausgaben möglich. Geöffnet werden die ersten {max}. Eine weitere Quelle wurde ausgelassen.',
    'At most {max} outputs are possible. The first {max} are opened. One more source was left out.',
  ],
  droppedMany: [
    'Es sind höchstens {max} Ausgaben möglich. Geöffnet werden die ersten {max}. {count} weitere Quellen wurden ausgelassen.',
    'At most {max} outputs are possible. The first {max} are opened. {count} more sources were left out.',
  ],
  pictureHere: ['Hier erscheint das Bild des Films.', 'The film’s picture appears here.'],
  detachPicture: ['Bild in eigenem Fenster zeigen, zum Beispiel auf einem Beamer', 'Show the picture in its own window, for example on a projector'],
  attachPictureAll: ['Alle Bildfenster schließen und das Bild wieder hier zeigen', 'Close all picture windows and show the picture here again'],
  attachPicture: ['Bild wieder hier zeigen', 'Show the picture here again'],
  pictureElsewhere: [
    'Das Bild läuft in einem eigenen Fenster.',
    'The picture is in a window of its own.',
  ],
  pictureElsewhereBrowser: [
    'Das Bild läuft in einem eigenen Browserfenster.',
    'The picture is in a browser window of its own.',
  ],
  pictureWindowBlocked: [
    'Der Browser hat das Fenster blockiert. Erlaube Pop-ups für diese Seite und versuche es noch einmal.',
    'The browser blocked the window. Allow pop-ups for this page and try again.',
  ],
  hidePicture: ['Bild auf diesem Gerät ausblenden', 'Hide the picture on this device'],
  hidePictureAll: ['Bild ausblenden', 'Hide the picture'],
  unhidePictureAll: ['Bild einblenden', 'Show the picture'],
  unhidePicture: ['Bild auf diesem Gerät einblenden', 'Show the picture on this device'],
  pictureWindow: ['Bildfenster {n}', 'Picture window {n}'],
  closePictureWindow: ['Bildfenster {n} schließen', 'Close picture window {n}'],
  mainPictureBack: ['Bild wieder in die App holen', 'Bring the picture back into the app'],
  addPicture: ['Weiteres Bildfenster', 'Another picture window'],
  addPictureHint: [
    'Öffnet das Bild in einem weiteren Fenster, zum Beispiel für einen zweiten Beamer. Vollbild: Doppelklick oder F.',
    'Opens the picture in one more window, for example for a second projector. Full screen: double-click or F.',
  ],
  addPictureTooMany: ['Mehr Bildfenster gehen nicht.', 'No more picture windows are possible.'],
  addPictureNoFilm: ['Geht, sobald ein Film mit Bild geladen ist.', 'Possible once a film with a picture is loaded.'],
  addPictureNoStream: [
    'Weitere Bildfenster gehen nicht mit Live-Streams und direkten Stream-Adressen.',
    'Live streams and direct stream addresses cannot have further picture windows.',
  ],
  downloadAsking: ['Video wird gesucht …', 'Looking up the video …'],
  downloadRunning: ['Video wird geladen: {percent} %', 'Fetching the video: {percent} %'],
  downloadRunningNoSize: ['Video wird geladen …', 'Fetching the video …'],
  controlOff: ['Dieses Gerät sieht und hört nur zu.', 'This device only watches and listens.'],
  controlOn: ['Dieses Gerät steuert die Wiedergabe.', 'This device controls playback.'],
  controlLocked: ['Gesteuert wird nur am Rechner.', 'Only the computer itself controls playback.'],
  controlTake: ['Steuerung übernehmen', 'Take control'],
  controlGive: ['Steuerung abgeben', 'Give up control'],
  allowControl: ['Steuerung im Browser erlauben', 'Allow control from the browser'],
  allowControlHint: [
    'Ein Browser steuert erst nach „Steuerung übernehmen“. Ohne den Haken steuert nur der Rechner, auch keine Skripte.',
    'A browser controls playback only after “Take control”. Without the tick only the computer does, scripts neither.',
  ],
  speed: ['Geschwindigkeit', 'Speed'],
  fullScreen: ['Vollbild', 'Full screen'],
  quality: ['Auflösung des Bildes', 'Resolution of the picture'],
  qualityBest: ['Beste', 'Best'],
  qualityBestOf: ['Beste ({height}p)', 'Best ({height}p)'],
  qualityUpTo: ['Höchstens {height}p', 'At most {height}p'],
  qualityChanging: ['Auflösung wird gewechselt …', 'Changing the resolution …'],
  maxHeight: ['Standardauflösung für Videos', 'Default resolution for videos'],
  keptVideos: ['Geladene Videos behalten', 'Keep fetched videos'],
  keptVideosHint: [
    'So viele Videos bleiben nach der Nutzung auf dem Rechner, höchstens eine Woche. Erneut geöffnet, werden sie nicht noch einmal geladen. Was im Pool ist, zählt nicht mit. Ein Film kann über 1 GB belegen.',
    'So many videos stay on the computer after use, for a week at most. Opened again, they are not fetched again. Those in the pool do not count. A film can take more than 1 GB.',
  ],
  transferLimit: ['Übertragung begrenzen', 'Limit transfers'],
  transferLimitHint: [
    'Höchstens so schnell werden Videos geladen, ab dem nächsten Video und je Video. Browser im Netzwerk teilen sich dieselbe Menge für Bild, Ton und Hochladen. Zu wenig lässt die Wiedergabe warten: 1080p braucht etwa 5 Mbit/s. Direkt geöffnete Streams und Live-Sendungen sind nicht begrenzt.',
    'Videos are fetched no faster than this, from the next video on and for each video. Browsers in the network share the same amount for picture, sound and uploads. Too little makes playback wait: 1080p needs about 5 Mbit/s. Streams opened directly and live broadcasts are not limited.',
  ],
  transferUnlimited: ['Unbegrenzt', 'No limit'],
  transferUpTo: ['Höchstens {rate} Mbit/s', 'At most {rate} Mbit/s'],
  syncTitle: ['Gleichlauf', 'Sync'],
  syncGood: ['synchron', 'in sync'],
  syncAsSet: ['wie eingestellt', 'as set'],
  syncEarly: ['zu früh', 'too early'],
  syncLate: ['zu spät', 'too late'],
  syncEarlier: ['früher', 'earlier'],
  syncLater: ['später', 'later'],
  syncAgo: ['vor {seconds} s', '{seconds} s ago'],
  syncNow: ['jetzt', 'now'],
  syncView: ['Darstellung des Gleichlaufs', 'How sync is shown'],
  syncViewBoth: ['Pendel und Verlauf', 'Pendulum and course'],
  syncViewPendulum: ['Pendel mit Punktspur', 'Pendulum with a trail of dots'],
  syncViewCourse: ['Zeitverlauf', 'Course over time'],
  syncViewLine: ['Punktlinie', 'Line of dots'],
  syncWaiting: ['wird gemessen …', 'measuring …'],
  syncPaused: ['angehalten', 'paused'],
  keptNone: ['Keine', 'None'],
  keptCount: ['Die letzten {count}', 'The last {count}'],
  maxHeightHint: [
    'Auflösung für Videoseiten wie YouTube. Mehr als 1080p braucht Platz, eine schnelle Leitung und einen schnellen Rechner.',
    'Resolution for video sites such as YouTube. More than 1080p takes space, a fast connection and a fast computer.',
  ],
  maxSound: ['Ton aus dem Netz', 'Sound from the web'],
  maxSoundHint: [
    'Tonqualität für Videoseiten wie YouTube. Gilt für Videos, die ab jetzt geladen werden. Weniger spart Datenvolumen.',
    'Sound quality for video sites such as YouTube. Applies to videos fetched from now on. Less saves data.',
  ],
  soundUpTo: ['Höchstens {rate} kbit/s', 'At most {rate} kbit/s'],
  poolTitle: ['Pool', 'Pool'],
  poolFetching: ['Wird heruntergeladen: {percent} %', 'Downloading: {percent} %'],
  poolFetched: ['Heruntergeladen', 'Downloaded'],
  yes: ['Ja', 'Yes'],
  no: ['Nein', 'No'],
  close: ['Schließen', 'Close'],
  poolInfo: ['Informationen', 'Information'],
  poolInfoName: ['Informationen zu {name}', 'Information about {name}'],
  poolFactAddress: ['Adresse', 'Address'],
  poolFactFile: ['Datei', 'File'],
  poolFactOrigin: ['Herkunft', 'Origin'],
  poolFactUploaded: ['Im Browser hochgeladen', 'Uploaded in a browser'],
  poolFactLength: ['Länge', 'Length'],
  poolFactCut: ['Ausschnitt', 'Part played'],
  poolFactSize: ['Größe', 'Size'],
  poolFactBitrate: ['Bitrate', 'Bit rate'],
  poolFactAverage: ['etwa {rate}', 'about {rate}'],
  poolFactPicture: ['Bild', 'Picture'],
  poolFactResolution: ['Auflösung', 'Resolution'],
  poolFactFps: ['Bildrate', 'Frame rate'],
  poolFactFpsValue: ['{fps} Bilder/s', '{fps} fps'],
  poolFactCodec: ['Videoformat', 'Video format'],
  poolFactTracks: ['Tonspuren', 'Audio tracks'],
  poolFactDownload: ['Download', 'Download'],
  poolSearch: ['Im Pool suchen …', 'Search the pool …'],
  poolSearchLabel: ['Im Pool suchen', 'Search the pool'],
  poolFound: ['{found} von {all}', '{found} of {all}'],
  poolEmpty: [
    'Hier sammeln sich Dateien und Adressen. Hinzufügen oder ins Fenster ziehen, dann eine Tonspur auf eine Ausgabe ziehen.',
    'Files and addresses gather here. Add them or drag them into the window, then drag an audio track onto an output.',
  ],
  poolAddStreams: ['Adressen hinzufügen', 'Add addresses'],
  poolStreamHint: ['Eine Adresse je Zeile. Alle kommen in den Pool.', 'One address per line. All of them go into the pool.'],
  poolDragHint: ['Auf eine Ausgabe oder in die Warteschlange ziehen', 'Drag onto an output or into the queue'],
  poolRetry: ['Erneut laden', 'Load again'],
  poolRetryName: ['{name} erneut laden', 'Load {name} again'],
  clipTitle: ['Zuschneiden: Start und Ende festlegen', 'Cut: set start and end'],
  gainTitle: ['Lautstärke anpassen', 'Adjust the volume'],
  gainName: ['Lautstärke von {name} anpassen', 'Adjust the volume of {name}'],
  gainLabel: ['Lautstärke in Dezibel', 'Volume in decibels'],
  gainDown: ['1 dB leiser', '1 dB quieter'],
  gainUp: ['1 dB lauter', '1 dB louder'],
  gainReset: ['Unverändert (0 dB)', 'Unchanged (0 dB)'],
  gainFull: ['Voll aussteuern', 'Up to full level'],
  gainFullTitle: ['So laut, dass die lauteste Stelle gerade noch nicht verzerrt', 'As loud as it goes without distorting the loudest place'],
  gainPeak: ['Lauteste Stelle: vorher {before}, jetzt {after}. Bei 0 dB ist Schluss.', 'Loudest place: {before} before, {after} now. The limit is 0 dB.'],
  gainOver: [
    'Lauteste Stelle: vorher {before}, jetzt {after}. Die roten Stellen verzerren, wenn die Ausgabe auf 100 % steht.',
    'Loudest place: {before} before, {after} now. What is red distorts with the output at 100 %.',
  ],
  gainNoWave: ['Hierfür gibt es keine Wellenform. Anpassen geht trotzdem.', 'There is no waveform for this. Adjusting works all the same.'],
  poolFactGain: ['Lautstärke', 'Volume'],
  cutTitle: ['Zuschneiden', 'Cut'],
  cutStart: ['Anfang', 'Start'],
  cutEnd: ['Ende', 'End'],
  cutReset: ['Nicht zuschneiden', 'Do not cut'],
  cutApply: ['Übernehmen', 'Apply'],
  cutLength: ['Bleibt: {length} von {whole}', 'Left: {length} of {whole}'],
  cutWavePending: ['Wellenform wird berechnet …', 'Working out the waveform …'],
  cutNoWave: ['Hierfür gibt es keine Wellenform. Zuschneiden geht trotzdem.', 'There is no waveform for this. Cutting works all the same.'],
  clipName: ['{name} zuschneiden', 'Cut {name}'],
  clipFrom: ['Von', 'From'],
  clipTo: ['Bis', 'To'],
  clipUnreadable: ['Bitte als 1:23 oder in Sekunden angeben.', 'Please give it as 1:23 or in seconds.'],
  queueTitle: ['Warteschlange', 'Queue'],
  queueNext: ['Nächstes aus der Warteschlange', 'Next in the queue'],
  queuePlaying: ['Läuft gerade', 'Playing now'],
  queuePaused: ['Angehalten', 'Paused'],
  queueEmpty: [
    'Einträge aus dem Pool hierher ziehen oder dort „+“ drücken. Sie spielen der Reihe nach.',
    'Drag entries of the pool here, or press “+” there. They play in turn.',
  ],
  queueAdd: ['In die Warteschlange: spielt, sobald das Vorherige endet', 'Add to the queue: plays once what comes before has ended'],
  queueAddName: ['{name} in die Warteschlange', 'Add {name} to the queue'],
  queueNoEnd: ['Hat kein Ende und kann nicht in die Warteschlange', 'Has no end and cannot be queued'],
  queueEarlier: ['{name} früher spielen', 'Play {name} earlier'],
  queueLater: ['{name} später spielen', 'Play {name} later'],
  queueRemove: ['{name} aus der Warteschlange nehmen', 'Remove {name} from the queue'],
  playlistTitle: ['Playlist', 'Playlist'],
  playlistText: [
    'Diese Adresse ist eine Playlist mit {count} Videos. Sie kommen in den Pool und spielen der Reihe nach.',
    'This address is a playlist of {count} videos. They go into the pool and play one after the other.',
  ],
  playlistTextMore: [
    'Diese Adresse ist eine Playlist mit mehr als {count} Videos. Sie kommen in den Pool und spielen der Reihe nach.',
    'This address is a playlist of more than {count} videos. They go into the pool and play one after the other.',
  ],
  playlistCount: ['Wie viele Videos?', 'How many videos?'],
  playlistReading: ['Playlist wird gelesen …', 'Reading the playlist …'],
  poolRemove: ['Aus dem Pool nehmen', 'Remove from the pool'],
  poolRemoveUploaded: ['Aus dem Pool nehmen. Die hochgeladene Datei wird gelöscht.', 'Remove from the pool. The uploaded file is deleted.'],
  poolRemoveName: ['{name} aus dem Pool nehmen', 'Remove {name} from the pool'],
  poolRemoveUsed: ['Aus dem Pool und aus den Ausgaben nehmen, die es spielen', 'Remove from the pool and from the outputs that play it'],
  poolChoose: ['Aus dem Pool wählen …', 'Choose from the pool …'],
  uploading: ['{name} wird hochgeladen: {percent} %', 'Uploading {name}: {percent} %'],
  uploadCancelled: ['Das Hochladen wurde abgebrochen.', 'Uploading was cancelled.'],
  uploadFailedOne: ['{name} wurde nicht hochgeladen.', '{name} was not uploaded.'],
  uploadFailedMany: ['{count} Dateien wurden nicht hochgeladen, zuerst {name}.', '{count} files were not uploaded, the first is {name}.'],
  uploadRetry: ['Erneut hochladen', 'Upload again'],
  uploadDiscard: ['Verwerfen', 'Discard'],
  uploadNotAllowed: [
    'Hochladen ist nicht erlaubt. Am Rechner in den Einstellungen „Hochladen im Browser erlauben“ einschalten und hier die Steuerung übernehmen.',
    'Uploading is not allowed. Switch on “Allow uploads from the browser” in the settings at the computer and take control here.',
  ],
  allowUpload: ['Hochladen im Browser erlauben', 'Allow uploads from the browser'],
  allowUploadHint: [
    'Ein Browser, der steuern darf, lädt Dateien von seinem Gerät in den Pool. Sie belegen Platz, bis sie aus dem Pool genommen werden.',
    'A browser that may control playback sends files from its device into the pool. They take up space until they are removed from the pool.',
  ],
  logTitle: ['Protokoll', 'Log'],
  logHint: [
    'Meldungen der App, von mpv und yt-dlp. Der Export enthält Dateinamen und Adressen der Quellen, aber keine Zugangsdaten.',
    'Reports of the app, mpv and yt-dlp. The export holds the names of files and the addresses of sources, but no credentials.',
  ],
  logSearch: ['Suchen …', 'Search …'],
  logSearchLabel: ['Im Protokoll suchen', 'Search the log'],
  logExport: ['Protokoll exportieren', 'Export log'],
  logExported: ['Gespeichert: {path}', 'Saved: {path}'],
  textFiles: ['Textdatei (*.txt)', 'Text file (*.txt)'],
  pictureLoading: ['Bild wird geladen …', 'Loading the picture …'],
  pictureUnplayable: [
    'Dieser Browser kann das Bild dieser Datei nicht zeigen. Der Ton lässt sich trotzdem koppeln.',
    'This browser cannot show the picture of this file. The sound can still be linked.',
  ],
  pictureFetching: [
    'Das Bild des Streams wird geholt. Bei langen Videos dauert das ein paar Minuten …',
    'Fetching the picture of the stream. With long videos this takes a few minutes …',
  ],
  pictureFetchFailed: [
    'Das Bild dieses Streams ließ sich nicht holen. Dafür muss am Rechner yt-dlp da und aktuell sein. Der Ton lässt sich trotzdem koppeln.',
    'The picture of this stream could not be fetched. This needs an up-to-date yt-dlp at the computer. The sound can still be linked.',
  ],
  pictureAtComputer: ['Das Bild läuft am Rechner.', 'The picture is shown at the computer.'],
  experimentalTitle: ['Experimentell', 'Experimental'],
  protectedPages: ['Kopiergeschützte Seiten (DRM) im Browser öffnen', 'Open copy-protected pages (DRM) in the browser'],
  protectedPagesHint: [
    'Seiten wie Netflix sind mit DRM geschützt und lassen andere Programme nicht an Bild und Ton. Die App umgeht diesen Schutz nicht. Mit dem Haken bietet sie an, die Seite im Browser zu öffnen, der sie abspielen darf. Dort läuft sie für sich, ohne Gleichlauf mit den Ausgaben. Nur ein Versuch und nicht empfohlen.',
    'Pages such as Netflix are protected with DRM and keep other programs away from picture and sound. The app does not get around that. With the tick it offers to open the page in the browser, which may play it. There it runs on its own, not in step with the outputs. Only an experiment and not recommended.',
  ],
  openProtected: ['Im Browser öffnen', 'Open in the browser'],
  idleLive: ['Live', 'Live'],
  idleStream: ['Stream', 'Stream'],
  idleFilm: ['Film', 'Film'],
  idleMusic: ['Musik', 'Music'],
  noPicture: ['Diese Quelle hat kein Bild.', 'This source has no picture.'],

  // Timeline
  timeline: ['Zeitleiste', 'Timeline'],
  zoomGroup: ['Zoom der Zeitleiste', 'Timeline zoom'],
  zoomOut: ['Verkleinern', 'Zoom out'],
  zoomOutLabel: ['Zeitleiste verkleinern', 'Zoom out of the timeline'],
  zoomIn: ['Vergrößern', 'Zoom in'],
  zoomInLabel: ['Zeitleiste vergrößern', 'Zoom into the timeline'],
  zoomFit: ['Alles', 'All'],
  zoomFitTitle: ['Alles zeigen', 'Show everything'],
  overviewTitle: ['Ziehen, um den sichtbaren Ausschnitt zu verschieben', 'Drag to move the part in view'],
  outputs: ['Ausgaben', 'Outputs'],
  addOutput: ['Ausgabe hinzufügen', 'Add an output'],

  // One output
  output: ['Ausgabe {number}', 'Output {number}'],
  outputName: ['Name der Ausgabe', 'Name of the output'],
  moveOutput: ['Ausgabe verschieben', 'Move the output'],
  moveOutputTitle: [
    'Ziehen, um die Ausgabe zu verschieben. Pfeiltasten: nach oben oder unten.',
    'Drag to move the output. Arrow keys: up or down.',
  ],
  removeOutput: ['Ausgabe entfernen', 'Remove the output'],
  mainTrack: ['Haupttonspur', 'Main track'],
  makeMain: ['Als Haupttonspur festlegen', 'Make this the main track'],
  clockHint: [
    'Haupttonspur: Sie gibt den Takt vor, die anderen Ausgaben richten sich nach ihr.',
    'Main track: it sets the clock, the other outputs follow it.',
  ],
  testTone: ['Testton', 'Test tone'],
  testResult: ['Testton – {result}', 'Test tone – {result}'],
  deviceWorks: ['Gerät funktioniert', 'The device works'],
  mute: ['Stumm', 'Mute'],
  track: ['Tonspur', 'Audio track'],
  trackNumber: ['Spur {number}', 'Track {number}'],
  channels: ['{count} Kanäle', '{count} channels'],
  device: ['Ausgabegerät', 'Output device'],
  noDevice: ['Kein Ton am Rechner', 'No sound on the computer'],
  systemDefault: ['Systemstandard', 'System default'],
  deviceTaken: ['{name} (vergeben)', '{name} (taken)'],
  deviceUnavailable: ['{name} (nicht verfügbar)', '{name} (not available)'],
  remoteOnly: ['Nur für Remote', 'Remote only'],
  remoteOnlyHint: [
    'Kein Ton am Rechner, nur in gekoppelten Browsern. Das Gerät bleibt gemerkt.',
    'No sound on the computer, only in linked browsers. The device is remembered.',
  ],
  linked: ['{count} gekoppelt', '{count} linked'],
  linkedHint: ['So viele Browser sind an diese Ausgabe gekoppelt.', 'This many browsers are linked to this output.'],
  refreshDevices: ['Geräte neu einlesen', 'Reload the devices'],
  start: ['Start', 'Start'],
  startAt: ['Start {value}', 'Start {value}'],
  startEarlier: ['Start 10 ms früher', 'Start 10 ms earlier'],
  startLater: ['Start 10 ms später', 'Start 10 ms later'],
  startReset: ['Start zurücksetzen', 'Reset the start'],
  more: ['Mehr', 'More'],
  removeSource: ['Quelle entfernen', 'Remove the source'],
  volume: ['Lautstärke', 'Volume'],
  drift: ['Aktuelle Abweichung: {value}', 'Current deviation: {value}'],
  clipMain: ['{name}, Haupttonspur', '{name}, main track'],
  clipStart: ['{name}, Start {value}', '{name}, start {value}'],
  clipDragHint: [
    'Ziehen, um den Start zu verschieben. Pfeiltasten: 10 ms, mit Umschalt 100 ms.',
    'Drag to move the start. Arrow keys: 10 ms, with Shift 100 ms.',
  ],

  // Transport
  playback: ['Wiedergabe', 'Playback'],
  play: ['Wiedergabe', 'Play'],
  pause: ['Pause', 'Pause'],
  stop: ['Stopp', 'Stop'],
  skipBack: ['10 Sekunden zurück', 'Back 10 seconds'],
  skipAhead: ['10 Sekunden vor', 'Ahead 10 seconds'],
  generalVolume: ['Lautstärke aller Ausgaben', 'Volume of all outputs'],
  position: ['Position', 'Position'],
  timeOf: ['{time} von {total}', '{time} of {total}'],
  timeLive: ['{time}, live', '{time}, live'],

  // Settings
  settingInfo: ['Was macht diese Einstellung?', 'What does this setting do?'],
  generalTitle: ['Allgemein', 'General'],
  mediaTitle: ['Bild und Ton', 'Picture and sound'],
  showWaveform: ['Wellenform in den Clips anzeigen', 'Show the waveform in the clips'],
  showWaveformHint: [
    'Zeigt in jedem Clip, wo es laut und leise ist. Bei einem langen Film dauert das beim ersten Mal etwa eine halbe Minute.',
    'Shows in each clip where the sound is loud and quiet. For a long film this takes about half a minute the first time.',
  ],
  languageHint: [
    'Gilt für das Fenster und die Fernbedienung im Browser.',
    'Applies to the window and to the remote control in the browser.',
  ],
  themeTitle: ['Darstellung', 'Appearance'],
  themeSystem: ['Wie das System', 'Same as the system'],
  themeLight: ['Hell', 'Light'],
  themeDark: ['Dunkel', 'Dark'],
  remoteTitle: ['Fernbedienung im Netzwerk', 'Remote control on the network'],
  remoteEnabled: ['Im lokalen Netzwerk erreichbar', 'Reachable on the local network'],
  address: ['Adresse', 'Address'],
  port: ['Port', 'Port'],
  allNetworks: ['Alle Netzwerke', 'All networks'],
  thisMachine: ['Nur dieser Rechner ({address})', 'This computer only ({address})'],
  addressMissing: ['{address} (nicht vorhanden)', '{address} (not present)'],
  reachNetwork: [
    'Diese Adresse im Browser eines anderen Geräts im selben Netzwerk öffnen.',
    'Open this address in the browser of another device on the same network.',
  ],
  remoteNoLogin: [
    'Es gibt keine Anmeldung: Wer die Adresse erreicht, kann die Wiedergabe steuern.',
    'There is no login: whoever reaches the address can control playback.',
  ],
  remoteHttps: ['Verschlüsselt (HTTPS)', 'Encrypted (HTTPS)'],
  remoteHttpsHint: [
    'Die App stellt sich das Zertifikat selbst aus. Der Browser warnt deshalb beim ersten Öffnen; einmal bestätigen.',
    'The app issues its own certificate. The browser therefore warns the first time; confirm once.',
  ],
  remoteLogin: ['Anmeldung verlangen', 'Require a login'],
  remoteLoginHint: [
    'Der Browser fragt nach Benutzername und Passwort. Gilt auch für Skripte.',
    'The browser asks for user name and password. Applies to scripts as well.',
  ],
  remoteLoginPlain: [
    'Ohne HTTPS geht das Passwort unverschlüsselt durchs Netzwerk.',
    'Without HTTPS the password crosses the network unencrypted.',
  ],
  userName: ['Benutzername', 'User name'],
  password: ['Passwort', 'Password'],
  passwordKept: ['Gespeichert', 'Saved'],
  save: ['Speichern', 'Save'],
  allowListening: ['Koppeln im Browser erlauben', 'Allow linking in the browser'],
  allowPicture: ['Bild im Browser erlauben', 'Allow the picture in the browser'],
  allowPictureHint: [
    'Der Browser zeigt das Bild des Films im Takt. Nicht bei Live-Streams und nicht bei Dateien, die der Browser nicht abspielen kann.',
    'The browser shows the film’s picture in step. Not with live streams, and not with files the browser cannot play.',
  ],
  allowListeningHint: [
    'Ein Handy oder Laptop spielt den Ton einer Ausgabe selbst ab, etwa über Kopfhörer. Nicht bei Live-Streams.',
    'A phone or laptop plays the sound of an output itself, for example on headphones. Not with live streams.',
  ],

  // Listening on the device that has the remote control open
  listenTitle: ['Dieses Gerät koppeln', 'Link this device'],
  listenToggle: ['Koppeln', 'Link'],
  linkOff: ['Nicht gekoppelt', 'Not linked'],
  linkConnecting: ['Verbindet …', 'Connecting …'],
  linkLinked: ['Gekoppelt', 'Linked'],
  linkProblem: ['Gekoppelt, aber ohne Ton', 'Linked, but without sound'],
  listenReconnecting: ['Verbindung unterbrochen. Verbinde neu …', 'Connection interrupted. Connecting again …'],
  listenOutput: ['an', 'to'],
  listenDelay: ['Verzögerung dieses Geräts', 'Delay of this device'],
  listenSink: ['Ausgang', 'Play on'],
  listenSinkDefault: ['Standard dieses Geräts', 'This device’s default'],
  listenSinkNumber: ['Ausgang {number}', 'Device {number}'],
  listenSinks: ['Ausgänge anzeigen', 'Show devices'],
  listenSinksHint: [
    'Der Browser fragt dafür nach dem Mikrofon. Aufgenommen wird nichts.',
    'The browser asks for the microphone to do this. Nothing is recorded.',
  ],
  listenSinkWhy: ['Warum lässt sich hier nichts umstellen?', 'Why can nothing be changed here?'],
  listenSinkInsecure: [
    'Über diese Adresse lässt der Browser keine Wahl des Ausgangs zu. Bitte in der App HTTPS einschalten oder den Ausgang am Gerät selbst umstellen.',
    'The browser does not allow choosing the output at this address. Please switch HTTPS on in the app, or change the output on the device itself.',
  ],
  listenSinkUnsupported: [
    'Dieser Browser kann den Ausgang nicht wählen. Bitte am Gerät selbst umstellen.',
    'This browser cannot choose the output. Please switch it on the device itself.',
  ],
  listenSinkFailed: ['Der Ausgang ließ sich nicht wählen.', 'The output could not be chosen.'],
  listenPreparing: ['Bereite den Ton vor …', 'Preparing the sound …'],
  listenStarting: ['Gleich läuft der Ton …', 'The sound is about to play …'],
  listenRunning: ['Gekoppelt. Abweichung: {drift}', 'Linked. Deviation: {drift}'],
  listenMuted: ['Gekoppelt. Die Ausgabe ist stumm geschaltet.', 'Linked. The output is muted.'],
  listenMutedHere: ['Gekoppelt. Dieses Gerät ist stumm geschaltet.', 'Linked. This device is muted.'],
  listenTestFailed: ['Auf diesem Ausgang kam kein Ton.', 'This device could not play the tone.'],
  listenDelayLess: ['Verzögerung 10 ms kleiner', 'Delay 10 ms shorter'],
  listenDelayMore: ['Verzögerung 10 ms größer', 'Delay 10 ms longer'],
  listenDelayReset: ['Verzögerung zurücksetzen', 'Reset the delay'],
  listenPaused: ['Wartet auf die Wiedergabe.', 'Waiting for playback.'],
  listenOutside: ['Diese Ausgabe hat an dieser Stelle keinen Ton.', 'This output has no sound at this point.'],
  listenNothing: ['Für diese Ausgabe ist nichts geladen.', 'Nothing is loaded for this output.'],
  listenNoStream: [
    'Diese Ausgabe spielt einen Live-Stream. Der lässt sich nicht koppeln.',
    'This output plays a live stream. Those cannot be linked.',
  ],
  listenFailed: ['Der Ton ließ sich nicht vorbereiten. Neuer Versuch läuft …', 'The sound could not be prepared. Trying again …'],
  listenBlocked: [
    'Der Browser hat den Ton angehalten. Zum Fortsetzen irgendwo auf die Seite tippen.',
    'The browser has stopped the sound. Tap anywhere on the page to go on.',
  ],
  openInBrowser: ['Im Browser öffnen', 'Open in the browser'],
  badPort: ['Der Port muss eine Zahl von 1024 bis 65535 sein.', 'The port must be a number from 1024 to 65535.'],
  certificate: ['Zertifikat', 'Certificate'],
  certificateGenerated: ['Von der App erstellt', 'Made by the app'],
  certificateFiles: ['Aus eigenen Dateien', 'From my own files'],
  certificateHint: [
    'PEM-Dateien, etwa fullchain.pem und privkey.pem von Let’s Encrypt. Ein Schlüssel mit Passwort wird nicht unterstützt.',
    'PEM files, for example fullchain.pem and privkey.pem from Let’s Encrypt. A key with a password is not supported.',
  ],
  certificateFile: ['Zertifikat', 'Certificate'],
  keyFile: ['Schlüssel', 'Key'],
  keyInCertificate: ['steht in der Zertifikatsdatei', 'is in the certificate file'],
  choose: ['Wählen …', 'Choose …'],
  pickCertificateTitle: ['Zertifikat wählen', 'Choose the certificate'],
  pickKeyTitle: ['Schlüssel wählen', 'Choose the key'],
  toolsTitle: ['Programme', 'Programs'],
  toolVersion: ['Version {version}', 'Version {version}'],
  toolVersionOwn: ['Version {version}, {file}', 'Version {version}, {file}'],
  toolMissingOwn: ['nicht gefunden: {file}', 'not found: {file}'],
  toolMissing: ['fehlt', 'missing'],
  toolLooking: ['wird geprüft …', 'checking …'],
  toolFetching: ['wird heruntergeladen …', 'downloading …'],
  toolRequired: ['erforderlich', 'required'],
  toolOptional: ['optional', 'optional'],
  toolOwn: ['Eigene Datei …', 'Own file …'],
  toolOwnHint: ['Eine Programmdatei auf diesem Rechner auswählen. Sie bleibt, wo sie ist.', 'Choose a program file on this computer. It stays where it is.'],
  toolOrigin: ['Quelle', 'Source'],
  toolOriginApp: ['Von der App geladen', 'Fetched by the app'],
  toolOriginOwn: ['Eigene Datei', 'Own file'],
  toolOriginPc: ['Vom PC', 'From this computer'],
  toolArgs: ['Weitere Argumente', 'Further arguments'],
  toolCookies: ['Cookies aus Browser', 'Cookies from browser'],
  toolCookiesNone: ['Keine', 'None'],
  toolRuntime: ['JavaScript für YouTube', 'JavaScript for YouTube'],
  toolRuntimeAny: ['Automatisch', 'Automatic'],
  toolScripts: ['YouTube-Skripte bei Bedarf von GitHub laden', 'Fetch the scripts for YouTube from GitHub if needed'],
  toolScriptsHint: [
    'yt-dlp braucht für YouTube ein JavaScript-Programm und eigene Skripte dazu. Meist ist beides da. Meldet yt-dlp „n challenge solving failed“, obwohl Deno oder Node.js installiert ist, fehlen die Skripte: Mit dem Haken lädt yt-dlp sie von seinem Projekt und führt sie aus.',
    'For YouTube yt-dlp needs a JavaScript program and scripts of its own. Usually both are there. If yt-dlp says “n challenge solving failed” although Deno or Node.js is installed, the scripts are missing: ticked, yt-dlp fetches them from its project and runs them.',
  ],
  toolNewest: ['Das ist die neueste Version.', 'This is the newest version.'],
  toolNewerBuild: ['Ein neuerer Build ({version}) ist erschienen.', 'A newer build ({version}) is out.'],
  toolNewerPackage: [
    'Version {version} ist erschienen. Aktualisiert wird über die Paketverwaltung.',
    'Version {version} is out. It is updated through the package manager.',
  ],
  download: ['Herunterladen', 'Download'],
  update: ['Aktualisieren', 'Update'],
  remove: ['Entfernen', 'Remove'],
  mpvHint: [
    'Spielt Ton und Bild; ohne mpv läuft nichts. Es kommt vom PC, unter Linux aus der Paketverwaltung, oder die App lädt es von GitHub.',
    'Plays sound and picture; nothing works without it. It comes from the computer, on Linux from the package manager, or the app fetches it from GitHub.',
  ],
  mpvMissingFetch: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Mit „Herunterladen“ holt die App es (etwa 35 MB).',
    'mpv is missing, and without it the app plays nothing. "Download" fetches it (about 35 MB).',
  ],
  mpvMissingInstall: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Bitte über die Paketverwaltung installieren, zum Beispiel „sudo apt install mpv“, „sudo dnf install mpv“ oder „sudo pacman -S mpv“, und die App neu starten.',
    'mpv is missing, and without it the app plays nothing. Please install it with your package manager, for example "sudo apt install mpv", "sudo dnf install mpv" or "sudo pacman -S mpv", and start the app again.',
  ],
  mpvMissingChoose: [
    'Hier wurde kein mpv gefunden, ohne mpv spielt die App nichts ab. Bitte eine andere Quelle wählen.',
    'No mpv was found here, and without it the app plays nothing. Please choose another source.',
  ],
  mpvMissingBanner: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Mehr dazu in den Einstellungen unter „Programme“.',
    'mpv is missing, and without it the app plays nothing. See "Programs" in the settings.',
  ],
  ytdlpHint: [
    'Nur für Videoseiten wie YouTube. Geht eine Adresse nicht mehr, hilft oft eine neuere Version.',
    'Only for video sites such as YouTube. If an address stops working, a newer version often helps.',
  ],
  ytdlpMissing: [
    'Ohne yt-dlp lassen sich Seiten von Videoportalen nicht öffnen. Dateien und direkte Streams gehen trotzdem.',
    'Without yt-dlp, pages of video sites cannot be opened. Files and direct streams still work.',
  ],
  updatesTitle: ['Update', 'Update'],
  appVersion: ['Version {version}', 'Version {version}'],
  checkUpdates: ['Beim Start nach einer neuen Version suchen', 'Look for a new version at the start'],
  checkUpdatesHint: [
    'Fragt bei GitHub nach, auch für mpv und yt-dlp. Installiert wird erst auf Knopfdruck.',
    'Asks GitHub, for mpv and yt-dlp as well. Nothing is installed until you press the button.',
  ],
  previewUpdates: ['Auch Vorabversionen anbieten', 'Offer previews too'],
  previewUpdatesHint: [
    'Vorabversionen (Snapshots, Beta) bringen Neues früher, sind aber nicht fertig getestet.',
    'Previews (snapshots, beta) bring new things earlier, but are not fully tested.',
  ],
  checkNow: ['Jetzt suchen', 'Look now'],
  openProject: ['Projekt auf GitHub', 'Project on GitHub'],
  updateNotLooked: ['Noch nicht nach einer neuen Version gesucht.', 'Not looked for a new version yet.'],
  updateLooking: ['Suche …', 'Looking …'],
  updateNone: ['Version {version} ist die neueste.', 'Version {version} is the newest.'],
  updateThere: ['Version {version} ist erschienen.', 'Version {version} is out.'],
  updateTherePreview: ['Vorabversion {version} ist erschienen.', 'Preview {version} is out.'],
  updateInstall: ['Installieren und neu starten', 'Install and restart'],
  updateLoading: ['Version {version} wird geladen: {percent} %', 'Downloading version {version}: {percent} %'],
  updateInstalling: ['Version {version} wird installiert …', 'Installing version {version} …'],
  updateOpen: ['Zur Download-Seite', 'To the download page'],
  closeNotice: ['Hinweis schließen', 'Close the notice'],
  aboutTitle: ['Über', 'About'],
  aboutText: [
    'Spielt mehrere Tonspuren gleichzeitig, jede auf einem eigenen Ausgabegerät.',
    'Plays several audio tracks at once, each on its own output device.',
  ],

  // Dialogs
  cancel: ['Abbrechen', 'Cancel'],
  browseOne: ['Datei auf dem Rechner wählen', 'Choose a file on the computer'],
  browseMany: ['Dateien auf dem Rechner wählen', 'Choose files on the computer'],
  noneChosen: ['Keine ausgewählt', 'None selected'],
  chosenCount: ['{count} ausgewählt', '{count} selected'],
  folder: ['Ordner {name}', 'Folder {name}'],
  parentFolder: ['Übergeordneter Ordner', 'Parent folder'],
  emptyFolder: ['Dieser Ordner enthält keine passenden Dateien.', 'This folder has no matching files.'],
  streamHint: [
    'Eine Adresse: alle Ausgaben spielen denselben Stream, jede mit ihrer Tonspur. Mehrere Zeilen: eine Adresse je Ausgabe.',
    'One address: all outputs play the same stream, each with its own audio track. Several lines: one address per output.',
  ],
  streamDrm: ['Kopiergeschützte Streams (DRM) lassen sich nicht abspielen.', 'Copy-protected streams (DRM) cannot be played.'],
  notAnAddress: ['Das ist keine Stream-Adresse.', 'This is not a stream address.'],
  lineError: ['Zeile {line}: {text}', 'Line {line}: {text}'],
  enterAddress: ['Bitte eine Adresse eintragen.', 'Please enter an address.'],
  saveDialogTitle: ['Ausgaben speichern', 'Save outputs'],
  saveDefaultName: ['Ausgaben.srproj', 'Outputs.srproj'],
  loadDialogTitle: ['Ausgaben laden', 'Load outputs'],
  mediaFiles: ['Film und Audio', 'Film and audio'],
  allFiles: ['Alle Dateien', 'All files'],

  // Errors made up here; those of the backend come translated.
  connectionLost: ['Keine Verbindung', 'No connection'],
  connectionInPicture: ['Unterbrochene Verbindung im Bild anzeigen', 'Show a lost connection in the picture'],
  connectionInPictureHint: [
    'Zeigt den Hinweis auch oben links im Bild, im Vollbild und im eigenen Bildfenster. Oben links auf der Seite steht er immer. Gilt nur für diesen Browser.',
    'Shows the notice at the top left of the picture too, in full screen and in the picture\'s own window. At the top left of the page it always shows. Applies to this browser only.',
  ],
  connectionLostSince: ['seit {time}', 'for {time}'],
  noConnection: ['Keine Verbindung zur Anwendung.', 'No connection to the application.'],
  httpError: ['Die Anwendung meldet einen Fehler (HTTP {status}).', 'The application reports an error (HTTP {status}).'],
  noPicker: ['Die Dateiauswahl ist nicht verfügbar.', 'The file picker is not available.'],
} as const satisfies Record<string, readonly [string, string]>;

export type TextKey = keyof typeof TEXTS;

let language: Language = 'de';

export function getLanguage(): Language {
  return language;
}

export function isLanguage(value: unknown): value is Language {
  return value === 'de' || value === 'en';
}

/** Switches the language of every text asked for from now on. */
export function setLanguage(next: Language): void {
  language = next;
}

/** The locale for numbers, names of languages and the like. */
export function locale(): string {
  return language === 'de' ? 'de-DE' : 'en-GB';
}

/** "," in German, "." in English. */
export function decimalSeparator(): string {
  return language === 'de' ? ',' : '.';
}

/** The text in the language in use, with `{name}` replaced from `values`. */
export function t(key: TextKey, values?: Record<string, string | number>): string {
  const text: string = TEXTS[key][language === 'de' ? 0 : 1];
  if (values === undefined) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in values ? String(values[name]) : whole));
}

/**
 * A command that fails rejects with its message in every language
 * (`{ de, en }`); Tauri itself rejects with a plain string.
 */
export function commandError(error: unknown, language: Language): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  if (typeof error === 'object' && error !== null) {
    const messages = error as Record<string, unknown>;
    const message = messages[language] ?? messages.de;
    if (typeof message === 'string') return message;
  }
  return String(error);
}

function isTextKey(key: string | null): key is TextKey {
  return key !== null && Object.prototype.hasOwnProperty.call(TEXTS, key);
}

/** What `data-i18n…` attributes there are, and what each one sets. */
const TARGETS: ReadonlyArray<readonly [attribute: string, apply: (el: Element, text: string) => void]> = [
  ['data-i18n', (el, text) => void (el.textContent = text)],
  ['data-i18n-title', (el, text) => el.setAttribute('title', text)],
  ['data-i18n-label', (el, text) => el.setAttribute('aria-label', text)],
  ['data-i18n-placeholder', (el, text) => el.setAttribute('placeholder', text)],
];

/**
 * Puts the texts of the language in use into the page. An element names its
 * text with `data-i18n` (its content), `data-i18n-title` (its tooltip),
 * `data-i18n-label` (its `aria-label`) and `data-i18n-placeholder`.
 */
export function translatePage(root: ParentNode): void {
  for (const [attribute, apply] of TARGETS) {
    for (const el of root.querySelectorAll(`[${attribute}]`)) {
      const key = el.getAttribute(attribute);
      if (isTextKey(key)) apply(el, t(key));
    }
  }
}
