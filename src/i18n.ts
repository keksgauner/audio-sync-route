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
  openFilm: ['Film öffnen', 'Open film'],
  openFilmHint: [
    'Eine Datei mit mehreren Tonspuren. Jede Ausgabe bekommt eine andere Sprache.',
    'One file with several audio tracks. Each output gets a different language.',
  ],
  openFiles: ['Einzelne Dateien', 'Separate files'],
  openFilesHint: [
    'Mehrere Audiodateien, eine je Ausgabe. Eine einzelne kommt in eine freie Ausgabe.',
    'Several audio files, one per output. A single one goes to a free output.',
  ],
  noFreeOutput: [
    'Alle {max} Ausgaben sind belegt. Bitte erst eine Quelle entfernen.',
    'All {max} outputs are in use. Please remove a source first.',
  ],
  openStream: ['Stream öffnen', 'Open stream'],
  openStreamHint: ['Eine Adresse aus dem Netzwerk oder Internet.', 'An address from the network or the internet.'],
  openReplaces: [
    'Ersetzt, was in den Ausgaben geladen ist. Für eine einzelne Ausgabe: „Mehr“ an der Ausgabe.',
    'Replaces what is loaded in the outputs. For one output alone: “More” at that output.',
  ],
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
  attachPicture: ['Bild wieder hier zeigen', 'Show the picture here again'],
  pictureElsewhere: [
    'Das Bild läuft in einem eigenen Fenster. Vollbild: Doppelklick oder F, zurück mit Esc. Die Bedienung erscheint, wenn sich die Maus bewegt.',
    'The picture is in a window of its own. Full screen: double-click or F, back with Esc. The controls appear when the mouse moves.',
  ],
  pictureElsewhereBrowser: [
    'Das Bild läuft in einem eigenen Browserfenster. Vollbild: Doppelklick oder F, zurück mit Esc.',
    'The picture is in a browser window of its own. Full screen: double-click or F, back with Esc.',
  ],
  pictureWindowBlocked: [
    'Der Browser hat das Fenster blockiert. Erlaube Pop-ups für diese Seite und versuche es noch einmal.',
    'The browser blocked the window. Allow pop-ups for this page and try again.',
  ],
  hidePicture: ['Bild auf diesem Gerät ausblenden', 'Hide the picture on this device'],
  unhidePicture: ['Bild auf diesem Gerät einblenden', 'Show the picture on this device'],
  pictureWindow: ['Bildfenster {n}', 'Picture window {n}'],
  closePictureWindow: ['Bildfenster {n} schließen', 'Close picture window {n}'],
  mainPictureBack: ['Bild wieder in die App holen', 'Bring the picture back into the app'],
  addPicture: ['Weiteres Bildfenster', 'Another picture window'],
  addPictureHint: [
    'Öffnet das Bild in einem weiteren Fenster, zum Beispiel für einen zweiten Beamer. Vollbild: Doppelklick oder F.',
    'Opens the picture in one more window, for example for a second projector. Full screen: double-click or F.',
  ],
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
    'Ein Browser sieht und hört zuerst nur zu und steuert erst nach „Steuerung übernehmen“. Ohne diesen Haken steuert nur noch der Rechner; das gilt auch für Skripte an der REST-Schnittstelle. Der Rechner kann immer steuern.',
    'A browser only watches and listens at first and controls playback after “Take control”. Without this tick only the computer controls playback; that goes for scripts on the REST interface as well. The computer can always control it.',
  ],
  speed: ['Geschwindigkeit', 'Speed'],
  fullScreen: ['Vollbild', 'Full screen'],
  quality: ['Auflösung des Bildes', 'Resolution of the picture'],
  qualityBest: ['Beste', 'Best'],
  qualityBestOf: ['Beste ({height}p)', 'Best ({height}p)'],
  qualityUpTo: ['Höchstens {height}p', 'At most {height}p'],
  qualityChanging: ['Auflösung wird gewechselt …', 'Changing the resolution …'],
  maxHeight: ['Videos aus dem Netz', 'Videos from the web'],
  maxHeightHint: [
    'So fein ist das Bild von Videoseiten wie YouTube, wenn es das Video so gibt. Im Player lässt sich die Auflösung auch während der Wiedergabe wechseln. Mehr als 1080p braucht viel Platz auf der Platte, eine schnelle Leitung und einen schnellen Rechner; manche Browser zeigen solche Bilder nicht. Dateien, direkte Streams und Livestreams spielen immer in ihrer eigenen Auflösung.',
    'How fine the picture of video sites such as YouTube is, if the video offers it. In the player the resolution can also be changed during playback. More than 1080p takes a lot of disk space, a fast connection and a fast computer; some browsers do not show such pictures. Files, direct streams and live streams always play in their own resolution.',
  ],
  poolTitle: ['Pool', 'Pool'],
  poolEmpty: [
    'Hier sammeln sich Dateien und Adressen. Hinzufügen oder ins Fenster ziehen, dann eine Tonspur auf eine Ausgabe ziehen.',
    'Files and addresses gather here. Add them or drag them into the window, then drag an audio track onto an output.',
  ],
  poolAddFiles: ['Dateien hinzufügen', 'Add files'],
  poolAddStreams: ['Adressen hinzufügen', 'Add addresses'],
  poolUpload: ['Von diesem Gerät hochladen', 'Upload from this device'],
  poolStreamHint: ['Eine Adresse je Zeile. Alle kommen in den Pool.', 'One address per line. All of them go into the pool.'],
  poolDragHint: ['Auf eine Ausgabe ziehen', 'Drag onto an output'],
  poolRemove: ['Aus dem Pool nehmen', 'Remove from the pool'],
  poolRemoveUploaded: ['Aus dem Pool nehmen. Die hochgeladene Datei wird gelöscht.', 'Remove from the pool. The uploaded file is deleted.'],
  poolRemoveName: ['{name} aus dem Pool nehmen', 'Remove {name} from the pool'],
  poolInUse: ['Wird noch von einer Ausgabe gespielt', 'Still played by an output'],
  poolChoose: ['Aus dem Pool wählen …', 'Choose from the pool …'],
  uploading: ['{name} wird hochgeladen: {percent} %', 'Uploading {name}: {percent} %'],
  uploadCancelled: ['Das Hochladen wurde abgebrochen.', 'Uploading was cancelled.'],
  uploadNotAllowed: [
    'Hochladen ist nicht erlaubt. Am Rechner in den Einstellungen „Hochladen im Browser erlauben“ einschalten und hier die Steuerung übernehmen.',
    'Uploading is not allowed. Switch on “Allow uploads from the browser” in the settings at the computer and take control here.',
  ],
  allowUpload: ['Hochladen im Browser erlauben', 'Allow uploads from the browser'],
  allowUploadHint: [
    'Ein Browser, der steuern darf, kann dann Audio- und Videodateien von seinem Gerät in den Pool laden. Sie liegen im Datenordner der App, bis sie aus dem Pool genommen werden, und brauchen dort Platz.',
    'A browser that may control playback can then send audio and video files from its device into the pool. They are kept in the app’s data folder until they are removed from the pool, and take up space there.',
  ],
  logTitle: ['Protokoll', 'Log'],
  logHint: [
    'Was die App, mpv und yt-dlp melden. Der Export ist eine Textdatei, auch mit den letzten Sitzungen. Zugangsdaten in Adressen und der Name des Benutzerordners werden vorher entfernt; Dateinamen und Adressen der Quellen stehen darin.',
    'What the app, mpv and yt-dlp report. The export is a text file and includes earlier sessions. Credentials in addresses and the name of the user’s folder are removed first; names of files and addresses of sources remain.',
  ],
  logProblems: ['Nur Warnungen und Fehler', 'Only warnings and errors'],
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
  chooseFile: ['Datei wählen', 'Choose a file'],
  streamAddress: ['Stream-Adresse', 'Stream address'],
  streamAddressFor: ['Stream-Adresse für {name}', 'Stream address for {name}'],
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
  pictureTitle: ['Bild', 'Picture'],
  showVideo: ['Bild des Films immer anzeigen', 'Always show the film’s picture'],
  showVideoHint: [
    'Das Feld für das Bild steht über den Ausgaben, auch bevor etwas geladen ist.',
    'The picture area sits above the outputs, even before anything is loaded.',
  ],
  waveformTitle: ['Wellenform', 'Waveform'],
  showWaveform: ['Wellenform in den Clips anzeigen', 'Show the waveform in the clips'],
  showWaveformHint: [
    'Zeigt in jedem Clip, wo es laut und leise ist. Das hilft beim Ausrichten. Bei einem langen Film dauert die Berechnung beim ersten Mal etwa eine halbe Minute.',
    'Shows in each clip where the sound is loud and where it is quiet. That helps to line the tracks up. For a long film, working it out takes about half a minute the first time.',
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
    'Die App stellt sich das Zertifikat selbst aus. Jeder Browser warnt deshalb beim ersten Öffnen; die Warnung einmal bestätigen. Mit HTTPS lässt sich im Browser auch der Ausgang wählen, wenn er das kann.',
    'The app issues its own certificate. Every browser therefore warns the first time; confirm the warning once. With HTTPS the browser can also choose the output, if it is able to.',
  ],
  remoteLogin: ['Anmeldung verlangen', 'Require a login'],
  remoteLoginHint: [
    'Der Browser fragt nach Benutzername und Passwort, bevor er etwas zeigt. Gilt auch für Skripte an der REST-Schnittstelle.',
    'The browser asks for user name and password before it shows anything. Applies to scripts on the REST interface as well.',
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
    'Die Fernbedienung im Browser zeigt dann das Bild des Films und hält es im Takt. Wer die Adresse erreicht, kann den Film sehen. Geht mit Dateien, die der Browser abspielen kann (meist mp4, webm und viele mkv), und mit Streams und Videoseiten, die ein Ende haben. Das Bild direkter Streams holt die App vorher mit yt-dlp.',
    'The remote control in the browser then shows the film\'s picture and keeps it in step. Whoever reaches the address can watch the film. Works with files the browser can play (mostly mp4, webm and many mkv), and with streams and video pages that have an end. The app fetches the picture of direct streams first, with yt-dlp.',
  ],
  allowListeningHint: [
    'Ein Handy oder Laptop an der Fernbedienung kann sich dann an eine Ausgabe koppeln und ihren Ton selbst abspielen, zum Beispiel über Kopfhörer. Wer die Adresse erreicht, kann mithören. Geht mit Dateien und Streams, nicht mit Live-Streams.',
    'A phone or laptop on the remote control can then link to an output and play its sound itself, for example on headphones. Whoever reaches the address can listen. Works with files and streams, not with live streams.',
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
  ],  openInBrowser: ['Im Browser öffnen', 'Open in the browser'],
  badPort: ['Der Port muss eine Zahl von 1024 bis 65535 sein.', 'The port must be a number from 1024 to 65535.'],
  certificate: ['Zertifikat', 'Certificate'],
  certificateGenerated: ['Von der App erstellt', 'Made by the app'],
  certificateFiles: ['Aus eigenen Dateien', 'From my own files'],
  certificateHint: [
    'Eigene Dateien im PEM-Format, zum Beispiel von einer eigenen Zertifizierungsstelle oder von Let’s Encrypt (fullchain.pem und privkey.pem). Die Zertifikatsdatei darf die ganze Kette enthalten. Steht der Schlüssel in derselben Datei, bleibt das zweite Feld leer. Ein Schlüssel mit Passwort wird nicht unterstützt.',
    'Your own files in PEM format, for example from a certificate authority of your own or from Let’s Encrypt (fullchain.pem and privkey.pem). The certificate file may hold the whole chain. If the key is in the same file, leave the second field empty. A key with a password is not supported.',
  ],
  certificateFile: ['Zertifikat', 'Certificate'],
  keyFile: ['Schlüssel', 'Key'],
  keyInCertificate: ['steht in der Zertifikatsdatei', 'is in the certificate file'],
  choose: ['Wählen …', 'Choose …'],
  pickCertificateTitle: ['Zertifikat wählen', 'Choose the certificate'],
  pickKeyTitle: ['Schlüssel wählen', 'Choose the key'],
  toolsTitle: ['Programme', 'Programs'],
  toolVersion: ['Version {version}', 'Version {version}'],
  toolVersionFetched: ['Version {version}, von der App geladen', 'Version {version}, fetched by the app'],
  toolMissing: ['fehlt', 'missing'],
  toolLooking: ['wird geprüft …', 'checking …'],
  toolFetching: ['wird heruntergeladen …', 'downloading …'],
  download: ['Herunterladen', 'Download'],
  update: ['Aktualisieren', 'Update'],
  remove: ['Entfernen', 'Remove'],
  mpvHint: [
    'mpv spielt Ton und Bild; ohne mpv läuft nichts. Unter Linux kommt es aus der Paketverwaltung, die Pakete der App verlangen es von selbst. Unter Windows lädt die App es auf Knopfdruck von github.com/shinchiro/mpv-winbuild-cmake in ihren Datenordner.',
    'mpv plays sound and picture; nothing works without it. On Linux it comes from the package manager, and the app’s packages ask for it by themselves. On Windows the app fetches it at the press of a button from github.com/shinchiro/mpv-winbuild-cmake into its data folder.',
  ],
  mpvMissingFetch: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Mit „Herunterladen“ holt die App es (etwa 35 MB).',
    'mpv is missing, and without it the app plays nothing. "Download" fetches it (about 35 MB).',
  ],
  mpvMissingInstall: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Bitte über die Paketverwaltung installieren, zum Beispiel „sudo apt install mpv“, „sudo dnf install mpv“ oder „sudo pacman -S mpv“, und die App neu starten.',
    'mpv is missing, and without it the app plays nothing. Please install it with your package manager, for example "sudo apt install mpv", "sudo dnf install mpv" or "sudo pacman -S mpv", and start the app again.',
  ],
  mpvMissingBanner: [
    'mpv fehlt, ohne mpv spielt die App nichts ab. Mehr dazu in den Einstellungen unter „Programme“.',
    'mpv is missing, and without it the app plays nothing. See "Programs" in the settings.',
  ],
  ytdlpHint: [
    'Nur nötig für Seiten von Videoportalen wie YouTube. Die Portale ändern sich oft; hilft eine Adresse nicht mehr, yt-dlp aktualisieren. Die App lädt die neueste Fassung von github.com/yt-dlp/yt-dlp in ihren Datenordner; sie gilt dann vor einer anderen, die installiert ist.',
    'Only needed for pages of video sites such as YouTube. The sites change often; if an address stops working, update yt-dlp. The app fetches the newest one from github.com/yt-dlp/yt-dlp into its data folder; it is then used before any other that is installed.',
  ],
  ytdlpMissing: [
    'Ohne yt-dlp lassen sich Seiten von Videoportalen nicht öffnen. Dateien und direkte Streams gehen trotzdem.',
    'Without yt-dlp, pages of video sites cannot be opened. Files and direct streams still work.',
  ],
  updatesTitle: ['Update', 'Update'],
  appVersion: ['Version {version}', 'Version {version}'],
  checkUpdates: ['Beim Start nach einer neuen Version suchen', 'Look for a new version at the start'],
  checkUpdatesHint: [
    'Die App fragt bei GitHub nach der neuesten Version und zeigt einen Hinweis, wenn es eine gibt. Installiert wird erst auf Knopfdruck. Die App startet danach neu; was geladen ist, vorher speichern.',
    'The app asks GitHub for the newest version and shows a notice if there is one. It is only installed when you press the button. The app then restarts; save what is loaded first.',
  ],
  previewUpdates: ['Auch Vorabversionen anbieten', 'Offer previews too'],
  previewUpdatesHint: [
    'Vorabversionen (Beta) bringen Neues früher, sind aber noch nicht fertig getestet. Schaltest du das wieder aus, bleibt die installierte Version, bis eine neuere fertige erscheint.',
    'Previews (beta) bring new things earlier, but are not fully tested yet. If you switch this off again, the installed version stays until a newer finished one is out.',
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
  saveDefaultName: ['Ausgaben.asproj', 'Outputs.asproj'],
  loadDialogTitle: ['Ausgaben laden', 'Load outputs'],
  mediaFiles: ['Film und Audio', 'Film and audio'],
  allFiles: ['Alle Dateien', 'All files'],

  // Errors made up here; those of the backend come translated.
  connectionLost: ['Keine Verbindung', 'No connection'],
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
];

/**
 * Puts the texts of the language in use into the page. An element names its
 * text with `data-i18n` (its content), `data-i18n-title` (its tooltip) and
 * `data-i18n-label` (its `aria-label`).
 */
export function translatePage(root: ParentNode): void {
  for (const [attribute, apply] of TARGETS) {
    for (const el of root.querySelectorAll(`[${attribute}]`)) {
      const key = el.getAttribute(attribute);
      if (isTextKey(key)) apply(el, t(key));
    }
  }
}
