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
function editPoints(list, selected, change) {
  const out = [];
  for (const [i,point] of list.entries()) {
    if (!selected.has(i)) out.push(point);
    else if (change) {
      const k = change(point);
      if (!Number.isFinite(k.time) || k.time < 0 || !(k.value>=0 && k.value<=100))
        throw Error("Key is outside the source or level range");
      out.push(k);
    }
  }
  out.sort((a,b) => a.time-b.time);
  if (out.some((k,i) => i && k.time-out[i-1].time<1e-7))
    throw Error("Keyframes would collide");
  return out;
}
function changeRange(keys, from, to, delta) {
  if (!(from >= 0 && to >= from)) throw Error("Check From and To");
  const result = Object.create(null);
  let touched = false;
  for (const [name, list] of Object.entries(keys)) {
    const next = [];
    for (const k of list) {
      if (k.time < from || k.time > to) next.push(k);
      else {
        touched = true;
        if (delta !== null) next.push({ ...k, time: k.time + delta });
      }
    }
    next.sort((a, b) => a.time - b.time);
    if (next.some((k, i) => !Number.isFinite(k.time) || k.time < 0 ||
        (i && k.time - next[i-1].time < 1e-7)))
      throw Error("Keys would collide or move before source zero");
    if (next.length) result[name] = next;
  }
  if (!touched) throw Error("No keys in range");
  return result;
}

function placeSet(entries, at, tracks) {
  const first = Math.min(...entries.map(([, clip]) => clip.start));
  return entries.map(([i, clip, target]) => {
    if (!tracks[i] || tracks[i].target !== target)
      throw Error("Track targets changed. Copy the selection again");
    return [i, { ...clip, start: at + (clip.start - first) }];
  });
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
  module.exports = { editPoints, changeRange, placeSet, copyRange, pasteRange, oscillator };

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

function interpolate(a, t, before = false) {
  if (!a?.length) return 100;
  let i = 0,
    hi = a.length;
  while (i < hi) {
    const mid = Math.floor((i + hi) / 2);
    if (a[mid].time < t || (!before && a[mid].time === t)) i = mid + 1;
    else hi = mid;
  }
  if (i === a.length) return a.at(-1).value;
  if (!i) return a[0].value;
  const x = a[i - 1],
    y = a[i],
    w = (t - x.time) / (y.time - x.time);
  return (
    x.value +
    (y.value - x.value) *
      (x.curve === "Hold" ? 0 : x.curve === "Smooth" ? w * w * (3 - 2 * w) : w)
  );
}

// Keep every key at its source timestamp, even for a very short fade in a
// long clip. A hold needs two values at the same x to draw a vertical step.
function previewPoints(keys, offset, length, zoom) {
  const end = offset + length;
  const times = new Set([offset, end]);
  const jumps = new Set();
  const channels = Object.entries(keys);
  let curved = channels.length > 1; // RGB multiplied by intensity
  for (const [, list] of channels) {
    for (let i = 0; i < list.length; i++) {
      const { time, curve } = list[i];
      if (curve === "Smooth") curved = true;
      if (time <= offset || time > end) continue;
      times.add(time);
      if (list[i - 1]?.curve === "Hold") jumps.add(time);
    }
  }
  const points = [];
  function sample(time, before = false) {
    const values = {};
    for (const [k, list] of channels) values[k] = interpolate(list, time, before);
    points.push({ x: (time - offset) * zoom, values });
  }
  let prev = offset;
  for (const time of [...times].sort((a, b) => a - b)) {
    if (curved) {
      const steps = Math.min(32, Math.ceil(((time - prev) * zoom) / 2));
      for (let i = 1; i < steps; i++) sample(prev + ((time - prev) * i) / steps);
    }
    if (jumps.has(time)) sample(time, true);
    sample(time);
    prev = time;
  }
  return points;
}
if (typeof module !== "undefined")
  Object.assign(module.exports, { previewPoints });

function parameterGroups(names) {
  const groups = [
    ["Color", ["red", "green", "blue", "white"]],
    ["Position", ["pan", "tilt"]],
    ["Lens", ["zoom", "focus"]],
  ];
  const remaining = new Set(names);
  const rows = [];
  for (const k of names) {
    if (!remaining.has(k)) continue;
    const [name, keys] = groups.find(([, list]) => list.includes(k)) ?? [k, [k]];
    const members = keys.filter((key) => remaining.delete(key));
    rows.push([members.length > 1 ? name : k, members]);
  }
  return rows;
}
if (typeof module !== "undefined") module.exports.parameterGroups = parameterGroups;

function timebase(rate = "30") {
  const nominal = Math.round(parseFloat(rate));
  const fps = rate.includes(".") ? nominal * 1000 / 1001 : nominal;
  const drop = rate.endsWith(" DF") ? nominal / 15 : 0;
  return { nominal, fps, drop };
}
function frameLabel(frame, rate) {
  const {nominal:n, drop:d} = timebase(rate);
  if (d) {
    const ten = n * 600 - 9 * d;
    const extra = Math.max(0, Math.floor(((frame % ten) - d) / (n * 60 - d)));
    frame += d * (9 * Math.floor(frame / ten) + extra);
  }
  const pad = x => String(x).padStart(2, "0");
  return [Math.floor(frame / (n * 3600)), Math.floor(frame / (n * 60)) % 60,
    Math.floor(frame / n) % 60].map(pad).join(":") + (d ? ";" : ":") + pad(frame % n);
}
function parseLabel(text, rate) {
  const {nominal:n, drop:d} = timebase(rate);
  if (!/^\d+:[0-5]\d:[0-5]\d[:;]\d{2}$/.test(text) || (!d && text.includes(";"))) return null;
  const [h,m,s,f] = text.split(/[:;]/).map(Number);
  if (f >= n || (m % 10 && !s && f < d)) return null;
  const minutes = h * 60 + m;
  const frame = (minutes * 60 + s) * n + f - d * (minutes - Math.floor(minutes / 10));
  return Number.isSafeInteger(frame) ? frame : null;
}
if (typeof module !== "undefined") Object.assign(module.exports, {timebase, frameLabel, parseLabel});
