// Data contract with the backend. The same JSON (camelCase) is returned by the
// Tauri commands and by the REST API.

import type { Language } from './i18n.ts';

export interface AudioTrack { id: number; lang: string | null; title: string | null; codec: string | null; channels: number | null; /** Samples per second. */ sampleRate: number | null; /** Bits per second, if the file tells. */ bitrate: number | null }
/** The picture of a source, as far as its file tells. */
export interface PictureFormat { width: number | null; height: number | null; /** Frames per second. */ fps: number | null; codec: string | null }
export interface OutputDevice { name: string; description: string; preferred: boolean }
/** `path` is a file path or a stream address; `fileName` is the short name to show for either. */
/** `remoteOnly`: heard in linked browsers only, `device` is kept for later; `linked`: how many browsers are linked now. */
/** `fetched`: a video the app fetches from its address once for all; it plays like a file. */
/** `live`: a stream without a fixed end. */
/** `height`: lines of a fetched video's picture; `heights`: those the site offers, from low to high. */
/** `name`: what the user called the output; without one it is "Ausgabe n" ("Output n"). */
export interface SlotState { name: string | null; path: string | null; fileName: string | null; isStream: boolean; fetched: boolean; live: boolean; tracks: AudioTrack[]; track: number | null; device: string; volume: number; /** By how many dB what it plays is made louder, as set in the pool. */ gain: number; muted: boolean; remoteOnly: boolean; linked: number; hasVideo: boolean; height: number | null; heights: number[]; duration: number | null; offsetMs: number; driftMs: number | null }
/**
 * `speed`: how fast everything plays, 1 is normal; a live stream always at 1.
 * `maxSound`: the most kbit/s the sound of a fetched video may have, null for the best there is.
 * `maxHeight`: the most lines the picture of a fetched video may have, null for the best there is.
 * `master`: place of the main output in `slots`; it sets the clock and shows the picture.
 * `volume`: the general volume, 0 to 100, on top of each output's own.
 * `live`: the main output plays a live stream without a fixed end; `duration` keeps growing then.
 */
/**
 * A file or address in the pool, there once however many outputs play it.
 * `loading`: its tracks are not known yet. `error` with `ready`: it broke off while it played. `uploaded`: sent by a browser, the app's own copy.
 */
export interface PoolItem { /** Where playing begins and ends, in seconds, if the entry is cut. */ clipStart: number | null; clipEnd: number | null; /** How much louder it plays than it is, in dB; negative is quieter. */ gain: number; id: number; path: string; fileName: string; isStream: boolean; uploaded: boolean; status: 'loading' | 'ready' | 'failed'; error: string | null; tracks: AudioTrack[]; duration: number | null; /** A radio or live stream, without an end. */ live: boolean; hasVideo: boolean; /** Percent of the video the app has fetched, 100 once it is whole; null for what is not fetched. */ fetched: number | null; picture: PictureFormat | null; /** Bytes of the file, or of the video the app fetches. */ fileSize: number | null }
/** A video on its way. `percent` is null while the site is asked; `waiting`: nothing plays from it yet. */
export interface DownloadState { percent: number | null; waiting: boolean }
/** A further window with the film's picture; `driftMs` is how far it is from the film. */
export interface PictureWindow { id: number; driftMs: number | null }

export interface PlayerState { /** Ids of the pool's entries that play next, in order. */ queue: number[]; slots: SlotState[]; master: number; volume: number; playing: boolean; position: number; speed: number; maxHeight: number | null; maxSound: number | null; duration: number; live: boolean; showVideo: boolean; showWaveform: boolean; language: Language; allowListening: boolean; allowPicture: boolean; allowControl: boolean; allowUpload: boolean; /** The largest file a browser may send, in bytes; null for any size. */ maxUpload: number | null; pool: PoolItem[]; download: DownloadState | null; pictures: PictureWindow[]; notice: string | null }
/** Desktop only. One line of the log; `time` in ms since 1970, `id` counts up. */
export interface LogEntry { id: number; time: number; level: 'info' | 'warning' | 'error'; area: string; text: string }
export interface DirEntry { name: string; path: string; isDir: boolean }
export interface DirListing { path: string; parent: string | null; entries: DirEntry[] }
export interface RemoteInfo { enabled: boolean; address: string; port: number; https: boolean; login: boolean; user: string; hasPassword: boolean; certificateFile: string | null; keyFile: string | null; addresses: string[]; urls: string[]; error: string | null }
/** Where a program comes from: fetched by the app, a file the user chose, or found on the computer. */
export type ToolOrigin = 'app' | 'own' | 'pc';
/** `version`: null if it is missing. `file`: the user's own file, if one was chosen. `fetchable`: the app can fetch one here. */
export interface Tool { version: string | null; origin: ToolOrigin; file: string | null; fetchable: boolean }
/** Desktop only. */
export interface Tools { mpv: Tool; ytdlp: Tool }
/** Desktop only. The newest version of each program; null where it cannot be told. `newer`: another than the one in use. */
export interface ToolNews { latest: string; newer: boolean }
export interface ToolsNews { mpv: ToolNews | null; ytdlp: ToolNews | null }
/** Desktop only. Whose cookies yt-dlp takes and further arguments for the programs. */
export interface ToolOptions { ytdlpCookies: string; /** Empty for whatever is there. */ ytdlpRuntime: string; ytdlpScripts: boolean; /** How many fetched videos are kept that nothing uses any more. */ keptVideos: number; /** The most Mbit/s downloads and browsers may take; 0 for no limit. */ transferLimit: number; ytdlpArgs: string; mpvArgs: string; browsers: string[] }
/** Desktop only. What the settings show about the app itself. */
export interface AppInfo { version: string; checkUpdates: boolean; previewUpdates: boolean; project: string }
/** Desktop only. The newest released version, seen from the one running. `installable`: the app can install it by itself. */
export interface Update { current: string; latest: string; newer: boolean; preview: boolean; installable: boolean; url: string }
/**
 * The waveform of what an output plays. `none`: there is none (a stream, nothing
 * loaded). `pending`: being worked out, ask again. `ready`: `peaks` is base64 of
 * one byte per piece of `bucketMs`, 0 silent to 255 full.
 */
export type WaveformState = { status: 'none' | 'pending' } | { status: 'ready'; bucketMs: number; peaks: string };
/** The app's playback position at the moment of the answer; `position` in seconds on the main timeline, moving by `speed` seconds each second. */
export interface Clock { playing: boolean; position: number; speed: number }
/**
 * The sound of what an output plays, for a browser that plays along. `none`: there
 * is none (not allowed, a live stream, nothing loaded). `pending`: the file is being
 * written, ask again. `ready`: `file` is the name to fetch below `/api/listen/`.
 */
export type ListenState = { status: 'none' | 'pending' } | { status: 'ready'; file: string };
/** Whether a browser can have the picture of the main output. `pending`: a stream's is being fetched, ask again. */
export interface BrowserPictureState { status: 'none' | 'pending' | 'ready' }
