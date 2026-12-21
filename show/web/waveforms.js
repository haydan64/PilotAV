"use strict";

// Independently aggregate each pixel from 5 ms bins in source time.
// The envelope follows the clip mix before destination gain.
function waveLevel(data, clip, from, until) {
  const offset = clip.offset || 0;
  const first = Math.floor((offset + Math.max(0, from)) * 200 + 1e-8);
  const last = Math.min(data.length / 2, Math.ceil((offset + Math.min(clip.length, until)) * 200 - 1e-8));
  let peak = 0, energy = 0;
  for (let i = first; i < last; i++) {
    const time = Math.max(0, Math.min(clip.length, (i + 0.5) / 200 - offset));
    const gain = (clip.volume ?? 1) * Math.min(1,
      clip.fade_in ? time / clip.fade_in : 1,
      clip.fade_out ? (clip.length - time) / clip.fade_out : 1);
    peak = Math.max(peak, data[2 * i] * gain);
    energy += (data[2 * i + 1] * gain) ** 2;
  }
  return [peak / 255, Math.sqrt(energy / Math.max(1, last - first)) / 255];
}

function waveformView(roll, auth) {
  const cache = new Map();
  let items = [], zoom, labels, frame, guide;
  function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
  }
  function load(hash) {
    if (cache.has(hash)) return cache.get(hash);
    const entry = {status: "Analyzing audio…"};
    cache.set(hash, entry);
    fetch("/media/" + encodeURIComponent(hash) + "/peaks", {
      headers: {Authorization: auth()},
    }).then(async r => {
      if (!r.ok) throw Error();
      const data = new Uint8Array(await r.arrayBuffer());
      if (!data.length || data.length % 2) throw Error();
      entry.data = data;
      entry.status = "";
    }).catch(() => {
      entry.status = "No waveform available";
    }).finally(schedule);
    return entry;
  }
  function draw() {
    frame = 0;
    if (!roll.clientWidth) return;
    const left = roll.scrollLeft + labels, right = roll.scrollLeft + roll.clientWidth;
    for (const {clip, button, canvas, caption} of items) {
      const origin = labels + clip.start * zoom;
      const x = Math.max(0, Math.floor(left - origin));
      const width = Math.ceil(Math.min(clip.length * zoom, right - origin)) - x;
      if (width <= 0) continue;
      const {data, status} = load(clip.hash);
      caption.style.left = x + 6 + "px";
      caption.textContent = clip.name + (status ? " · " + status : "");
      if (!data) continue;
      const height = canvas.clientHeight;
      const scale = Math.min(2, devicePixelRatio || 1, 8192 / width);
      canvas.style.left = x + "px";
      canvas.style.width = width + "px";
      canvas.width = Math.max(1, Math.round(width * scale));
      canvas.height = Math.round(height * scale);
      const ctx = canvas.getContext("2d"), mid = canvas.height / 2;
      const step = width / canvas.width;
      for (let i = 0; i < canvas.width; i++) {
        const time = (x + i * step) / zoom;
        const [peak, rms] = waveLevel(data, clip, time, time + step / zoom);
        const h = Math.min(mid, Math.round(mid * peak));
        const inner = Math.min(h, Math.round(mid * rms));
        ctx.fillStyle = "#52cdb4";
        ctx.fillRect(i, mid - h, 1, 2 * h);
        ctx.fillStyle = "#b0f7dd";
        ctx.fillRect(i, mid - inner, 1, 2 * inner);
      }
      ctx.fillStyle = "#91e5d68a";
      ctx.fillRect(0, Math.floor(mid), canvas.width, 1);
      button.classList.add("waveReady");
    }
  }
  roll.addEventListener("scroll", () => {
    if (guide) guide.hidden = true;
    schedule();
  }, {passive:true});
  new ResizeObserver(schedule).observe(roll);
  roll.addEventListener("pointerleave", () => { if (guide) guide.hidden = true; });
  roll.addEventListener("pointermove", e => {
    if (!guide) return;
    const pos = e.clientX - roll.getBoundingClientRect().left;
    guide.hidden = e.buttons !== 0 || pos <= labels;
    if (guide.hidden) return;
    const x = pos + roll.scrollLeft;
    guide.style.left = x + "px";
    guide.dataset.time = ((x - labels) / zoom).toFixed(3) + " s";
    guide.classList.toggle("nearRight", pos > roll.clientWidth - 100);
  });
  return (timeline, z, l, allowed) => {
    items = [];
    guide = null;
    zoom = z;
    labels = l;
    if (!timeline || !allowed) { cache.clear(); return; }
    for (const button of roll.querySelectorAll(".mediaLane [data-media]")) {
      const engine = button.closest("[data-engine]");
      const clips = engine ? timeline.playback[+engine.dataset.engine].clips : timeline.media;
      const clip = clips[+button.dataset.media];
      const canvas = document.createElement("canvas"), caption = document.createElement("strong");
      canvas.setAttribute("aria-hidden","true");
      caption.textContent = clip.name;
      button.replaceChildren(canvas, caption);
      items.push({button, clip, canvas, caption});
    }
    const used = new Set(items.map(i=>i.clip.hash));
    for (const hash of cache.keys()) if (!used.has(hash)) cache.delete(hash);
    if (items.length) {
      guide = document.createElement("div");
      guide.className = "waveGuide";
      guide.hidden = true;
      guide.style.height = roll.scrollHeight + "px";
      roll.append(guide);
      schedule();
    }
  };
}
if (typeof module !== "undefined") module.exports = {waveLevel};
