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

const { snapTrim } = require("../show/web/keys.js");
const show = {
  tracks: [{ clips: [clip] }],
  markers: [{ time: 5.125 }],
  position: 7.375,
};
for (const point of [5.125, 7.375]) {
  const raw = point + 0.08;
  for (const offset of [0, 2]) {
    const opts = { length: 2, exclude: clip };
    assert.deepEqual(snapTimeline(show, raw - offset, 48, opts), {
      start: point - offset,
      edge: point,
    });
    assert.equal(
      snapTimeline(show, raw - offset, 48, { ...opts, bypass: true }).edge,
      null,
    );
  }
  assert.equal(snapTimeline(show, raw, 48, { scene: true }).start, point);
  assert.equal(snapTimeline(show, raw, 48, { marker: true }).edge, null);
  for (const side of ["left", "right"]) {
    const snapped = snapTrim(show, 0, 0, side, raw, 48, false);
    const at = (c) => (side === "left" ? c.start : c.start + c.length);
    assert.equal(snapped.guide, point);
    assert.equal(at(snapped.clip), point);
    const free = snapTrim(show, 0, 0, side, raw, 48, true);
    assert.equal(free.guide, null);
    assert.equal(at(free.clip), raw);
  }
}
assert.equal(
  snapTrim({ ...show, position: 4 }, 0, 0, "right", 4.03, 48, false).guide,
  null,
);
assert.equal(
  snapTrim({ ...show, position: 9 }, 0, 0, "left", 8.98, 48, false).guide,
  null,
);
assert.equal(
  snapTrim({ ...show, position: 5.19 }, 0, 0, "left", 5.18, 48, false).guide,
  5.19,
);

const withPlayback = {
  ...timeline,
  playback: [{ clips: [{ start: 44, length: 6 }] }],
};
assert.equal(snapTimeline(withPlayback, 50.1, 48, { marker: true }).edge, 50);
assert.equal(snapTimeline(withPlayback, 42.1, 48, { length: 2 }).start, 42);
assert.equal(
  snapTimeline(withPlayback, 42.1, 48, { length: 2, bypass: true }).start,
  42.1,
);
assert.equal(
  snapTimeline(withPlayback, 44.1, 48, {
    exclude: withPlayback.playback[0].clips[0],
  }).edge,
  null,
);

const { previewPoints } = require("../show/web/keys.js");
const intensity = [
  { time: 0, value: 0 },
  { time: 342, value: 0 },
  { time: 342.125, value: 100, curve: "Hold" },
  { time: 342.25, value: 0 },
];
for (const zoom of [4, 40, 256]) {
  const points = previewPoints({ intensity }, 12, 360, zoom);
  assert.deepEqual(
    points.map(({ x, values }) => [x / zoom, values.intensity]),
    [[0, 0], [330, 0], [330.125, 100], [330.25, 100], [330.25, 0], [360, 0]],
  );
}
const red = [{ time: 342, value: 0, curve: "Smooth" }, { time: 342.5, value: 100 }];
const mixed = previewPoints({ intensity, red }, 342.0625, 0.25, 256);
assert.equal(mixed[0].values.intensity, 50);
assert.equal(mixed.find((p) => p.x === 16).values.red, 15.625);
assert.deepEqual(mixed.filter((p) => p.x === 48).map((p) => p.values), [
  { intensity: 100, red: 50 },
  { intensity: 0, red: 50 },
]);
assert.equal(previewPoints({ intensity }, 342.25, 1, 10)[0].values.intensity, 0);

const { parameterGroups } = require("../show/web/keys.js");
assert.deepEqual(
  parameterGroups(["intensity", "red", "green", "blue", "white", "pan", "tilt", "focus", "shutter", "zoom"]),
  [
    ["intensity", ["intensity"]],
    ["Color", ["red", "green", "blue", "white"]],
    ["Position", ["pan", "tilt"]],
    ["Lens", ["zoom", "focus"]],
    ["shutter", ["shutter"]],
  ],
);
assert.deepEqual(parameterGroups(["white", "pan", "zoom"]), [
  ["white", ["white"]], ["pan", ["pan"]], ["zoom", ["zoom"]],
]);

const { changeRange, placeSet } = require("../show/web/keys.js");
assert.equal(changeRange(sample, 2, 3, null).intensity.length, 4);
assert.throws(() => changeRange(sample, 2, 3, 1), /collide/);
assert.throws(() => changeRange(sample, 0, 1, -1), /zero/);
assert.equal(changeRange(sample, 2, 3, .25).pan[0].time, 3.25);
assert.equal(sample.pan[0].time, 3);
const set = [[1, {start: 5}, "B"], [0, {start: 2}, "A"]];
assert.deepEqual(placeSet(set, 9, [{target:"A"},{target:"B"}]).map(([,c])=>c.start), [12,9]);
assert.throws(() => placeSet(set, 9, []), /targets/);

const {editPoints}=require("../show/web/keys.js");
const ids=new Set([1,3]);
assert.deepEqual(editPoints(sample.intensity,ids,null).map(k=>k.time),[0,2,4,5]);
assert.throws(()=>editPoints(sample.intensity,ids,k=>({...k,time:k.time+1})),/collide/);
assert.equal(editPoints(sample.intensity,ids,k=>({...k,value:k.value+1}))[3].value,31);
assert.equal(sample.intensity[3].value,30);

const {timebase, frameLabel, parseLabel} = require("../show/web/keys.js");
assert.equal(frameLabel(1800,"29.97 DF"),"00:01:00;02");
assert.equal(frameLabel(17982,"29.97 DF"),"00:10:00;00");
assert.equal(frameLabel(107892,"29.97 DF"),"01:00:00;00");
assert.equal(frameLabel(3600,"59.94 DF"),"00:01:00;04");
assert.equal(parseLabel("00:01:00;03","59.94 DF"),null);
assert.equal(parseLabel("00:00:00:24","24"),null);
assert.equal(parseLabel("00:00:01:00"),30);
for (const rate of ["23.976","24","25","29.97","29.97 DF","30","50","59.94","59.94 DF","60"]) {
  const n=timebase(rate).nominal;
  for (let m=0;m<150;m++)
    for (let i=-5;i<=5;i++) {
      const frame=Math.max(0,m*n*60+i);
      assert.equal(parseLabel(frameLabel(frame,rate),rate),frame);
    }
}
