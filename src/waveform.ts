// The waveform inside a clip: reading the peaks the backend sends and fitting
// them to the pixels of the part of the clip that is in view.

/** Reads base64 of one byte per peak: 0 silent, 255 full. */
export function decodePeaks(base64: string): Uint8Array {
  const text = atob(base64);
  const peaks = new Uint8Array(text.length);
  for (let index = 0; index < text.length; index++) peaks[index] = text.charCodeAt(index);
  return peaks;
}

/** The part of a clip that is in view, in pixels from the clip's left edge. */
export interface VisiblePart {
  left: number;
  width: number;
}

/**
 * Which part of a clip lies in the view. `clipLeft` and `viewLeft` are in the
 * same coordinates. `margin` widens the view on both sides, so that a little
 * scrolling shows something before the next drawing. `null` if nothing shows.
 */
export function visiblePart(
  clipLeft: number,
  clipWidth: number,
  viewLeft: number,
  viewWidth: number,
  margin = 0,
): VisiblePart | null {
  const from = Math.max(clipLeft, viewLeft - margin);
  const to = Math.min(clipLeft + clipWidth, viewLeft + viewWidth + margin);
  if (!(to > from)) return null;
  return { left: Math.floor(from - clipLeft), width: Math.ceil(to - from) };
}

/**
 * One height per pixel column, 0 to 1: the loudest peak of the time the
 * column covers. `startSeconds` is the time at the left edge of the first
 * column, `scale` is in pixels per second. Columns past the end stay at 0.
 */
export function columnHeights(
  peaks: Uint8Array,
  bucketMs: number,
  startSeconds: number,
  scale: number,
  columns: number,
): Float32Array {
  const heights = new Float32Array(Math.max(0, columns));
  if (!(scale > 0) || !(bucketMs > 0)) return heights;
  const bucketsPerPixel = 1000 / bucketMs / scale;
  const first = (startSeconds * 1000) / bucketMs;
  for (let column = 0; column < heights.length; column++) {
    const from = Math.max(0, Math.floor(first + column * bucketsPerPixel));
    // At least one bucket, so that a column narrower than a bucket shows it.
    const to = Math.min(peaks.length, Math.max(from + 1, Math.ceil(first + (column + 1) * bucketsPerPixel)));
    let peak = 0;
    for (let bucket = from; bucket < to; bucket++) {
      if (peaks[bucket] > peak) peak = peaks[bucket];
    }
    heights[column] = shown(peak / 255);
  }
  return heights;
}

/**
 * Quiet sound drawn to scale would be a hairline: speech in a film rarely
 * passes a quarter of full level. The root lifts it without flattening the loud parts.
 */
export function shown(level: number): number {
  return Math.sqrt(Math.min(Math.max(level, 0), 1));
}
