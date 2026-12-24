use serde::{Serialize, Serializer};

/// Everything that can go wrong between the UI and mpv. The messages are shown
/// to the user as they are, hence German.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(
        "Der Player mpv wurde nicht gefunden. Bitte mpv installieren (Linux: Paket „mpv“; Windows: mpv.exe neben die Anwendung legen)."
    )]
    MpvNotFound,
    #[error("mpv konnte nicht gestartet werden: {0}")]
    Spawn(std::io::Error),
    #[error("Die Verbindung zu mpv ist abgebrochen: {0}")]
    Ipc(#[from] std::io::Error),
    #[error("mpv meldet einen Fehler: {0}")]
    Mpv(String),
    #[error("Unerwartete Antwort von mpv: {0}")]
    Protocol(String),
    #[error("Die Datei lässt sich nicht abspielen: {0}")]
    Unreadable(String),
    #[error("Die Datei enthält keine Tonspur: {0}")]
    NoAudio(String),
    #[error(
        "Der Stream lässt sich nicht abspielen: {0}. Er ist nicht erreichbar, kein Audio- oder Videostream oder kopiergeschützt."
    )]
    StreamFailed(String),
    #[error("Das ist weder eine Datei noch eine Stream-Adresse.")]
    BadSource,
    #[error(
        "Adressen mit „{0}://“ werden nicht geöffnet. Möglich sind http, https, rtsp, rtmp, srt, udp, rtp und mms."
    )]
    UnsupportedStream(String),
    #[error("Für die Haupttonspur ist noch nichts geladen.")]
    NothingLoaded,
    #[error("Unbekannte Ausgabe: {0}")]
    BadSlot(usize),
    #[error("Das Ausgabegerät lässt sich nicht öffnen: {0}")]
    DeviceUnavailable(String),
    #[error("Die Haupttonspur gibt den Takt vor und hat keinen Versatz.")]
    MasterOffset,
    #[error("Mehr als {0} Ausgaben sind nicht möglich.")]
    TooManySlots(usize),
    #[error(
        "Diese Ausgabe kann nicht entfernt werden: Die Haupttonspur und mindestens zwei Ausgaben bleiben bestehen."
    )]
    SlotRequired,
    #[error("Der Ordner lässt sich nicht lesen: {0}")]
    Folder(String),
    #[error("Das ist keine Datei mit gespeicherten Ausgaben: {0}")]
    SetupUnreadable(String),
    #[error("Die Datei stammt von einer neueren Version der App.")]
    SetupTooNew,
    #[error("„{0}“ ist keine IP-Adresse.")]
    BadAddress(String),
    #[error("Port {0} geht nicht. Möglich sind 1024 bis 65535.")]
    BadPort(u32),
    #[error("Die Adresse lässt sich nicht im Browser öffnen: {0}")]
    OpenFailed(String),
    #[error("Interner Fehler: {0}")]
    Internal(String),
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
