const test = require("node:test");
const assert = require("node:assert/strict");
const { brushLibrary, brushClip } = require("../show/web/brush.js");
const settings = {
  low: 10,
  high: 85,
  phase: 0,
  spread: 0,
  frequency: 1,
  param: "intensity",
  tool: "effect",
};
test("keyframe presets add bounded chronological keys", () => {
  for (const preset of Object.keys(brushLibrary.key)) {
    const { keys } = brushClip(2, 3.4, { ...settings, preset, tool: "key" });
    assert.equal(keys.intensity[0].time, 0);
    assert.equal(keys.intensity.at(-1).time, 3.4);
    keys.intensity.forEach((k, i, list) => {
      assert.ok(!i || k.time > list[i - 1].time);
      assert.ok(k.value >= 10 && k.value <= 85);
    });
  }
});
const { effectValues } = require("../show/web/brush.js");
test("long effect strokes store formulas and no keyframes", () => {
  for (const preset of brushLibrary.effect) {
    const clip = brushClip(0, 3600, { ...settings, preset });
    assert.deepEqual(Object.keys(clip.keys), []);
    assert.equal(clip.effects.length, 1);
    for (const value of Object.values(effectValues(clip.effects[0], 30.456)))
      assert.ok(value >= 10 && value <= 85);
  }
  assert.throws(() =>
    brushClip(0, 1, { ...settings, low: 110, preset: "Pulse" }),
  );
});
test("strobe preview repeats once per second", () => {
  const fx = brushClip(0, 1, { ...settings, preset: "Strobe" }).effects[0];
  assert.deepEqual(
    [0, 0.5, 1].map((t) => effectValues(fx, t).intensity),
    [85, 10, 85],
  );
});

test("merged effects follow supported channels and match engine levels", () => {
  const rgbw = ["red", "green", "blue", "white"];
  const movement = ["pan", "tilt"];
  const lens = ["zoom", "focus"];
  for (const [preset, members, levels] of [
    ["Sunset", rgbw, [90, 40, 24]],
    ["Aurora", rgbw, [24, 90, 70]],
    ["White bloom", rgbw, [50, 34, 20, 15]],
    ["Figure eight", movement, [50, 50]],
    ["Diagonal sweep", movement, [50, 50]],
    ["Lens breathe", lens, [50, 50]],
    ["Zoom counterfocus", lens, [50, 50]],
  ]) {
    const clip = brushClip(0, 3, { ...settings, members, preset, high: 90 });
    const result = effectValues(clip.effects[0], 0.25);
    assert.deepEqual(Object.keys(result), members.slice(0, levels.length));
    assert.deepEqual(Object.values(result).map(Math.round), levels);
  }
  const pulse = brushClip(0, 3, { ...settings, members: rgbw, preset: "Pulse" });
  assert.deepEqual(pulse.effects.map((fx) => fx.param), rgbw);
  assert.throws(() => brushClip(0, 3, {
    ...settings, members: movement, preset: "White bloom",
  }), /needs red/);
});

test("group spread follows the requested order and preserves the clip window", () => {
  for (const [order, peak] of [
    ["Forward", [0]], ["Reverse", [4]], ["Center out", [2]], ["Edges in", [0, 4]],
  ]) {
    const clip = brushClip(0, 2, { ...settings, preset: "Sine", spread: 360, order });
    const fx = { ...clip.effects[0], length: 2 };
    const ids = [0, 1, 2, 3, 4];
    assert.deepEqual(ids.filter((i) => effectValues(fx, 0.5, i, 5).intensity === 85), peak);
    for (const i of ids) assert.deepEqual(effectValues(fx, 2, i, 5), {});
  }
});

test("mirror fans oppose partners, double sweeps repeat at the midpoint", () => {
  const wave = { ...settings, preset: "Sine", start: 0, frequency: 1 };
  for (const order of ["Mirror out", "Mirror in"]) {
    for (const spread of [0, 360]) {
      const fx = { ...wave, order, spread };
      for (let i = 0; i < 4; i++) {
        const sum = [i, 7 - i].reduce((v, j) => v + effectValues(fx, 0.3, j, 8).intensity, 0);
        assert.ok(Math.abs(sum - fx.low - fx.high) < 1e-8);
      }
    }
  }
  const fx = brushClip(0, 2, { ...wave, spread: 720 }).effects[0];
  assert.equal(effectValues(fx, 0.5, 0, 8).intensity, effectValues(fx, 0.5, 4, 8).intensity);
});
