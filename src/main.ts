import { Engine, type TrackId } from './engine';

const MODE_KEY = 'audio-syncer.mode';
/** Below this the automatic result is shown as uncertain. */
const CONFIDENT = 8;

type Mode = 'simple' | 'expert';

const engine = new Engine();

function $<T extends HTMLElement>(selector: string, root: ParentNode = document): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

const detectButton = $<HTMLButtonElement>('#detect');
const syncStatus = $<HTMLParagraphElement>('#sync-status');
const confidenceText = $<HTMLParagraphElement>('#confidence');
const offsetInput = $<HTMLInputElement>('#offset-ms');
const maxLagSelect = $<HTMLSelectElement>('#max-lag');
const playButton = $<HTMLButtonElement>('#play');
const stopButton = $<HTMLButtonElement>('#stop');
const positionInput = $<HTMLInputElement>('#position');
const timeOutput = $<HTMLOutputElement>('#time');
const trackSections = [...document.querySelectorAll<HTMLElement>('.track')];
const canvases = trackSections.map((s) => $<HTMLCanvasElement>('.wave', s));

function formatTime(seconds: number): string {
  const m = Math.floor(seconds / 60);
  const s = seconds - m * 60;
  return `${m}:${s.toFixed(1).padStart(4, '0')}`;
}

function formatMs(ms: number): string {
  return `${ms.toLocaleString('de-DE', { maximumFractionDigits: 1 })} ms`;
}

// ---- Mode ----

function setMode(mode: Mode): void {
  document.body.dataset.mode = mode;
  $('#mode-simple').setAttribute('aria-pressed', String(mode === 'simple'));
  $('#mode-expert').setAttribute('aria-pressed', String(mode === 'expert'));
  localStorage.setItem(MODE_KEY, mode);
}

$('#mode-simple').addEventListener('click', () => setMode('simple'));
$('#mode-expert').addEventListener('click', () => setMode('expert'));
setMode(localStorage.getItem(MODE_KEY) === 'expert' ? 'expert' : 'simple');

// ---- Tracks ----

function refreshControls(): void {
  const loaded = [engine.info(0), engine.info(1)];
  const any = loaded.some(Boolean);
  detectButton.disabled = !loaded.every(Boolean);
  playButton.disabled = !any;
  stopButton.disabled = !any;
  positionInput.disabled = !any;
  offsetInput.value = engine.getOffsetMs().toFixed(1);
}

async function loadFile(id: TrackId, file: File): Promise<void> {
  const section = trackSections[id];
  const nameEl = $('.file-name', section);
  nameEl.textContent = `Lade ${file.name} …`;
  try {
    const info = await engine.load(id, file);
    nameEl.textContent = info.name;
    $('.file-meta', section).textContent =
      `${formatTime(info.duration)} · ${info.channels === 1 ? 'Mono' : `${info.channels} Kanäle`}`;
    if (engine.info(0) && engine.info(1)) syncStatus.textContent = 'Bereit zum Synchronisieren.';
  } catch {
    nameEl.textContent = `${file.name} konnte nicht gelesen werden. Unterstützt werden gängige Formate wie WAV, FLAC, MP3 und OGG.`;
  }
  refreshControls();
}

trackSections.forEach((section, index) => {
  const id = index as TrackId;
  const fileInput = $<HTMLInputElement>('input[type="file"]', section);
  fileInput.addEventListener('change', () => {
    const file = fileInput.files?.[0];
    if (file) void loadFile(id, file);
    fileInput.value = '';
  });

  section.addEventListener('dragover', (e) => {
    e.preventDefault();
    section.classList.add('dragover');
  });
  section.addEventListener('dragleave', () => section.classList.remove('dragover'));
  section.addEventListener('drop', (e) => {
    e.preventDefault();
    section.classList.remove('dragover');
    const file = e.dataTransfer?.files[0];
    if (file) void loadFile(id, file);
  });

  const volume = $<HTMLInputElement>('.volume', section);
  const volumeOut = $<HTMLOutputElement>('.volume-out', section);
  volume.addEventListener('input', () => {
    engine.setVolume(id, volume.valueAsNumber);
    volumeOut.textContent = `${Math.round(volume.valueAsNumber * 100)} %`;
  });

  const toggle = (selector: string, apply: (on: boolean) => void) => {
    const button = $<HTMLButtonElement>(selector, section);
    button.addEventListener('click', () => {
      const on = button.getAttribute('aria-pressed') !== 'true';
      button.setAttribute('aria-pressed', String(on));
      apply(on);
    });
  };
  toggle('.mute', (on) => engine.setMuted(id, on));
  toggle('.solo', (on) => engine.setSolo(id, on));

  canvases[index].addEventListener('click', (e) => {
    const rect = canvases[index].getBoundingClientRect();
    engine.seek(((e.clientX - rect.left) / rect.width) * engine.duration());
  });
});

// ---- Sync ----

function applyOffset(ms: number): void {
  if (!Number.isFinite(ms)) return;
  engine.setOffsetMs(ms);
  refreshControls();
}

detectButton.addEventListener('click', () => {
  syncStatus.textContent = 'Analysiere …';
  detectButton.disabled = true;
  // Let the status text paint before the computation blocks the thread.
  setTimeout(() => {
    const result = engine.detectOffset(Number(maxLagSelect.value));
    if (!result) {
      syncStatus.textContent = 'Die Aufnahmen sind zu kurz für eine automatische Erkennung.';
      confidenceText.textContent = '';
    } else {
      applyOffset(result.offsetMs);
      const later = result.offsetMs >= 0 ? 'B' : 'A';
      const amount = formatMs(Math.abs(result.offsetMs));
      syncStatus.textContent =
        result.confidence >= CONFIDENT
          ? `Synchronisiert: Spur ${later} startet ${amount} später.`
          : `Unsicheres Ergebnis (Spur ${later} ${amount} später). Bitte anhören und im Expertenmodus nachstellen.`;
      confidenceText.textContent = `Sicherheit der Erkennung: ${result.confidence.toFixed(1)} (ab ${CONFIDENT} eindeutig)`;
    }
    refreshControls();
  }, 30);
});

function applyManualOffset(ms: number): void {
  if (!Number.isFinite(ms)) return;
  applyOffset(ms);
  syncStatus.textContent = `Versatz manuell eingestellt: ${formatMs(engine.getOffsetMs())}.`;
}

offsetInput.addEventListener('change', () => applyManualOffset(offsetInput.valueAsNumber));
document.querySelectorAll<HTMLButtonElement>('[data-nudge]').forEach((button) => {
  button.addEventListener('click', () => applyManualOffset(engine.getOffsetMs() + Number(button.dataset.nudge)));
});
$('#offset-reset').addEventListener('click', () => applyManualOffset(0));

// ---- Transport ----

playButton.addEventListener('click', () => {
  if (engine.isPlaying()) engine.pause();
  else void engine.play();
});
stopButton.addEventListener('click', () => {
  engine.pause();
  engine.seek(0);
});
positionInput.addEventListener('input', () => {
  engine.seek((positionInput.valueAsNumber / 1000) * engine.duration());
});
$<HTMLInputElement>('#master').addEventListener('input', (e) => {
  engine.setMasterVolume((e.target as HTMLInputElement).valueAsNumber);
});
document.addEventListener('keydown', (e) => {
  const target = e.target as HTMLElement;
  if (e.code !== 'Space' || ['INPUT', 'BUTTON', 'SELECT'].includes(target.tagName)) return;
  e.preventDefault();
  playButton.click();
});

// ---- Drawing ----

function drawWave(id: TrackId, position: number, total: number): void {
  const canvas = canvases[id];
  const ratio = window.devicePixelRatio || 1;
  const width = Math.round(canvas.clientWidth * ratio);
  const height = Math.round(canvas.clientHeight * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const g = canvas.getContext('2d');
  if (!g) return;
  const style = getComputedStyle(document.documentElement);
  g.clearRect(0, 0, width, height);

  const info = engine.info(id);
  if (info && total > 0) {
    const peaks = info.peaks;
    const buckets = peaks.length / 2;
    const x0 = (engine.delay(id) / total) * width;
    const span = (info.duration / total) * width;
    const mid = height / 2;
    g.fillStyle = style.getPropertyValue(id === 0 ? '--a' : '--b');
    for (let x = Math.max(0, Math.floor(x0)); x < Math.min(width, x0 + span); x++) {
      const from = Math.floor(((x - x0) / span) * buckets);
      const to = Math.max(from + 1, Math.floor(((x + 1 - x0) / span) * buckets));
      let min = 0;
      let max = 0;
      for (let i = Math.max(0, from); i < Math.min(buckets, to); i++) {
        if (peaks[i * 2] < min) min = peaks[i * 2];
        if (peaks[i * 2 + 1] > max) max = peaks[i * 2 + 1];
      }
      const top = mid - max * mid;
      g.fillRect(x, top, 1, Math.max(1, mid - min * mid - top));
    }
  }
  if (total > 0) {
    g.fillStyle = style.getPropertyValue('--text');
    g.fillRect(Math.round((position / total) * (width - ratio)), 0, Math.max(1, ratio), height);
  }
}

function frame(): void {
  const total = engine.duration();
  const position = engine.position();
  if (engine.isPlaying() && total > 0 && position >= total) {
    engine.pause();
    engine.seek(0);
  }
  drawWave(0, position, total);
  drawWave(1, position, total);
  playButton.textContent = engine.isPlaying() ? 'Pause' : 'Wiedergabe';
  if (document.activeElement !== positionInput) {
    positionInput.value = total > 0 ? String(Math.round((position / total) * 1000)) : '0';
  }
  timeOutput.textContent = `${formatTime(position)} / ${formatTime(total)}`;
  requestAnimationFrame(frame);
}

refreshControls();
requestAnimationFrame(frame);
