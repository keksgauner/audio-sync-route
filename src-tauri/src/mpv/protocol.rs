//! mpv's JSON IPC wire format. Pure functions only, so they are testable
//! without a running mpv.

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{AppError, Result};

/// One line to send to mpv, including the trailing newline.
pub fn encode_command(request_id: u64, args: &[Value]) -> String {
    let mut line = json!({ "command": args, "request_id": request_id }).to_string();
    line.push('\n');
    line
}

#[derive(Debug, PartialEq)]
pub enum Message {
    /// Answer to the command sent with `request_id`; `Err` carries mpv's error text.
    Reply {
        request_id: u64,
        result: std::result::Result<Value, String>,
    },
    /// Something mpv sends unasked, e.g. `file-loaded` or `end-file`.
    Event { name: String },
    /// What a script in mpv has for the app.
    Script { args: Vec<String> },
    /// Something for the log, already cut to what mpv was asked for.
    Log { error: bool, text: String },
    /// The address was only a list; mpv goes on to its first entry by itself.
    Redirect,
}

pub fn parse_message(line: &str) -> Result<Message> {
    let value: Value =
        serde_json::from_str(line).map_err(|e| AppError::Protocol(format!("{e}: {line}")))?;
    let Some(request_id) = value.get("request_id").and_then(Value::as_u64) else {
        let name = value
            .get("event")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if name == "end-file" && value.get("reason").and_then(Value::as_str) == Some("redirect") {
            return Ok(Message::Redirect);
        }
        if name == "log-message" {
            let part = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
            let text = worth_noting(part("text"));
            return Ok(Message::Log {
                error: matches!(part("level"), "error" | "fatal"),
                // The log leaves out what is empty.
                text: if text.is_empty() {
                    String::new()
                } else {
                    format!("{}: {text}", part("prefix"))
                },
            });
        }
        if name == "client-message" {
            let args = value.get("args").and_then(Value::as_array);
            return Ok(Message::Script {
                args: args
                    .into_iter()
                    .flatten()
                    .filter_map(|arg| arg.as_str().map(String::from))
                    .collect(),
            });
        }
        return Ok(Message::Event {
            name: name.to_string(),
        });
    };
    let result = match value.get("error").and_then(Value::as_str) {
        Some("success") => Ok(value.get("data").cloned().unwrap_or(Value::Null)),
        Some(error) => Err(error.to_string()),
        None => return Err(AppError::Protocol(line.to_string())),
    };
    Ok(Message::Reply { request_id, result })
}

/// mpv's error text for a property that has no value right now.
pub const PROPERTY_UNAVAILABLE: &str = "property unavailable";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrack {
    /// mpv's audio track id, as used by the `aid` property.
    pub id: i64,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<i64>,
    /// Samples per second.
    pub sample_rate: Option<i64>,
    /// Bits per second, if the file tells.
    pub bitrate: Option<i64>,
}

/// The picture of a source, as far as its file tells.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureFormat {
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// Frames per second.
    pub fps: Option<f64>,
    pub codec: Option<String>,
}

fn text(track: &Value, key: &str) -> Option<String> {
    track.get(key).and_then(Value::as_str).map(str::to_string)
}

fn is_type(track: &Value, kind: &str) -> bool {
    track.get("type").and_then(Value::as_str) == Some(kind)
}

/// Audio tracks out of mpv's `track-list` property.
pub fn parse_audio_tracks(track_list: &Value) -> Vec<AudioTrack> {
    let Some(tracks) = track_list.as_array() else {
        return Vec::new();
    };
    tracks
        .iter()
        .filter(|t| is_type(t, "audio"))
        .filter_map(|t| {
            Some(AudioTrack {
                id: t.get("id").and_then(Value::as_i64)?,
                lang: text(t, "lang"),
                title: text(t, "title"),
                codec: text(t, "codec"),
                channels: t.get("demux-channel-count").and_then(Value::as_i64),
                sample_rate: t.get("demux-samplerate").and_then(Value::as_i64),
                bitrate: t.get("demux-bitrate").and_then(Value::as_i64),
            })
        })
        .collect()
}

/// Whether `track-list` holds a real video track. Cover art does not count.
pub fn has_video(track_list: &Value) -> bool {
    video_track(track_list).is_some()
}

fn video_track(track_list: &Value) -> Option<&Value> {
    let flag = |t: &Value, key: &str| t.get(key).and_then(Value::as_bool).unwrap_or(false);
    track_list
        .as_array()?
        .iter()
        .find(|t| is_type(t, "video") && !flag(t, "albumart") && !flag(t, "image"))
}

/// What `track-list` tells about the picture.
pub fn picture_format(track_list: &Value) -> Option<PictureFormat> {
    let track = video_track(track_list)?;
    Some(PictureFormat {
        width: track.get("demux-w").and_then(Value::as_i64),
        height: track.get("demux-h").and_then(Value::as_i64),
        fps: track.get("demux-fps").and_then(Value::as_f64),
        codec: text(track, "codec"),
    })
}

/// What of a message is worth a line in the log. The decoders inside mpv ask
/// for a newer FFmpeg and for samples of the file where they skip something;
/// nobody can act on that here. Late SEI is extra data beside the picture,
/// which plays all the same.
fn worth_noting(text: &str) -> &str {
    let text = text.trim();
    if text.contains("Late SEI is not implemented")
        || text.contains("If you want to help, upload a sample")
    {
        return "";
    }
    text.split(" Update your FFmpeg version")
        .next()
        .unwrap_or(text)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    /// mpv's device name, as used by the `audio-device` property.
    pub name: String,
    pub description: String,
    /// False for duplicates and technical entries that only the expert view lists.
    pub preferred: bool,
}

/// The system default device.
pub const AUTO_DEVICE: &str = "auto";

/// No device: the output runs along silently, for browsers that listen to it.
pub const NO_DEVICE: &str = "none";

/// What mpv's `audio-device` is set to for one of our device names. Its null
/// driver keeps the audio clock running without making a sound.
pub fn mpv_device(device: &str) -> &str {
    if device == NO_DEVICE { "null" } else { device }
}

/// Sound systems in the order we prefer them when a device shows up under several.
const BACKENDS: [&str; 4] = ["pipewire/", "pulse/", "wasapi/", "coreaudio/"];

/// Devices out of mpv's `audio-device-list` property. The same hardware is often
/// listed once per sound system; only the entries of the best one are `preferred`.
pub fn parse_devices(device_list: &Value) -> Vec<OutputDevice> {
    let names: Vec<(String, String)> = device_list
        .as_array()
        .map(|devices| {
            devices
                .iter()
                .filter_map(|d| {
                    Some((text(d, "name")?, text(d, "description").unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default();
    let backend = BACKENDS
        .iter()
        .find(|prefix| names.iter().any(|(name, _)| name.starts_with(**prefix)));
    names
        .into_iter()
        .map(|(name, description)| {
            let preferred = name == AUTO_DEVICE
                || match backend {
                    Some(prefix) => name.starts_with(prefix),
                    None => true,
                };
            OutputDevice {
                name,
                description,
                preferred,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_device_is_the_null_driver_and_others_keep_their_name() {
        assert_eq!(mpv_device(NO_DEVICE), "null");
        assert_eq!(mpv_device(AUTO_DEVICE), "auto");
        assert_eq!(mpv_device("pipewire/speakers"), "pipewire/speakers");
    }

    #[test]
    fn command_is_one_json_line() {
        let line = encode_command(3, &[json!("set_property"), json!("pause"), json!(true)]);
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["request_id"], 3);
        assert_eq!(value["command"], json!(["set_property", "pause", true]));
    }

    #[test]
    fn reply_with_data() {
        let msg = parse_message(r#"{"data":12.5,"request_id":7,"error":"success"}"#).unwrap();
        assert_eq!(
            msg,
            Message::Reply {
                request_id: 7,
                result: Ok(json!(12.5))
            }
        );
    }

    #[test]
    fn reply_without_data_is_null() {
        let msg = parse_message(r#"{"request_id":1,"error":"success"}"#).unwrap();
        assert_eq!(
            msg,
            Message::Reply {
                request_id: 1,
                result: Ok(Value::Null)
            }
        );
    }

    #[test]
    fn reply_with_error() {
        let msg = parse_message(r#"{"request_id":2,"error":"property unavailable"}"#).unwrap();
        assert_eq!(
            msg,
            Message::Reply {
                request_id: 2,
                result: Err(PROPERTY_UNAVAILABLE.to_string())
            }
        );
    }

    #[test]
    fn events_are_recognised() {
        assert_eq!(
            parse_message(r#"{"event":"file-loaded"}"#).unwrap(),
            Message::Event {
                name: "file-loaded".to_string()
            }
        );
        assert_eq!(
            parse_message(r#"{"event":"client-message","args":["syncroute","skip","-10"]}"#)
                .unwrap(),
            Message::Script {
                args: ["syncroute", "skip", "-10"].map(String::from).to_vec()
            }
        );
        // A property change carries an `id`, which must not be taken for a reply.
        assert_eq!(
            parse_message(r#"{"event":"property-change","id":1,"name":"pause","data":true}"#)
                .unwrap(),
            Message::Event {
                name: "property-change".to_string()
            }
        );
    }

    #[test]
    fn what_mpv_warns_of_is_for_the_log() {
        assert_eq!(
            parse_message(
                r#"{"event":"log-message","prefix":"ffmpeg","level":"error","text":"No route\n"}"#
            )
            .unwrap(),
            Message::Log {
                error: true,
                text: "ffmpeg: No route".to_string()
            }
        );
    }

    #[test]
    fn calls_for_a_newer_ffmpeg_stay_out_of_the_log() {
        let noted = |text: &str| {
            let line = json!({"event": "log-message", "prefix": "ffmpeg/video", "level": "warn", "text": text});
            match parse_message(&line.to_string()).unwrap() {
                Message::Log { text, .. } => text,
                other => panic!("{other:?}"),
            }
        };
        let call = "is not implemented. Update your FFmpeg version to the newest one from Git. If the problem still occurs, it means that your file has a feature which has not been implemented.";
        assert_eq!(noted(&format!("h264: Late SEI {call}")), "");
        assert_eq!(
            noted(
                "h264: If you want to help, upload a sample of this file to https://streams.videolan.org/upload/"
            ),
            ""
        );
        assert_eq!(
            noted(&format!("hevc: Field coding {call}")),
            "ffmpeg/video: hevc: Field coding is not implemented."
        );
    }

    #[test]
    fn a_list_that_leads_on_to_its_first_entry_is_no_failure() {
        assert_eq!(
            parse_message(r#"{"event":"end-file","reason":"redirect","playlist_entry_id":1}"#)
                .unwrap(),
            Message::Redirect
        );
        assert_eq!(
            parse_message(r#"{"event":"end-file","reason":"error"}"#).unwrap(),
            Message::Event {
                name: "end-file".to_string()
            }
        );
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(parse_message("not json").is_err());
        assert!(parse_message(r#"{"request_id":4}"#).is_err());
    }

    fn film() -> Value {
        json!([
            {"id": 1, "type": "video", "codec": "h264", "demux-w": 1920, "demux-h": 1080, "demux-fps": 25.0},
            {"id": 1, "type": "audio", "lang": "deu", "title": "Deutsch", "codec": "aac", "demux-channel-count": 2},
            {"id": 2, "type": "audio", "lang": "eng", "codec": "ac3", "demux-channel-count": 6},
            {"id": 1, "type": "sub", "lang": "deu"}
        ])
    }

    #[test]
    fn audio_tracks_are_extracted() {
        let tracks = parse_audio_tracks(&film());
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].lang.as_deref(), Some("deu"));
        assert_eq!(tracks[0].title.as_deref(), Some("Deutsch"));
        assert_eq!(tracks[1].id, 2);
        assert_eq!(tracks[1].title, None);
        assert_eq!(tracks[1].channels, Some(6));
    }

    #[test]
    fn video_is_detected_but_cover_art_is_not() {
        assert!(has_video(&film()));
        let song = json!([
            {"id": 1, "type": "video", "albumart": true, "image": true},
            {"id": 1, "type": "audio"}
        ]);
        assert!(!has_video(&song));
        assert_eq!(picture_format(&song), None);
        let picture = picture_format(&film()).unwrap();
        assert_eq!((picture.width, picture.height), (Some(1920), Some(1080)));
        assert_eq!(picture.fps, Some(25.0));
        assert!(!has_video(&Value::Null));
    }

    #[test]
    fn duplicate_devices_are_not_preferred() {
        let devices = parse_devices(&json!([
            {"name": "auto", "description": "Autoselect device"},
            {"name": "pipewire/speakers", "description": "Lautsprecher"},
            {"name": "pulse/speakers", "description": "Lautsprecher"},
            {"name": "alsa/oss", "description": "Open Sound System"}
        ]));
        let preferred: Vec<&str> = devices
            .iter()
            .filter(|d| d.preferred)
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(preferred, ["auto", "pipewire/speakers"]);
        assert_eq!(devices.len(), 4);
    }

    #[test]
    fn unknown_sound_system_keeps_everything() {
        let devices = parse_devices(&json!([
            {"name": "auto", "description": "Autoselect device"},
            {"name": "sndio/default", "description": "Default"}
        ]));
        assert!(devices.iter().all(|d| d.preferred));
    }
}
