import test from 'node:test';
import assert from 'node:assert/strict';
import {
  EMPTY_SECONDS,
  MAX_SCALE,
  clampScale,
  clampStartMs,
  clipBox,
  draggedStartMs,
  fitScale,
  followScroll,
  formatStart,
  formatTick,
  layoutWidth,
  msToSeconds,
  overviewScroll,
  overviewWindow,
  rangeSeconds,
  secondsToMs,
  startInputValue,
  startLimitMs,
  tickSpacing,
  ticksBetween,
  timeToX,
  visibleRange,
  xToTime,
  zoomAt,
} from '../src/timeline.ts';

const near = (actual, expected, message) => assert.ok(Math.abs(actual - expected) < 1e-6, message ?? `${actual} ≈ ${expected}`);

test('ms and seconds convert both ways, offsets are whole ms', () => {
  assert.equal(msToSeconds(1500), 1.5);
  assert.equal(secondsToMs(1.5), 1500);
  assert.equal(secondsToMs(0.1204), 120);
  assert.equal(secondsToMs(-0.0006), -1);
  assert.ok(Object.is(secondsToMs(-0.0001), 0), 'no negative zero');
});

const at = (range, scale, pad = 0) => ({ range, scale, pad });

test('visibleRange: from zero to the latest clip end', () => {
  assert.deepEqual(visibleRange([{ start: 0, duration: 100 }, { start: 20, duration: 100 }]), { start: 0, end: 120 });
  assert.deepEqual(visibleRange([{ start: 0, duration: 100 }]), { start: 0, end: 100 });
});

test('visibleRange: a clip that starts before zero extends the range to the left', () => {
  assert.deepEqual(visibleRange([{ start: 0, duration: 100 }, { start: -30, duration: 100 }]), { start: -30, end: 100 });
});

test('visibleRange: a clip that starts late does not pull the start past zero', () => {
  assert.deepEqual(visibleRange([{ start: 90, duration: 50 }]), { start: 0, end: 140 });
});

test('visibleRange: nothing loaded or unusable clips give a default span', () => {
  assert.deepEqual(visibleRange([]), { start: 0, end: EMPTY_SECONDS });
  assert.deepEqual(visibleRange([{ start: 5, duration: 0 }, { start: Number.NaN, duration: 10 }]), { start: 0, end: EMPTY_SECONDS });
});

test('fitScale: the whole range in the given width, less the padding', () => {
  assert.equal(fitScale({ start: 0, end: 100 }, 500), 5);
  assert.equal(fitScale({ start: -50, end: 150 }, 600), 3);
  assert.equal(fitScale({ start: 0, end: 100 }, 520, 10), 5);
  assert.equal(rangeSeconds({ start: -50, end: 150 }), 200);
  assert.equal(fitScale({ start: 0, end: 100 }, 0), 1, 'no width yet: any sane scale');
  assert.equal(fitScale({ start: 0, end: 100 }, 20, 10), 1, 'no room between the paddings');
});

test('layoutWidth: at the fitting scale exactly the given width', () => {
  const range = { start: -30, end: 6843.2 };
  near(layoutWidth(at(range, fitScale(range, 622, 12), 12)), 622);
  assert.equal(layoutWidth(at({ start: 0, end: 100 }, 200, 12)), 20024);
});

test('clampScale: never further out than fit, never closer than the maximum', () => {
  assert.equal(clampScale(0.01, 0.5), 0.5);
  assert.equal(clampScale(10, 0.5), 10);
  assert.equal(clampScale(5000, 0.5), MAX_SCALE);
  assert.equal(clampScale(Number.NaN, 0.5), 0.5);
});

test('clampScale: a file so short that fitting is closer than the maximum stays fitted', () => {
  assert.equal(clampScale(100, 400), 400);
  assert.equal(clampScale(900, 400), 400);
});

test('timeToX and xToTime are inverse', () => {
  const layout = at({ start: -10, end: 90 }, 4);
  assert.equal(timeToX(-10, layout), 0);
  assert.equal(timeToX(0, layout), 40);
  assert.equal(timeToX(15, layout), 100);
  assert.equal(xToTime(100, layout), 15);
  const padded = at({ start: -10, end: 90 }, 7.3, 12);
  assert.equal(timeToX(-10, padded), 12, 'the range starts after the padding');
  for (const time of [-10, 0, 0.123, 42, 90]) near(xToTime(timeToX(time, padded), padded), time);
});

test('the padding stays the same number of pixels at every zoom', () => {
  const range = { start: 0, end: 7200 };
  for (const scale of [0.08, 1, 200]) assert.equal(timeToX(0, at(range, scale, 12)), 12, `scale ${scale}`);
});

test('clipBox: left edge at the start position, as wide as the file is long', () => {
  const layout = at({ start: 0, end: 200 }, 2);
  assert.deepEqual(clipBox({ start: 0, duration: 100 }, layout), { left: 0, width: 200 });
  assert.deepEqual(clipBox({ start: 90, duration: 100 }, layout), { left: 180, width: 200 });
  assert.deepEqual(clipBox({ start: -5, duration: 10 }, at({ start: -5, end: 100 }, 2, 12)), { left: 12, width: 20 });
  assert.equal(clipBox({ start: 0, duration: -3 }, layout).width, 0);
});

test('tickSpacing: coarse when a film fits, fine when zoomed in', () => {
  // A two-hour film in about 900 px: labels every ten minutes.
  assert.deepEqual(tickSpacing(900 / 7200), { major: 600, minor: 120 });
  // In about 600 px ten minutes would be too close, so every 15 minutes.
  assert.deepEqual(tickSpacing(600 / 7200), { major: 900, minor: 300 });
  assert.deepEqual(tickSpacing(1), { major: 120, minor: 30 });
  assert.deepEqual(tickSpacing(64), { major: 1, minor: 0.2 });
  assert.deepEqual(tickSpacing(MAX_SCALE), { major: 0.5, minor: 0.1 });
});

test('tickSpacing: labels are never closer than asked for, minor divides major', () => {
  for (const scale of [0.001, 0.01, 0.08, 0.5, 3, 17, 90, 200]) {
    const { major, minor } = tickSpacing(scale, 64);
    if (major < 86400) assert.ok(major * scale >= 64, `scale ${scale}`);
    near(Math.round(major / minor) * minor, major, `scale ${scale}`);
  }
  assert.equal(tickSpacing(0.00001).major, 86400, 'falls back to the coarsest step');
});

test('ticksBetween: only the asked window, majors on multiples of the major step', () => {
  const ticks = ticksBetween(at({ start: 0, end: 7200 }, 1), 100, 400, { major: 120, minor: 30 });
  assert.deepEqual(ticks.map((tick) => tick.time), [120, 150, 180, 210, 240, 270, 300, 330, 360, 390]);
  assert.deepEqual(ticks.filter((tick) => tick.major).map((tick) => tick.time), [120, 240, 360]);
  assert.equal(ticks[0].x, 120);
});

test('ticksBetween: stays inside the range and handles negative times', () => {
  const ticks = ticksBetween(at({ start: -3, end: 4 }, 100, 12), -500, 5000, { major: 1, minor: 0.5 });
  assert.deepEqual(ticks.map((tick) => tick.time), [-3, -2.5, -2, -1.5, -1, -0.5, 0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5, 4]);
  assert.deepEqual(ticks.filter((tick) => tick.major).map((tick) => tick.time), [-3, -2, -1, 0, 1, 2, 3, 4]);
  assert.ok(ticks.every((tick) => !Object.is(tick.time, -0)));
  assert.equal(ticks[0].x, 12, 'no tick in the padding');
  assert.equal(ticks[6].x, 312);
});

test('ticksBetween: tenths do not drift', () => {
  const ticks = ticksBetween(at({ start: 0, end: 4000 }, 200), 700000, 700100, { major: 0.5, minor: 0.1 });
  assert.deepEqual(ticks.map((tick) => tick.time), [3500, 3500.1, 3500.2, 3500.3, 3500.4, 3500.5]);
  assert.deepEqual(ticks.map((tick) => tick.major), [true, false, false, false, false, true]);
});

test('formatTick', () => {
  assert.equal(formatTick(0, 600), '0:00');
  assert.equal(formatTick(600, 600), '10:00');
  assert.equal(formatTick(5400, 900), '1:30:00');
  assert.equal(formatTick(125, 5), '2:05');
  assert.equal(formatTick(1.5, 0.5), '0:01,5');
  assert.equal(formatTick(3500, 0.5), '58:20,0');
  assert.equal(formatTick(-30, 10), '−0:30');
  assert.equal(formatTick(-0.5, 0.5), '−0:00,5');
});

test('zoomAt: the time under the pointer stays under the pointer', () => {
  const before = at({ start: -20, end: 1000 }, 2, 12);
  const scrollLeft = 300;
  const anchorX = 150;
  const timeBefore = xToTime(scrollLeft + anchorX, before);
  const after = zoomAt(before, 4, anchorX, scrollLeft, 0.5);
  assert.equal(after.scale, 8);
  near(xToTime(after.scrollLeft + anchorX, { ...before, scale: after.scale }), timeBefore);
});

test('zoomAt: stops at fit and at the maximum', () => {
  const layout = at({ start: 0, end: 1000 }, 1);
  assert.deepEqual(zoomAt(layout, 0.01, 200, 500, 0.5), { scale: 0.5, scrollLeft: 150 });
  assert.equal(zoomAt({ ...layout, scale: 150 }, 10, 0, 0, 0.5).scale, MAX_SCALE);
  assert.equal(zoomAt({ ...layout, scale: 0.5 }, 0.5, 400, 0, 0.5).scrollLeft, 0, 'never scrolls before the start');
});

test('followScroll: leaves a visible playhead alone, turns the page otherwise', () => {
  assert.equal(followScroll(500, 400, 600), 400);
  assert.equal(followScroll(400, 400, 600), 400);
  assert.equal(followScroll(1000, 400, 600), 400);
  assert.equal(followScroll(1001, 400, 600), 941);
  assert.equal(followScroll(100, 400, 600), 40);
  assert.equal(followScroll(20, 400, 600), 0);
  assert.equal(followScroll(999, 400, 0), 400, 'no width yet');
});

test('overviewWindow: the part in view as a share of the whole', () => {
  assert.deepEqual(overviewWindow(0, 600, 600), { left: 0, width: 1 }, 'everything fits');
  assert.deepEqual(overviewWindow(0, 600, 500), { left: 0, width: 1 }, 'more room than content');
  assert.deepEqual(overviewWindow(0, 0, 0), { left: 0, width: 1 }, 'no size yet');
  assert.deepEqual(overviewWindow(600, 600, 2400), { left: 0.25, width: 0.25 });
  assert.deepEqual(overviewWindow(1800, 600, 2400), { left: 0.75, width: 0.25 });
  assert.deepEqual(overviewWindow(5000, 600, 2400), { left: 0.75, width: 0.25 }, 'never past the end');
  assert.deepEqual(overviewWindow(-40, 600, 2400), { left: 0, width: 0.25 });
});

test('overviewScroll: where to scroll when the window is dragged', () => {
  assert.equal(overviewScroll(0.25, 600, 2400), 600);
  assert.equal(overviewScroll(0, 600, 2400), 0);
  assert.equal(overviewScroll(0.9, 600, 2400), 1800, 'stops at the end');
  assert.equal(overviewScroll(-0.3, 600, 2400), 0);
  assert.equal(overviewScroll(0.5, 600, 600), 0, 'nothing to scroll');
  assert.equal(overviewScroll(Number.NaN, 600, 2400), 0);
  // Dragging and reading back agree.
  const scrollLeft = overviewScroll(0.4, 500, 4000);
  assert.equal(overviewWindow(scrollLeft, 500, 4000).left, 0.4);
});

test('startLimitMs: as far as the longest file is long', () => {
  assert.equal(startLimitMs([6843.2, 120, null]), 6843200);
  assert.equal(startLimitMs([0.0004]), 1);
  assert.equal(startLimitMs([null, null]), 3600000);
  assert.equal(startLimitMs([]), 3600000);
});

test('clampStartMs: whole ms within the limit', () => {
  assert.equal(clampStartMs(120.4, 5000), 120);
  assert.equal(clampStartMs(-120.6, 5000), -121);
  assert.equal(clampStartMs(9000, 5000), 5000);
  assert.equal(clampStartMs(-9000, 5000), -5000);
  assert.equal(clampStartMs(Number.NaN, 5000), 0);
  assert.ok(Object.is(clampStartMs(-0.2, 5000), 0), 'no negative zero');
});

test('draggedStartMs: pixels become ms at the current zoom', () => {
  assert.equal(draggedStartMs(0, 50, 100, 60000), 500);
  assert.equal(draggedStartMs(90000, -25, 100, 600000), 89750);
  assert.equal(draggedStartMs(0, 3, 200, 60000), 15, '3 px at the closest zoom');
  assert.equal(draggedStartMs(0, 100, 0.1, 6843200), 1000000);
  assert.equal(draggedStartMs(0, 100000, 0.1, 6843200), 6843200, 'stops at the limit');
  assert.equal(draggedStartMs(0, -100000, 0.1, 6843200), -6843200);
});

test('formatStart: seconds with three decimals and a decimal comma', () => {
  assert.equal(formatStart(0), '0,000 s');
  assert.equal(formatStart(120), '0,120 s');
  assert.equal(formatStart(90000), '90,000 s');
  assert.equal(formatStart(-1500), '−1,500 s');
  assert.equal(formatStart(1234567), '1234,567 s');
  assert.equal(formatStart(-0.2), '0,000 s');
});

test('startInputValue: what a number input takes', () => {
  assert.equal(startInputValue(0), '0.000');
  assert.equal(startInputValue(120), '0.120');
  assert.equal(startInputValue(-1500), '-1.500');
  assert.equal(startInputValue(-0.2), '0.000');
  assert.equal(secondsToMs(Number(startInputValue(89750))), 89750);
});
