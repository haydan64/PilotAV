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
