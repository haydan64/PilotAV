"use strict";
function copyRange(params, start, end) {
  const keys = Object.create(null);
  for (const [name, list] of Object.entries(params)) {
    const part = list
      .filter((k) => k.time >= start && k.time <= end)
      .map((k) => ({ ...k, time: k.time - start }));
    if (part.length) keys[name] = part;
  }
  return Object.keys(keys).length ? { keys, length: end - start } : null;
}
function pasteRange(params, buffer, start) {
  const out = Object.assign(Object.create(null), params);
  for (const [name, list] of Object.entries(buffer.keys)) {
    const keep = (out[name] || []).filter(
      (k) => k.time < start || k.time > start + buffer.length,
    );
    out[name] = keep
      .concat(list.map((k) => ({ ...k, time: start + k.time })))
      .sort((a, b) => a.time - b.time);
  }
  return out;
}
function oscillator(effect, hz, length) {
  if (!(hz > 0 && hz <= 20 && length > 0 && hz * length <= 256)) return null;
  const intensity = [];
  for (let i = 0; i <= length * hz * 2; i++) {
    intensity.push({
      time: i / (hz * 2),
      value: i % 2 ? 0 : 100,
      curve: effect === "Strobe" ? "Hold" : "Smooth",
    });
  }
  return { keys: { intensity }, length };
}
if (typeof module !== "undefined")
  module.exports = { copyRange, pasteRange, oscillator };
