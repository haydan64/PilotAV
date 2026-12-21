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

// Trimming reveals the original source again when pulled back out. Beyond
// source zero, shift lighting keys together to hold the initial value.
function trimBounds(clips, j, edge) {
  const clip = clips[j],
    previous = clips[j - 1],
    minLength = Math.min(0.01, clip.length);
  return edge === "right"
    ? { min: clip.start + minLength, max: clips[j + 1]?.start ?? Infinity }
    : {
        min: previous ? previous.start + previous.length : 0,
        max: clip.start + clip.length - minLength,
      };
}
function resizeClip(clips, j, edge, at) {
  const clip = clips[j],
    end = clip.start + clip.length;
  const { min, max } = trimBounds(clips, j, edge);
  const start = Math.min(max, Math.max(min, at));
  if (edge === "right") return { ...clip, length: start - clip.start };
  const offset = clip.offset + (start - clip.start);
  let keys = clip.keys;
  if (offset < 0)
    keys = Object.fromEntries(
      Object.entries(keys).map(([p, list]) => [
        p,
        list.map((k) => ({ ...k, time: k.time - offset })),
      ]),
    );
  return {
    ...clip,
    start,
    offset: Math.max(0, offset),
    length: end - start,
    ...(offset < 0 && clip.effects
      ? {
          effects: clip.effects.map((f) => ({ ...f, start: f.start - offset })),
        }
      : {}),
    keys,
  };
}

function setGraphKey(clip, param, which, time, value) {
  const list = [...(clip.keys[param] || [])];
  const local =
    clip.offset + Math.max(0, Math.min(clip.length, time - clip.start));
  const key = which ?? list.findIndex((k) => Math.abs(k.time - local) < 1e-7);
  const point = { time: local, value, curve: list[key]?.curve ?? "Linear" };
  if (key < 0) list.push(point);
  else {
    point.time = Math.max(
      list[key - 1]?.time + 1e-7 || 0,
      Math.min(local, list[key + 1] ? list[key + 1].time - 1e-7 : Infinity),
    );
    list[key] = point;
  }
  list.sort((a, b) => a.time - b.time);
  return { ...clip, keys: { ...clip.keys, [param]: list } };
}
if (typeof module !== "undefined")
  Object.assign(module.exports, { resizeClip, setGraphKey });

// A clip may butt up to neighbours in its own lane. Across lanes either
// edge can line up with either edge. A marker has only one moving point.
function snapTimeline(
  timeline,
  raw,
  zoom,
  {
    length = 0,
    destination,
    player,
    exclude,
    bypass = false,
    scene = false,
    marker = false,
    min = 0,
    max = Infinity,
  } = {},
) {
  let start = raw,
    edge = null,
    limit = 9 / zoom;
  if (bypass) return { start, edge };
  function consider(at, offset) {
    const candidate = at - offset,
      distance = Math.abs(raw - candidate);
    if (candidate >= min && candidate <= max && distance < limit) {
      start = candidate;
      edge = at;
      limit = distance;
    }
  }
  function lane(track, same) {
    for (const c of track.clips) {
      if (c === exclude) continue;
      const end = c.start + c.length;
      consider(c.start, length);
      consider(end, 0);
      if (!same && length) {
        consider(c.start, 0);
        consider(end, length);
      }
    }
  }
  function point(at) {
    consider(at, 0);
    if (length) consider(at, length);
  }
  // Markers are dragged against clips only. Never attract a moving marker to itself.
  if (!marker) {
    if (Number.isFinite(timeline.position)) point(timeline.position);
    for (const cue of timeline.markers ?? []) point(cue.time);
  }
  const local = timeline.tracks[destination];
  if (local) lane(local, true);
  for (const track of timeline.tracks) if (track !== local) lane(track, false);
  for (const [i, tr] of (timeline.playback || []).entries())
    lane(tr, i === player);
  if (timeline.media) lane({ clips: timeline.media }, false);
  // OBS scenes run to the next scene. The final scene has no fixed end.
  if (!scene) for (const c of timeline.obs_track?.clips ?? []) point(c.start);
  return { start, edge };
}
function snapTrim(timeline, track, j, edge, raw, zoom, bypass) {
  const clips = timeline.tracks[track].clips;
  const snap = snapTimeline(timeline, raw, zoom, {
    destination: track,
    exclude: clips[j],
    bypass,
    ...trimBounds(clips, j, edge),
  });
  return { clip: resizeClip(clips, j, edge, snap.start), guide: snap.edge };
}
if (typeof module !== "undefined")
  Object.assign(module.exports, { snapTimeline, snapTrim });
