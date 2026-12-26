// The only module that talks to the backend. Inside the Tauri window it uses
// `invoke`; in a browser on the local network it uses the REST API that the
// application serves on the same origin.

import { Channel, invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open, save } from '@tauri-apps/plugin-dialog';
import { commandError, getLanguage, t, type Language } from './i18n.ts';
import type { AppInfo, BrowserPictureState, Clock, DirListing, ListenState, LogEntry, OutputDevice, PlayerState, RemoteInfo, ToolOptions, ToolOrigin, Tools, ToolsNews, Update, WaveformState } from './types.ts';

/** Position of an output in `PlayerState.slots`. */
export type SlotIndex = number;

export const isDesktop: boolean = '__TAURI_INTERNALS__' in window;

/** The application could not be reached at all (browser remote only). */
export class ConnectionError extends Error {
  constructor() {
    super(t('noConnection'));
    this.name = 'ConnectionError';
  }
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

interface Route {
  method: Method;
  path: string;
  body?: Record<string, unknown>;
}

async function invokeCommand<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new Error(commandError(error, getLanguage()));
  }
}

function errorText(payload: unknown): string | null {
  if (typeof payload !== 'object' || payload === null || !('error' in payload)) return null;
  return typeof payload.error === 'string' ? payload.error : null;
}

async function request<T>(route: Route, timeoutMs?: number): Promise<T> {
  let response: Response;
  try {
    response = await fetch(route.path, {
      method: route.method,
      headers: route.body ? { 'Content-Type': 'application/json' } : undefined,
      body: route.body ? JSON.stringify(route.body) : undefined,
      cache: 'no-store',
      // HTTPS was switched on or off: the page has to move along, see below.
      redirect: 'manual',
      signal: timeoutMs === undefined ? undefined : AbortSignal.timeout(timeoutMs),
    });
  } catch {
    throw new ConnectionError();
  }
  if (response.type === 'opaqueredirect') {
    location.protocol = location.protocol === 'https:' ? 'http:' : 'https:';
    throw new ConnectionError();
  }
  let text: string;
  try {
    text = await response.text();
  } catch {
    throw new ConnectionError();
  }
  let payload: unknown;
  try {
    payload = text === '' ? undefined : JSON.parse(text);
  } catch {
    payload = undefined;
  }
  if (!response.ok) {
    throw new Error(errorText(payload) ?? t('httpError', { status: response.status }));
  }
  return payload as T;
}

function call<T>(command: string, args: Record<string, unknown> | undefined, route: Route): Promise<T> {
  return isDesktop ? invokeCommand<T>(command, args) : request<T>(route);
}

const STATE_TIMEOUT_MS = 5000;
/** A lost request must not keep a linked browser from asking again. */
const CLOCK_TIMEOUT_MS = 3000;
const LISTEN_TIMEOUT_MS = 10000;

export function getState(): Promise<PlayerState> {
  // The app always answers this at once. Without a limit a lost network would go unnoticed for minutes.
  return isDesktop ? invokeCommand('get_state') : request({ method: 'GET', path: '/api/state' }, STATE_TIMEOUT_MS);
}

export function listDevices(): Promise<OutputDevice[]> {
  return call('list_devices', undefined, { method: 'GET', path: '/api/devices' });
}

/**
 * Plays a short test melody on the device; resolves when the backend is done.
 * `melody` picks one of eight, so every output can sound different.
 */
export async function testDevice(name: string, melody: number): Promise<void> {
  await call<unknown>(
    'test_device',
    { name, melody },
    { method: 'POST', path: '/api/devices/test', body: { name, melody } },
  );
}

/**
 * Loads a source into an output: a file path or a stream address. Opening a
 * stream can take up to about half a minute.
 */
export function loadFile(slot: SlotIndex, source: string): Promise<PlayerState> {
  return call('load_file', { slot, path: source }, { method: 'PUT', path: `/api/slots/${slot}/file`, body: { path: source } });
}

export function clearSlot(slot: SlotIndex): Promise<PlayerState> {
  return call('clear_slot', { slot }, { method: 'DELETE', path: `/api/slots/${slot}/file` });
}

export function setTrack(slot: SlotIndex, track: number): Promise<PlayerState> {
  return call('set_track', { slot, track }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { track } });
}

export function setDevice(slot: SlotIndex, device: string): Promise<PlayerState> {
  return call('set_device', { slot, device }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { device } });
}

/** `volume` is 0..100. */
export function setVolume(slot: SlotIndex, volume: number): Promise<PlayerState> {
  return call('set_volume', { slot, volume }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { volume } });
}

export function setMuted(slot: SlotIndex, muted: boolean): Promise<PlayerState> {
  return call('set_muted', { slot, muted }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { muted } });
}

/** Heard in linked browsers only; the output's device is kept for later. */
export function setRemoteOnly(slot: SlotIndex, remoteOnly: boolean): Promise<PlayerState> {
  return call('set_remote_only', { slot, remoteOnly }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { remoteOnly } });
}

/** Positive: this output plays later than output 0. Negative: earlier. */
export function setOffset(slot: SlotIndex, offsetMs: number): Promise<PlayerState> {
  return call('set_offset', { slot, offsetMs }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { offsetMs } });
}

/**
 * Appends an output. The backend fills it from output 0 and picks a free
 * track, unless `empty` is set because another source follows right away.
 */
export function addSlot(empty = false): Promise<PlayerState> {
  return call('add_slot', { empty }, { method: 'POST', path: '/api/slots', body: { empty } });
}

/** Removes an output (index 1 or higher, while more than two exist). Later outputs move up. */
export function removeSlot(slot: SlotIndex): Promise<PlayerState> {
  return call('remove_slot', { slot }, { method: 'DELETE', path: `/api/slots/${slot}` });
}

/** The waveform of what an output plays, for its clip. Worked out in the background. */
export function getWaveform(slot: SlotIndex): Promise<WaveformState> {
  return call('get_waveform', { slot }, { method: 'GET', path: `/api/slots/${slot}/waveform` });
}

/** Makes an output the main one: it sets the clock and shows the picture. */
export function setMaster(slot: SlotIndex): Promise<PlayerState> {
  return call('set_master', { slot }, { method: 'PUT', path: '/api/master', body: { slot } });
}

/** Names an output; an empty name gives it back its number. */
export function setSlotName(slot: SlotIndex, name: string): Promise<PlayerState> {
  return call('set_slot_name', { slot, name }, { method: 'PATCH', path: `/api/slots/${slot}`, body: { name } });
}

/** Puts an output at another place; those in between move over. */
export function moveSlot(slot: SlotIndex, to: SlotIndex): Promise<PlayerState> {
  return call('move_slot', { slot, to }, { method: 'POST', path: `/api/slots/${slot}/move`, body: { to } });
}

/** Switches the waveforms in the clips on or off. The desktop app remembers the choice. */
export function setShowWaveform(show: boolean): Promise<PlayerState> {
  return call('set_show_waveform', { show }, { method: 'PUT', path: '/api/waveform', body: { show } });
}

/**
 * Desktop only: allows or forbids browsers on the remote control to play the
 * sound themselves. The remote control cannot grant itself this.
 */
export function setAllowListening(allow: boolean): Promise<PlayerState> {
  return invokeCommand('set_allow_listening', { allow });
}

/** Desktop only. Allows or forbids browsers on the remote control to show the film's picture. */
export function setAllowPicture(allow: boolean): Promise<PlayerState> {
  return invokeCommand('set_allow_picture', { allow });
}

/** Desktop only. Allows or forbids browsers on the remote control to steer playback. */
export function setAllowControl(allow: boolean): Promise<PlayerState> {
  return invokeCommand('set_allow_control', { allow });
}

/** Desktop only. Allows or forbids browsers on the remote control to send files to this computer. */
export function setAllowUpload(allow: boolean): Promise<PlayerState> {
  return invokeCommand('set_allow_upload', { allow });
}

/** Desktop only. The largest file a browser may send, in GB; 0 for any size. */
export function setMaxUpload(gigabytes: number): Promise<PlayerState> {
  return invokeCommand('set_max_upload', { gigabytes });
}

/** Adds files and stream addresses to the pool. Their tracks are found out in the background. */
export function addToPool(sources: string[]): Promise<PlayerState> {
  return call('add_to_pool', { sources }, { method: 'POST', path: '/api/pool', body: { sources } });
}

export function removeFromPool(item: number): Promise<PlayerState> {
  return call('remove_from_pool', { item }, { method: 'DELETE', path: `/api/pool/${item}` });
}

/** The addresses of the videos in a playlist of a video site, at most `limit`; empty for anything else. */
export async function playlist(address: string, limit: number): Promise<string[]> {
  if (isDesktop) return invokeCommand<string[]>('playlist', { address, limit });
  return (await request<{ entries: string[] }>({ method: 'POST', path: '/api/playlist', body: { address, limit } })).entries;
}

/** Cuts an entry of the pool to the part from `start` to `end`, in seconds; null leaves that side alone. */
export function setClip(item: number, start: number | null, end: number | null): Promise<PlayerState> {
  return call('set_clip', { item, start, end }, { method: 'PATCH', path: `/api/pool/${item}`, body: { start, end } });
}

/** Has an entry of the pool play louder or quieter by `gain` dB. */
export function setGain(item: number, gain: number): Promise<PlayerState> {
  return call('set_gain', { item, gain }, { method: 'PUT', path: `/api/pool/${item}/gain`, body: { gain } });
}

/** Sets which entries of the pool play after the current title, in this order. */
export function setQueue(items: number[]): Promise<PlayerState> {
  return call('set_queue', { items }, { method: 'PUT', path: '/api/queue', body: { items } });
}

/** Goes on with the next title of the queue now. The state tells once it plays. */
export function nextTitle(): Promise<PlayerState> {
  return call('next_title', {}, { method: 'POST', path: '/api/next' });
}

/** Tries an entry of the pool again that failed or broke off. */
export function retryPoolItem(item: number): Promise<PlayerState> {
  return call('retry_pool_item', { item }, { method: 'POST', path: `/api/pool/${item}/retry` });
}

/** The waveform of an entry's first audio track. Worked out in the background. */
export function getPoolWaveform(item: number): Promise<WaveformState> {
  return call('get_pool_waveform', { item }, { method: 'GET', path: `/api/pool/${item}/waveform` });
}

/** Lets an output play an entry of the pool; without a track one that no other output plays. */
export function assignFromPool(slot: SlotIndex, item: number, track: number | null): Promise<PlayerState> {
  return call('assign_from_pool', { slot, item, track }, { method: 'PUT', path: `/api/slots/${slot}/pool`, body: { item, track } });
}

/** Browser only: sends a file from this device into the pool. `progress` gets the percent sent. */
export function uploadFile(file: File, progress: (percent: number) => void, signal: AbortSignal): Promise<PlayerState> {
  // `fetch` does not tell how much has been sent.
  return new Promise((resolve, reject) => {
    const sending = new XMLHttpRequest();
    sending.open('POST', `/api/pool/upload?name=${encodeURIComponent(file.name)}`);
    sending.upload.addEventListener('progress', (event) => {
      if (event.lengthComputable && event.total > 0) progress(Math.floor((event.loaded * 100) / event.total));
    });
    sending.addEventListener('load', () => {
      let payload: unknown;
      try {
        payload = JSON.parse(sending.responseText);
      } catch {
        payload = undefined;
      }
      if (sending.status === 200) resolve(payload as PlayerState);
      else reject(new Error(errorText(payload) ?? t('httpError', { status: sending.status })));
    });
    sending.addEventListener('error', () => reject(new ConnectionError()));
    sending.addEventListener('abort', () => reject(new Error(t('uploadCancelled'))));
    signal.addEventListener('abort', () => sending.abort());
    sending.send(file);
  });
}

/** Desktop only. Tells of files dragged into the window from a file manager: whether they are over it, and their paths once dropped. */
export function onFilesDropped(over: (inside: boolean) => void, dropped: (paths: string[]) => void): void {
  void getCurrentWebview().onDragDropEvent(({ payload }) => {
    over(payload.type === 'enter' || payload.type === 'over');
    if (payload.type === 'drop') dropped(payload.paths);
  });
}

/** Gives up opening a video that is still being fetched. */
export function cancelDownload(): Promise<PlayerState> {
  return call('cancel_download', undefined, { method: 'DELETE', path: '/api/download' });
}

/** Desktop only. The log's entries after the one with this `id`. */
export function getLog(after: number): Promise<LogEntry[]> {
  return invokeCommand('get_log', { after });
}

/** Desktop only. Notes an error of the window itself in the log. */
export function logFromWindow(text: string): Promise<void> {
  return invokeCommand('log_from_window', { text });
}

/** Desktop only. Lets the user say where to export the log to. Resolves with the path, or null if cancelled. */
export async function pickLogToSave(): Promise<string | null> {
  try {
    const filters = [{ name: t('textFiles'), extensions: ['txt'] }];
    return await save({ title: t('logExport'), defaultPath: 'audio-sync-route-log.txt', filters });
  } catch (error) {
    throw dialogError(error);
  }
}

/** Desktop only. Writes the log to `path`. Resolves with the path written. */
export function exportLog(path: string): Promise<string> {
  return invokeCommand('export_log', { path });
}

/**
 * Browser only: the app's playback position right now, to play along with.
 * Naming the output and this browser lets the app count who is linked.
 */
export function getClock(slot: SlotIndex, browser: string): Promise<Clock> {
  return request({ method: 'GET', path: `/api/clock?slot=${slot}&browser=${encodeURIComponent(browser)}` }, CLOCK_TIMEOUT_MS);
}

/** Browser only: the sound of what an output plays, as a file. Written in the background. */
export function getListen(slot: SlotIndex): Promise<ListenState> {
  return request({ method: 'GET', path: `/api/slots/${slot}/listen` }, LISTEN_TIMEOUT_MS);
}

/** Sets the language of the interface for the window and the remote control. The desktop app remembers the choice. */
export function setLanguage(language: Language): Promise<PlayerState> {
  return call('set_language', { language }, { method: 'PUT', path: '/api/language', body: { language } });
}

/** Shows or hides the film's picture. The desktop app remembers the choice. */
export function setShowVideo(show: boolean): Promise<PlayerState> {
  return call('set_show_video', { show }, { method: 'PUT', path: '/api/video', body: { show } });
}

export function play(): Promise<PlayerState> {
  return call('play', undefined, { method: 'POST', path: '/api/play' });
}

export function pause(): Promise<PlayerState> {
  return call('pause', undefined, { method: 'POST', path: '/api/pause' });
}

export function stop(): Promise<PlayerState> {
  return call('stop', undefined, { method: 'POST', path: '/api/stop' });
}

export function seek(seconds: number): Promise<PlayerState> {
  return call('seek', { seconds }, { method: 'POST', path: '/api/seek', body: { seconds } });
}

/** Lists a folder on the computer that runs the application. `null` is the start folder. */
export function listDir(path: string | null): Promise<DirListing> {
  const query = path === null ? '' : `?path=${encodeURIComponent(path)}`;
  return call('list_dir', { path }, { method: 'GET', path: `/api/files${query}` });
}

/** Desktop only: the remote control cannot switch itself on or off. */
/**
 * Where the picture goes inside the window, in CSS pixels; all zero hides it.
 * `clipTop` and `clipBottom` say how much of it is out of view at either end.
 */
export interface PictureRect { x: number; y: number; width: number; height: number; clipTop: number; clipBottom: number }

/** Whether the app can show the picture inside its window. Never in the browser. */
export function pictureEmbedded(): Promise<boolean> {
  return isDesktop ? invokeCommand<boolean>('picture_embedded') : Promise.resolve(false);
}

/** Desktop only. Whether the picture is in a window of its own right now. */
export function pictureDetached(): Promise<boolean> {
  return invokeCommand('picture_detached');
}

/**
 * Desktop only. Moves the picture into a window of its own or back. The app
 * reports what became of it with the event `picture-detached`, as it does when
 * that window is closed.
 */
export function setPictureDetached(detached: boolean): Promise<void> {
  return invokeCommand('set_picture_detached', { detached });
}

/** Desktop on Windows only. Full screen of the picture's own window: on or off, or off only. */
export function togglePictureFullscreen(onlyLeave: boolean): Promise<void> {
  return invokeCommand('toggle_picture_fullscreen', { onlyLeave });
}

/** Desktop only. Fills the app's screen with the picture; leaving full screen puts it back into the app. */
export function fillScreenWithPicture(): Promise<void> {
  return invokeCommand('fill_screen_with_picture');
}

/** Lays the picture over this part of the window. */
export function setPictureRect(rect: PictureRect): Promise<void> {
  return invokeCommand('set_picture_rect', { rect });
}

const SETUP_FILTERS = [{ name: 'Video Audio Sync Route (*.srproj)', extensions: ['srproj'] }];
/** Files saved up to version 1.5 end in `.asproj`. */
const OLD_SETUP_FILTERS = [{ name: 'Video Audio Sync Route (*.srproj, *.asproj)', extensions: ['srproj', 'asproj'] }];

function dialogError(error: unknown): Error {
  return new Error(typeof error === 'string' ? error : error instanceof Error ? error.message : String(error));
}

/** Desktop only. Lets the user say where to save the outputs. Resolves with the path, or null if cancelled. */
export async function pickSetupToSave(): Promise<string | null> {
  try {
    return await save({ title: t('saveDialogTitle'), defaultPath: t('saveDefaultName'), filters: SETUP_FILTERS });
  } catch (error) {
    throw dialogError(error);
  }
}

/** Desktop only. Lets the user choose a file with saved outputs. Resolves with its path, or null if cancelled. */
export async function pickSetupToLoad(): Promise<string | null> {
  try {
    const filters = [...OLD_SETUP_FILTERS, { name: t('allFiles'), extensions: ['*'] }];
    return await open({ title: t('loadDialogTitle'), multiple: false, directory: false, filters });
  } catch (error) {
    throw dialogError(error);
  }
}

/** Desktop only. Saves the outputs as they are now to `path`. Resolves with the path written. */
export function saveSetup(path: string): Promise<string> {
  return invokeCommand('save_setup', { path });
}

/** Desktop only. Sets the outputs up as the file at `path` says and loads their sources. */
export function loadSetup(path: string): Promise<PlayerState> {
  return invokeCommand('load_setup', { path });
}

export function getRemote(): Promise<RemoteInfo> {
  return invokeCommand('get_remote');
}

/** Desktop only. Opens one of the remote control's own addresses in the browser. */
export function openRemote(url: string): Promise<void> {
  return invokeCommand('open_remote', { url });
}

/** Desktop only. Sets the address and port the remote control listens on. */
export function setRemoteEndpoint(address: string, port: number): Promise<RemoteInfo> {
  return invokeCommand('set_remote_endpoint', { address, port });
}

/** Desktop only. */
export function setRemote(enabled: boolean): Promise<RemoteInfo> {
  return invokeCommand('set_remote', { enabled });
}

const MEDIA_EXTENSIONS = [
  'mkv', 'mp4', 'm4v', 'mov', 'avi', 'webm', 'ts',
  'mp3', 'm4a', 'aac', 'flac', 'wav', 'ogg', 'opus', 'ac3', 'dts', 'mka',
];

/** Lets the user choose files; resolves with their paths, or null if cancelled. */
export type FilePicker = (options: { multiple: boolean }) => Promise<string[] | null>;

let browserFilePicker: FilePicker | null = null;

/**
 * A browser has no access to the files of the computer that plays the audio,
 * so there the interface supplies its own picker (built on `listDir`).
 */
export function setBrowserFilePicker(picker: FilePicker): void {
  browserFilePicker = picker;
}

async function pick(multiple: boolean): Promise<string[] | null> {
  if (!isDesktop) {
    if (!browserFilePicker) throw new Error(t('noPicker'));
    return browserFilePicker({ multiple });
  }
  try {
    const filters = [
      { name: t('mediaFiles'), extensions: MEDIA_EXTENSIONS },
      { name: t('allFiles'), extensions: ['*'] },
    ];
    // Two calls, because the plugin derives its return type from the literal.
    const chosen: string | string[] | null = multiple
      ? await open({ multiple: true, directory: false, filters })
      : await open({ multiple: false, directory: false, filters });
    if (chosen === null) return null;
    return Array.isArray(chosen) ? chosen : [chosen];
  } catch (error) {
    throw new Error(typeof error === 'string' ? error : error instanceof Error ? error.message : String(error));
  }
}

/** Lets the user choose a film or audio file. Resolves with its path, or null if cancelled. */
export async function pickFile(): Promise<string | null> {
  return (await pick(false))?.[0] ?? null;
}

/** Lets the user choose several audio files at once. Resolves with their paths, or null if cancelled. */
export async function pickFiles(): Promise<string[] | null> {
  const chosen = await pick(true);
  return chosen === null || chosen.length === 0 ? null : chosen;
}

/** Desktop only. Lets the user choose a certificate or key file. Resolves with its path, or null if cancelled. */
export async function pickCertificate(title: string): Promise<string | null> {
  try {
    const filters = [
      { name: 'PEM (*.pem, *.crt, *.cer, *.key)', extensions: ['pem', 'crt', 'cer', 'key'] },
      { name: t('allFiles'), extensions: ['*'] },
    ];
    return await open({ title, multiple: false, directory: false, filters });
  } catch (error) {
    throw dialogError(error);
  }
}

/** Desktop only. The certificate for HTTPS: the user's own PEM files, or with `certificate` null the app's own. */
export function setRemoteCertificate(certificate: string | null, key: string | null): Promise<RemoteInfo> {
  return invokeCommand('set_remote_certificate', { certificate, key });
}

/** Desktop only. Which of the programs the app relies on are there. */
export function getTools(): Promise<Tools> {
  return invokeCommand('tools');
}

/** Desktop only. */
export function getToolOptions(): Promise<ToolOptions> {
  return invokeCommand('tool_options');
}

/** Desktop only. Applies to what is opened from now on. */
export function setToolOptions(options: ToolOptions): Promise<ToolOptions> {
  return invokeCommand('set_tool_options', { options });
}

/** Desktop only. Asks whether newer versions of mpv and yt-dlp are out. */
export function checkTools(): Promise<ToolsNews> {
  return invokeCommand('check_tools');
}

/** Desktop only. Fetches the newest yt-dlp into the app's data folder. */
export function fetchYtdlp(): Promise<Tools> {
  return invokeCommand('fetch_ytdlp');
}

/** Desktop only. Asks for a program file; null if none was chosen. */
export async function pickProgram(): Promise<string | null> {
  const chosen = await open({ multiple: false, directory: false });
  return typeof chosen === 'string' ? chosen : null;
}

/** Desktop only. Which mpv or yt-dlp runs, from the next source loaded on. */
export function setToolOrigin(name: 'mpv' | 'ytdlp', origin: ToolOrigin): Promise<Tools> {
  return invokeCommand('set_tool_origin', { name, origin });
}

/** Desktop only. Uses the user's own file as mpv or yt-dlp. */
export function ownTool(name: 'mpv' | 'ytdlp', path: string): Promise<Tools> {
  return invokeCommand('own_tool', { name, path });
}

/** Desktop only. Removes the mpv the app fetched. */
export function removeMpv(): Promise<Tools> {
  return invokeCommand('remove_mpv');
}

/** Desktop only. Removes the yt-dlp the app fetched. */
export function removeYtdlp(): Promise<Tools> {
  return invokeCommand('remove_ytdlp');
}

/** Desktop only. Fetches mpv into the app's data folder. */
export function fetchMpv(): Promise<Tools> {
  return invokeCommand('fetch_mpv');
}

/** Desktop only. */
export function getAppInfo(): Promise<AppInfo> {
  return invokeCommand('app_info');
}

/** Desktop only. Asks whether a newer version has been released. */
export function checkUpdate(): Promise<Update> {
  return invokeCommand('check_update');
}

/** Desktop only. Installs the newest version and restarts the app; only comes back if that failed. `progress`: percent downloaded. */
export function installUpdate(progress: (percent: number) => void): Promise<void> {
  const channel = new Channel<number>();
  channel.onmessage = progress;
  return invokeCommand('install_update', { progress: channel });
}

/** Desktop only. Whether the app asks at its start if a newer version is out. */
export function setCheckUpdates(check: boolean): Promise<AppInfo> {
  return invokeCommand('set_check_updates', { check });
}

/** Desktop only. Whether previews are offered too. */
export function setPreviewUpdates(previews: boolean): Promise<AppInfo> {
  return invokeCommand('set_preview_updates', { previews });
}

/** Desktop only. Opens the project's page in the browser, or with `url` the page of a release there. */
export function openProject(url: string | null = null): Promise<void> {
  return invokeCommand('open_project', { url });
}

/** Opens a copy-protected page in the browser: the computer's from the app's window, else this one. */
export async function openProtected(url: string): Promise<void> {
  if (isDesktop) await invokeCommand('open_protected', { url });
  else window.open(url, '_blank', 'noopener');
}

/** Desktop only. Switches the encryption of the remote control on or off. */
export function setRemoteHttps(https: boolean): Promise<RemoteInfo> {
  return invokeCommand('set_remote_https', { https });
}

/** Desktop only. Switches the login on or off; `next` sets name and password anew. */
export function setRemoteLogin(enabled: boolean, next?: { user: string; password: string }): Promise<RemoteInfo> {
  return invokeCommand('set_remote_login', { enabled, user: next?.user ?? null, password: next?.password ?? null });
}

/** Jumps ahead by `seconds`, or back if negative. */
export function skip(seconds: number): Promise<PlayerState> {
  return call('skip', { seconds }, { method: 'POST', path: '/api/skip', body: { seconds } });
}

/** The general volume, 0 to 100, on top of each output's own. */
export function setGeneralVolume(volume: number): Promise<PlayerState> {
  return call('set_general_volume', { volume }, { method: 'PUT', path: '/api/volume', body: { volume } });
}

/** How fast everything plays; 1 is normal. */
export function setSpeed(speed: number): Promise<PlayerState> {
  return call('set_speed', { speed }, { method: 'PUT', path: '/api/speed', body: { speed } });
}

/** The most kbit/s the sound of videos may have that are fetched from now on, null for the best. */
export function setMaxSound(maxSound: number | null): Promise<PlayerState> {
  return call('set_max_sound', { maxSound }, { method: 'PUT', path: '/api/quality', body: { maxSound } });
}

/** The most lines the picture of a fetched video may have, null for the best. Takes as long as fetching the other picture. */
export function setMaxHeight(maxHeight: number | null): Promise<PlayerState> {
  return call('set_max_height', { maxHeight }, { method: 'PUT', path: '/api/quality', body: { maxHeight } });
}

/** Back to how the app starts: nothing loaded, one output. The settings stay. */
export function reset(): Promise<PlayerState> {
  return call('reset', undefined, { method: 'POST', path: '/api/reset' });
}

/** Browser only: the app's playback position right now, without linking to an output. */
export function getPlainClock(): Promise<Clock> {
  return request({ method: 'GET', path: '/api/clock' }, CLOCK_TIMEOUT_MS);
}

/** Browser only: whether the picture is there. Asking makes the app fetch a stream's. */
export function getPictureStatus(): Promise<BrowserPictureState> {
  return request({ method: 'GET', path: '/api/picture/status' }, LISTEN_TIMEOUT_MS);
}

/** Browser only: where the film at `path` is to be had for a video element. */
export function pictureUrl(path: string): string {
  // The server knows the film itself; the name only tells one film or quality from the next.
  return `/api/picture?of=${encodeURIComponent(path)}`;
}

/** Opens one more window with the film's picture at the computer, for a further projector or screen. */
export function addPicture(): Promise<PlayerState> {
  return call('add_picture', undefined, { method: 'POST', path: '/api/pictures' });
}

/** Closes the further picture window with this number. */
export function removePicture(id: number): Promise<PlayerState> {
  return call('remove_picture', { id }, { method: 'DELETE', path: `/api/pictures/${id}` });
}
