const test = require("node:test");
const assert = require("node:assert/strict");
const { suggestCue, lightingState } = require("../show/web/timeline-cues.js");
test("timeline cue numbering starts at zero and interpolates between markers", () => {
  assert.equal(suggestCue([], 0), 0);
  const cues = [
    { time: 0, number: 0 },
    { time: 6, number: 1 },
  ];
  assert.equal(suggestCue(cues, 3), 0.5);
  assert.equal(suggestCue(cues, 8), 2);
  assert.equal(suggestCue([...cues, { time: 8, number: 0.5 }], 3), 2);
});

test("capture overlays only released and stopped timelines", () => {
  for (const status of ["Released", "Stopped", "Playing", "Holding"]) {
    assert.equal(lightingState(status, false), status);
    assert.equal(lightingState(status, true),
      ["Playing", "Holding"].includes(status) ? status : "Captured");
  }
});
