// Data contract with the backend. The same JSON (camelCase) is returned by the
// Tauri commands and by the REST API.

export interface AudioTrack { id: number; lang: string | null; title: string | null; codec: string | null; channels: number | null }
export interface OutputDevice { name: string; description: string; preferred: boolean }
export interface SlotState { path: string | null; fileName: string | null; tracks: AudioTrack[]; track: number | null; device: string; volume: number; muted: boolean; hasVideo: boolean; duration: number | null }
export interface PlayerState { slots: [SlotState, SlotState]; playing: boolean; position: number; duration: number; offsetMs: number; driftMs: number | null; showVideo: boolean; notice: string | null }
export interface DirEntry { name: string; path: string; isDir: boolean }
export interface DirListing { path: string; parent: string | null; entries: DirEntry[] }
export interface RemoteInfo { enabled: boolean; port: number; urls: string[]; error: string | null }
