// Offset estimation between two recordings of the same event (GCC-PHAT).
// Pure computation: no DOM, no audio device, so it stays testable.

/** Sample rate the signals are reduced to before correlating, in Hz. */
export const ANALYSIS_RATE = 8000;

export interface OffsetEstimate {
  /** Delay to apply to track B so both line up, in ms. Negative: delay track A instead. */
  offsetMs: number;
  /** Peak height relative to the correlation noise floor; above ~8 is a clear match. */
  confidence: number;
}

/** Averages `channels` to mono and resamples to `targetRate` by box averaging. */
export function toMono(channels: Float32Array[], sampleRate: number, targetRate: number, maxSeconds: number): Float32Array {
  const step = sampleRate / targetRate;
  const length = Math.min(Math.floor(channels[0].length / step), Math.floor(maxSeconds * targetRate));
  const out = new Float32Array(Math.max(length, 0));
  for (let i = 0; i < length; i++) {
    const from = Math.floor(i * step);
    const to = Math.max(from + 1, Math.floor((i + 1) * step));
    let sum = 0;
    for (const ch of channels) for (let j = from; j < to; j++) sum += ch[j];
    out[i] = sum / ((to - from) * channels.length);
  }
  return out;
}

// In-place iterative radix-2 FFT. `inverse` omits the 1/n scaling.
function fft(re: Float64Array, im: Float64Array, inverse: boolean): void {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const angle = ((inverse ? 2 : -2) * Math.PI) / len;
    const wRe = Math.cos(angle);
    const wIm = Math.sin(angle);
    for (let i = 0; i < n; i += len) {
      let curRe = 1;
      let curIm = 0;
      for (let k = 0; k < len / 2; k++) {
        const a = i + k;
        const b = a + len / 2;
        const tRe = re[b] * curRe - im[b] * curIm;
        const tIm = re[b] * curIm + im[b] * curRe;
        re[b] = re[a] - tRe;
        im[b] = im[a] - tIm;
        re[a] += tRe;
        im[a] += tIm;
        const next = curRe * wRe - curIm * wIm;
        curIm = curRe * wIm + curIm * wRe;
        curRe = next;
      }
    }
  }
}

/**
 * Estimates how far track B has to be delayed to line up with track A.
 * Both inputs are mono at `rate` Hz. Lags beyond `maxLagMs` are not considered.
 */
export function estimateOffset(a: Float32Array, b: Float32Array, rate: number, maxLagMs: number): OffsetEstimate | null {
  if (a.length < rate / 10 || b.length < rate / 10) return null;
  let n = 1;
  while (n < a.length + b.length) n <<= 1;
  const aRe = new Float64Array(n);
  const aIm = new Float64Array(n);
  const bRe = new Float64Array(n);
  const bIm = new Float64Array(n);
  aRe.set(a);
  bRe.set(b);
  fft(aRe, aIm, false);
  fft(bRe, bIm, false);
  // Cross spectrum conj(A) * B with PHAT weighting: keep the phase, drop the magnitude.
  for (let i = 0; i < n; i++) {
    const re = aRe[i] * bRe[i] + aIm[i] * bIm[i];
    const im = aRe[i] * bIm[i] - aIm[i] * bRe[i];
    const mag = Math.hypot(re, im) + 1e-12;
    aRe[i] = re / mag;
    aIm[i] = im / mag;
  }
  fft(aRe, aIm, true);

  // aRe[k] now peaks at the lag k (in samples) by which B's content trails A's.
  const maxLag = Math.min(Math.floor((maxLagMs / 1000) * rate), n / 2 - 1);
  let best = 0;
  let bestValue = -Infinity;
  let sumAbs = 0;
  for (let lag = -maxLag; lag <= maxLag; lag++) {
    const value = aRe[(lag + n) % n];
    sumAbs += Math.abs(value);
    if (value > bestValue) {
      bestValue = value;
      best = lag;
    }
  }
  const floor = sumAbs / (2 * maxLag + 1);
  if (!(floor > 0)) return null;
  // B trailing A by `best` samples means A must wait, i.e. B gets a negative delay.
  return { offsetMs: (-best / rate) * 1000, confidence: bestValue / floor };
}
