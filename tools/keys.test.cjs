const assert = require("node:assert/strict");
const { copyRange, pasteRange, oscillator } = require("../show/web/keys.js");
const sample = {
  pan: [{ time: 3, value: 5 }],
  intensity: [0, 1, 2, 3, 4, 5].map((time) => ({
    time,
    value: time * 10,
    curve: "Hold",
  })),
};
const buffer = copyRange(sample, 0, 2);
const result = pasteRange(sample, buffer, 2);
assert.deepEqual(
  result.intensity.map((k) => k.value),
  [0, 10, 0, 10, 20, 50],
);
assert.deepEqual(result.pan, sample.pan);
assert.equal(sample.intensity[2].value, 20);
assert.equal(oscillator("Strobe", 1, 2).keys.intensity[1].time, 0.5);
assert.equal(oscillator("Pulse", 0, 2), null);

const { resizeClip, setGraphKey } = require("../show/web/keys.js");
const clip = { start: 4, offset: 1, length: 5, keys: sample };
const extended = resizeClip([clip], 0, "left", 1);
assert.equal(extended.offset, 0);
assert.equal(extended.length, 8);
assert.equal(extended.keys.pan[0].time, 5);
assert.equal(clip.keys.pan[0].time, 3);
const trimmed = resizeClip([clip], 0, "left", 6);
assert.equal(trimmed.offset, 3);
assert.deepEqual(resizeClip([trimmed], 0, "left", 4), clip);
assert.equal(resizeClip([clip, { start: 11 }], 0, "right", 15).length, 7);
assert.equal(
  resizeClip([{ start: 1, length: 2 }, clip], 1, "left", 0).start,
  3,
);
const drawn = setGraphKey(clip, "red", null, 5, 67);
assert.deepEqual(drawn.keys.red, [{ time: 2, value: 67, curve: "Linear" }]);
assert.equal(setGraphKey(drawn, "red", 0, 22, 87).keys.red[0].time, 6);
assert.equal(
  setGraphKey(clip, "intensity", 2, 5.2, 90).keys.intensity[2].curve,
  "Hold",
);
assert.equal(setGraphKey(clip, "pan", null, 6, 20).keys.pan.length, 1);

const { snapTimeline } = require("../show/web/keys.js");
const first = { start: 1, length: 8 },
  other = { start: 14, length: 2 };
const timeline = {
  tracks: [{ clips: [first, other] }, { clips: [{ start: 20, length: 4 }] }],
  obs_track: { clips: [{ start: 31 }] },
};
const move = (time, opts = {}, zoom = 48) =>
  snapTimeline(timeline, time, zoom, { destination: 0, length: 2, ...opts });
assert.equal(move(9.14).start, 9);
assert.equal(move(9.14, { bypass: true }).start, 9.14);
assert.equal(move(11.91).start, 12);
assert.equal(move(9.14, {}, 100).start, 9.14);
assert.equal(move(9.14, { exclude: first }).start, 9.14);
assert.equal(move(1.1).edge, null); // never align starts within the same lane
for (const [raw, start, edge] of [
  [19.91, 20, 20],
  [17.9, 18, 20],
  [24.07, 24, 24],
  [22.1, 22, 24],
  [28.9, 29, 31],
]) {
  assert.deepEqual(move(raw), { start, edge });
  assert.deepEqual(move(raw, { bypass: true }), { start: raw, edge: null });
}
assert.equal(move(1.1, { destination: 1, exclude: first }).edge, null);
assert.equal(move(1.1, { destination: 1 }).start, 1);
for (const edge of [1, 9, 14, 16, 20, 24, 31]) {
  assert.deepEqual(snapTimeline(timeline, edge + 0.05, 48), {
    start: edge,
    edge,
  });
  assert.equal(
    snapTimeline(timeline, edge + 0.05, 48, { bypass: true }).edge,
    null,
  );
}
assert.equal(snapTimeline(timeline, 31.1, 48, { scene: true }).edge, null);
assert.equal(snapTimeline(timeline, 23.9, 48, { scene: true }).start, 24);
assert.equal(snapTimeline(timeline, 0, 48, { length: 20.1 }).start, 0);
