use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

use crate::lang::Lang;

/// Everything that can go wrong between the UI and mpv. The messages are shown
/// to the user as they are. `Display` gives the German one, `message` the one
/// of a language.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(
        "Der Player mpv wurde nicht gefunden. Linux: bitte das Paket „mpv“ installieren. Windows: in den Einstellungen unter „Programme“ herunterladen."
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
    #[error("Der Stream ist abgebrochen oder vorzeitig zu Ende: {0}")]
    StreamBroke(String),
    #[error("Das Video ließ sich nicht laden. Die Seite oder yt-dlp meldet: {0}")]
    SiteFailed(String),
    #[error(
        "Die Seite gibt das Video nicht her. Oft hilft eines davon: yt-dlp aktualisieren, in den Einstellungen bei yt-dlp die Cookies eines Browsers wählen, oder Deno installieren (deno.com), das yt-dlp für YouTube braucht. yt-dlp meldet: {0}"
    )]
    SiteRefused(String),
    #[error(
        "YouTube verlangt JavaScript, das yt-dlp auf diesem Rechner nicht ausführen kann. Deno (deno.com) oder Node.js installieren; hilft das nicht, in den Einstellungen unter „Programme“ das Laden der YouTube-Skripte einschalten. yt-dlp meldet: {0}"
    )]
    NeedsJavaScript(String),
    // The address stands at the end: the web UI offers to open it from there.
    #[error(
        "Dieser Inhalt ist kopiergeschützt (DRM). Die App kann ihn nicht abspielen, ein Browser oder die App des Anbieters schon: {0}"
    )]
    Protected(String),
    #[error("Das Öffnen wurde abgebrochen.")]
    Cancelled,
    #[error("Dieser Eintrag im Pool ist nicht mehr da oder noch nicht bereit.")]
    BadPoolItem,
    #[error("Dieser Eintrag wird noch von einer Ausgabe gespielt.")]
    PoolItemInUse,
    #[error("Mehr als {0} Einträge passen nicht in den Pool.")]
    PoolFull(usize),
    #[error("Das ist keine Audio- oder Videodatei: {0}")]
    BadUpload(String),
    #[error("Die Datei ließ sich nicht hochladen: {0}")]
    UploadFailed(String),
    #[error("Das ist weder eine Datei noch eine Stream-Adresse.")]
    BadSource,
    #[error(
        "Adressen mit „{0}://“ werden nicht geöffnet. Möglich sind http, https, rtsp, rtmp, srt, udp, rtp und mms."
    )]
    UnsupportedStream(String),
    #[error("Tonspur {0} gibt es in dieser Quelle nicht.")]
    BadTrack(i64),
    #[error("Das Ende muss nach dem Anfang liegen.")]
    BadClip,
    #[error("Was kein Ende hat, kann nicht in die Warteschlange.")]
    NoEnd,
    #[error("Diese Datei ist nicht das Programm: sie nennt keine Version.")]
    NotTheProgram,
    #[error("mpv läuft noch. Erst „Zurücksetzen“ wählen, dann lässt es sich entfernen.")]
    ProgramInUse,
    #[error("Dieses Gerät spielt schon Ausgabe {0}. Jedes Gerät gehört zu einer Ausgabe.")]
    DeviceTaken(usize),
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
    #[error("Mehr als {0} weitere Bildfenster sind nicht möglich.")]
    TooManyPictures(usize),
    #[error("Für ein weiteres Bildfenster muss die Haupttonspur eine Datei mit Bild spielen.")]
    NoPicture,
    #[error("Dieses Bildfenster gibt es nicht mehr.")]
    BadPicture,
    #[error("Das Herunterladen ist fehlgeschlagen: {0}")]
    Download(String),
    #[error("Die heruntergeladene Datei ist beschädigt. Bitte noch einmal versuchen.")]
    BadDownload,
    #[error("Die neue Version ließ sich nicht installieren: {0}")]
    UpdateFailed(String),
    #[error("Es gibt keine neuere Version.")]
    NoUpdate,
    #[error("Für dieses System gibt es kein fertiges yt-dlp zum Herunterladen.")]
    NoDownload,
    #[error("Diese Ausgabe kann nicht entfernt werden: Die Haupttonspur bleibt bestehen.")]
    SlotRequired,
    #[error("Der Ordner lässt sich nicht lesen: {0}")]
    Folder(String),
    #[error("Das ist keine Datei mit gespeicherten Ausgaben: {0}")]
    SetupUnreadable(String),
    #[error("Die Datei stammt von einer neueren Version der App.")]
    SetupTooNew,
    #[error("Die Datei wurde nicht gespeichert: {0}")]
    SaveFailed(String),
    #[error("Die Einstellung wurde nicht gespeichert: {0}")]
    SettingsNotSaved(String),
    #[error("„{0}“ ist keine IP-Adresse.")]
    BadAddress(String),
    #[error(
        "Bitte einen Benutzernamen ohne Doppelpunkt und ein Passwort eintragen, höchstens 256 Zeichen."
    )]
    BadLogin,
    #[error("Port {0} geht nicht. Möglich sind 1024 bis 65535.")]
    BadPort(u32),
    #[error("Die Adresse lässt sich nicht im Browser öffnen: {0}")]
    OpenFailed(String),
    #[error("Interner Fehler: {0}")]
    Internal(String),
}

impl AppError {
    /// The message in a language.
    pub fn message(&self, lang: Lang) -> String {
        match lang {
            Lang::De => self.to_string(),
            Lang::En => self.english(),
        }
    }

    fn english(&self) -> String {
        match self {
            Self::MpvNotFound => "The player mpv was not found. Linux: please install the package “mpv”. Windows: download it in the settings under “Programs”.".to_string(),
            Self::Spawn(error) => format!("mpv could not be started: {error}"),
            Self::Ipc(error) => format!("The connection to mpv was lost: {error}"),
            Self::Mpv(text) => format!("mpv reports an error: {text}"),
            Self::Protocol(text) => format!("Unexpected answer from mpv: {text}"),
            Self::Unreadable(name) => format!("The file cannot be played: {name}"),
            Self::NoAudio(name) => format!("The file has no audio track: {name}"),
            Self::StreamFailed(name) => format!(
                "The stream cannot be played: {name}. It cannot be reached, is not an audio or video stream, or is copy-protected."
            ),
            Self::StreamBroke(name) => format!("The stream broke off or ended early: {name}"),
            Self::SiteFailed(why) => {
                format!("The video could not be fetched. The site or yt-dlp says: {why}")
            }
            Self::NeedsJavaScript(why) => format!(
                "YouTube asks for JavaScript, which yt-dlp cannot run on this computer. Install Deno (deno.com) or Node.js; if that does not help, let yt-dlp fetch its scripts for YouTube in the settings under \"Programs\". yt-dlp says: {why}"
            ),
            Self::SiteRefused(why) => format!(
                "The site does not hand out the video. One of these often helps: update yt-dlp, choose a browser's cookies for yt-dlp in the settings, or install Deno (deno.com), which yt-dlp needs for YouTube. yt-dlp says: {why}"
            ),
            Self::Protected(url) => format!(
                "This is copy-protected (DRM). The app cannot play it, but a browser or the service's own app can: {url}"
            ),
            Self::Cancelled => "Opening was cancelled.".to_string(),
            Self::BadPoolItem => {
                "This entry of the pool is no longer there or not ready yet.".to_string()
            }
            Self::PoolItemInUse => "An output still plays this entry.".to_string(),
            Self::PoolFull(max) => format!("The pool holds {max} entries at most."),
            Self::BadUpload(name) => format!("This is not an audio or video file: {name}"),
            Self::UploadFailed(why) => format!("The file could not be uploaded: {why}"),
            Self::BadSource => "This is neither a file nor a stream address.".to_string(),
            Self::UnsupportedStream(scheme) => format!(
                "Addresses with “{scheme}://” are not opened. Possible are http, https, rtsp, rtmp, srt, udp, rtp and mms."
            ),
            Self::BadTrack(track) => format!("This source has no audio track {track}."),
            Self::BadClip => "The end must come after the start.".to_string(),
            Self::NoEnd => "What has no end cannot be queued.".to_string(),
            Self::NotTheProgram => {
                "This file is not the program: it does not tell a version.".to_string()
            }
            Self::ProgramInUse => {
                "mpv is still running. Choose \"Reset\" first, then it can be removed.".to_string()
            }
            Self::DeviceTaken(output) => format!(
                "This device already plays output {output}. Each device belongs to one output."
            ),
            Self::BadLogin => {
                "Please enter a user name without a colon and a password, 256 characters at most."
                    .to_string()
            }
            Self::NothingLoaded => "Nothing is loaded for the main track yet.".to_string(),
            Self::BadSlot(slot) => format!("Unknown output: {slot}"),
            Self::DeviceUnavailable(device) => {
                format!("The output device cannot be opened: {device}")
            }
            Self::MasterOffset => {
                "The main track sets the clock and has no offset.".to_string()
            }
            Self::TooManySlots(max) => format!("More than {max} outputs are not possible."),
            Self::TooManyPictures(max) => {
                format!("More than {max} further picture windows are not possible.")
            }
            Self::NoPicture => {
                "A further picture window needs the main track to play a file with a picture."
                    .to_string()
            }
            Self::BadPicture => "This picture window is no longer there.".to_string(),
            Self::Download(why) => format!("The download failed: {why}"),
            Self::BadDownload => {
                "The downloaded file is damaged. Please try again.".to_string()
            }
            Self::UpdateFailed(why) => format!("The new version could not be installed: {why}"),
            Self::NoUpdate => "There is no newer version.".to_string(),
            Self::NoDownload => {
                "There is no ready-made yt-dlp to download for this system.".to_string()
            }
            Self::SlotRequired => "This output cannot be removed: the main track stays.".to_string(),
            Self::Folder(path) => format!("The folder cannot be read: {path}"),
            Self::SetupUnreadable(path) => {
                format!("This is not a file with saved outputs: {path}")
            }
            Self::SetupTooNew => "The file was written by a newer version of the app.".to_string(),
            Self::SaveFailed(error) => format!("The file was not saved: {error}"),
            Self::SettingsNotSaved(error) => format!("The setting was not saved: {error}"),
            Self::BadAddress(text) => format!("“{text}” is not an IP address."),
            Self::BadPort(port) => {
                format!("Port {port} cannot be used. Possible are 1024 to 65535.")
            }
            Self::OpenFailed(error) => {
                format!("The address cannot be opened in the browser: {error}")
            }
            Self::Internal(text) => format!("Internal error: {text}"),
        }
    }
}

/// A command that fails hands the window the message in every language; the
/// window shows the one of its own. So no command needs to know the language.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut messages = serializer.serialize_struct("AppError", 2)?;
        messages.serialize_field("de", &self.message(Lang::De))?;
        messages.serialize_field("en", &self.message(Lang::En))?;
        messages.end()
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_comes_in_both_languages() {
        let error = AppError::TooManySlots(8);
        assert_eq!(
            error.message(Lang::De),
            "Mehr als 8 Ausgaben sind nicht möglich."
        );
        assert_eq!(
            error.message(Lang::En),
            "More than 8 outputs are not possible."
        );
        assert_eq!(error.to_string(), error.message(Lang::De));
        assert_eq!(
            AppError::BadTrack(5).message(Lang::En),
            "This source has no audio track 5."
        );
    }

    #[test]
    fn a_failed_command_carries_both_messages() {
        assert_eq!(
            serde_json::to_value(AppError::MasterOffset).unwrap(),
            serde_json::json!({
                "de": "Die Haupttonspur gibt den Takt vor und hat keinen Versatz.",
                "en": "The main track sets the clock and has no offset.",
            })
        );
    }
}
