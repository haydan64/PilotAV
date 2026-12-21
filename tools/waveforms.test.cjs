const test = require("node:test");
const assert = require("node:assert/strict");
const {waveLevel} = require("../show/web/waveforms.js");

test("peaks stay aligned to source in-point and clip volume", () => {
  const clip = {start:8.4,offset:1,length:2,volume:0.5};
  const data = new Uint8Array(1200);
  data[500] = 255;
  assert.equal(waveLevel(data,clip,0,0.25)[0],0);
  assert.equal(waveLevel(data,clip,0.25,0.255)[0],0.5);
  assert.equal(waveLevel(data,clip,0.255,0.4)[0],0);
  assert.equal(waveLevel(data,clip,0.2,0.3)[0],0.5);
});
test("fades scale both layers and no data beyond file end", () => {
  const clip = {offset:0,length:1,volume:1,fade_in:0.25,fade_out:0.25};
  const data = new Uint8Array(400).fill(255);
  assert.deepEqual(waveLevel(data,clip,0,0.005),[0.01,0.01]);
  assert.deepEqual(waveLevel(data,clip,0.4,0.6),[1,1]);
  assert.ok(waveLevel(data,clip,0.995,1)[0]<0.011);
  assert.deepEqual(waveLevel(data,{...clip,offset:1},0,1),[0,0]);
});
