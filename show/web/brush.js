"use strict";
const brushLibrary = {
  key: {
    "Fade in": [0, 1],
    "Fade out": [1, 0],
    "Soft rise": [0, 1],
    "Soft fall": [1, 0],
    "Fade up and down": [0, 1, 0],
    "Hold high": [1, 1],
    "Hold low": [0, 0],
    "Snap on": [0, 1, 1],
    Steps: [0, 0.25, 0.5, 0.75, 1],
  },
  effect: [
    "Pulse",
    "Strobe",
    "Sine",
    "Triangle",
    "Sawtooth",
    "Chase",
    "Flicker",
    "Rainbow",
    "Color sweep",
    "Pan sweep",
    "Tilt sweep",
    "Circle",
  ],
};
function brushClip(start, length, settings) {
  const { preset, low, high, frequency, phase, spread } = settings;
  const effect = settings.tool === "effect",
    keys = Object.create(null);
  const param = settings.param.trim().toLowerCase();
  if (!/^[a-z][a-z0-9_]*$/.test(param)) throw Error("Enter a parameter");
  if (!(length > 0 && low >= 0 && high <= 100 && high >= low))
    throw Error("Check range and levels");
  if (
    effect &&
    (!(frequency >= 0.01 && frequency <= 10 && spread >= 0 && spread <= 360) ||
      !Number.isFinite(phase))
  )
    throw Error("Check frequency, phase and spread");
  function add(name, time, fraction, curve = "Linear") {
    const list = (keys[name] ??= []);
    const value = Math.max(0, Math.min(100, low + (high - low) * fraction));
    const k = { time, value, curve };
    if (list.length && Math.abs(list.at(-1).time - time) < 1e-8)
      list[list.length - 1] = k;
    else list.push(k);
  }
  if (!effect) {
    const points = brushLibrary.key[preset];
    const curve = preset.startsWith("Soft")
      ? "Smooth"
      : ["Snap on", "Steps"].includes(preset)
        ? "Hold"
        : "Linear";
    points.forEach((v, i) =>
      add(param, (length * i) / (points.length - 1), v, curve),
    );
  } else {
    const end = length + spread / 360 / frequency;
    const hz = frequency,
      shift = (((phase % 360) + 360) % 360) / 360;
    const wrap = (x) => x - Math.floor(x);
    const wave = (x) => 0.5 - 0.5 * Math.cos(2 * Math.PI * x);
    const triangle = (x) => 1 - Math.abs(wrap(x) * 2 - 1);
    const steps =
      {
        Strobe: 2,
        Chase: 4,
        Flicker: 1,
        Triangle: 2,
        Rainbow: 6,
        Sawtooth: 16,
      }[preset] || 16;
    if (end * hz * steps > 2048) throw Error("Shorten the stroke or lower Hz");
    function sample(time) {
      const cycle = time * hz + shift,
        u = wrap(cycle + 1e-9);
      switch (preset) {
        case "Rainbow":
          ["red", "green", "blue"].forEach((name, i) =>
            add(
              name,
              time,
              Math.min(1, Math.max(0, Math.abs(wrap(u - i / 3) * 6 - 3) - 1)),
            ),
          );
          break;
        case "Color sweep":
          add("red", time, wave(u));
          add("green", time, 0);
          add("blue", time, 1 - wave(u));
          break;
        case "Circle":
          add("pan", time, wave(u));
          add("tilt", time, wave(u + 0.25));
          break;
        case "Pan sweep":
        case "Tilt sweep":
          add(preset.split(" ")[0].toLowerCase(), time, wave(u));
          break;
        case "Strobe":
        case "Chase":
          add(
            param,
            time,
            u < (preset === "Strobe" ? 0.5 : 0.25) ? 1 : 0,
            "Hold",
          );
          break;
        case "Pulse":
          add(param, time, wave(u) ** 3);
          break;
        case "Triangle":
          add(param, time, triangle(u));
          break;
        case "Sawtooth":
          add(param, time, u, "Hold");
          break;
        case "Flicker":
          add(
            param,
            time,
            wrap(
              Math.sin((Math.floor(cycle + 1e-9) + 1) * 12.9898) * 43758.5453,
            ),
            "Hold",
          );
          break;
        default:
          add(param, time, wave(u));
      }
    }
    sample(0);
    for (
      let i = Math.floor(shift * steps) + 1;
      i < (end * hz + shift) * steps;
      i++
    )
      sample((i / steps - shift) / hz);
    sample(end);
  }
  return { start, length, offset: 0, keys };
}
if (typeof module !== "undefined") module.exports = { brushClip, brushLibrary };
function installBrushes() {
  const roll = $("roll"),
    tool = $("brushTool"),
    preset = $("brushPreset"),
    info = $("brushInfo");
  let stroke = null;
  const preview = document.createElement("div");
  preview.id = "brushPreview";
  function reset() {
    stroke = null;
    preview.remove();
    info.textContent = "Drag across a lighting track";
  }
  function settings() {
    const automatic = [
      "Rainbow",
      "Color sweep",
      "Pan sweep",
      "Tilt sweep",
      "Circle",
    ].includes(preset.value);
    $("brushParam").disabled = automatic;
    $("brushSpread").value = preset.value === "Chase" ? 360 : 0;
    if (preset.value === "Strobe") $("brushHz").value = 1;
    reset();
  }
  function mode() {
    const active = ["key", "effect"].includes(tool.value),
      effect = tool.value === "effect";
    $("brushBar").hidden = !active;
    for (const b of all("[data-tool]"))
      b.setAttribute("aria-pressed", String(b.dataset.tool === tool.value));
    roll.classList.toggle("cutting", tool.value === "cut");
    $("toolHint").hidden = active;
    $("toolHint").textContent =
      tool.value === "cut"
        ? "Click a clip to split · Esc to finish"
        : "Drag edges to trim · Expand ▸ to edit keys · Higher tracks win";
    roll.classList.toggle("painting", active);
    for (const node of all(".effectSetting")) node.hidden = !effect;
    preset.replaceChildren(
      ...(effect ? brushLibrary.effect : Object.keys(brushLibrary.key)).map(
        (name) => new Option(name, name),
      ),
    );
    if (active) {
      const names = new Set(
        Object.values(state.values).flatMap((v) => Object.keys(v)),
      );
      $("brushParams").replaceChildren(
        ...[...names].map((k) => new Option(k, k)),
      );
    }
    settings();
  }
  for (const b of all("[data-tool]"))
    b.onclick = () => {
      tool.value = b.dataset.tool;
      mode();
    };
  mode();
  preset.onchange = settings;
  $("brushDone").onclick = () => {
    tool.value = "select";
    mode();
  };
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && view === "Timeline" && tool.value !== "select")
      $("brushDone").click();
  });
  function point(e, lane) {
    return Math.max(
      0,
      Math.round(
        ((e.clientX - lane.getBoundingClientRect().left - num("labels")) /
          num("zoom")) *
          100,
      ) / 100,
    );
  }
  function candidate(e) {
    const lane = e.target.closest("[data-tr]");
    if (
      !roll.classList.contains("painting") ||
      !lane ||
      e.target.closest("b") ||
      state.user !== "operator"
    )
      return;
    const track = +lane.dataset.tr;
    if (current()?.tracks[track]?.target.startsWith("@")) return;
    return {
      lane,
      track,
      origin: point(e, lane),
      id: e.pointerId,
      index: index(),
      rev: state.rev,
    };
  }
  function generate(s, e, drag) {
    const { lane, origin } = s;
    const to = drag
      ? point(e, lane)
      : origin +
        Math.max(0.1, (roll.clientWidth - num("labels")) / 4 / num("zoom"));
    const start = Math.min(origin, to),
      length = Math.round(Math.abs(origin - to) * 100) / 100;
    if (length < 0.02) {
      preview.remove();
      return;
    }
    const settings = {
      tool: tool.value,
      preset: preset.value,
      param: lane.dataset.param || val("brushParam"),
      low: num("brushMin"),
      high: num("brushMax"),
      frequency: num("brushHz"),
      phase: num("brushPhase"),
      spread: tool.value === "effect" ? num("brushSpread") : 0,
    };
    const clip = brushClip(start, length, settings);
    const width = length * num("zoom");
    const lines = Object.entries(clip.keys).map(([name, keys]) => {
      const pts = [];
      const samples = Math.max(48, Math.min(400, Math.ceil(width)));
      for (let i = 0; i <= samples; i++) {
        const time = (length * i) / samples;
        pts.push(
          (i / samples) * 100 + "," + (46 - interpolate(keys, time) * 0.42),
        );
      }
      const color =
        { red: "#ff9587", green: "#84ff9b", blue: "#89c2ff", tilt: "#ffd082" }[
          name
        ] || "#eafaff";
      return (
        '<polyline fill="none" stroke="' +
        color +
        '" stroke-width="1.5" vector-effect="non-scaling-stroke" points="' +
        pts.join(" ") +
        '"/>'
      );
    });
    preview.innerHTML =
      '<svg viewBox="0 0 100 50" preserveAspectRatio="none">' +
      lines.join("") +
      "</svg>";
    preview.style.left = num("labels") + start * num("zoom") + "px";
    preview.style.width = width + "px";
    lane.append(preview);
    info.textContent =
      Object.keys(clip.keys).join(" / ") +
      " · " +
      start.toFixed(2) +
      "–" +
      (start + length).toFixed(2) +
      " s" +
      (settings.spread ? " · individual tracks" : "");
    return {
      op: "brush",
      index: s.index,
      track: s.track,
      rev: s.rev,
      clip,
      spread: settings.spread ? settings.spread / 360 / settings.frequency : 0,
      reverse: val("brushOrder") === "Reverse",
    };
  }
  function show(s, e, drag) {
    try {
      return generate(s, e, drag);
    } catch (err) {
      preview.remove();
      info.textContent = err.message;
    }
  }
  roll.addEventListener(
    "pointerdown",
    (e) => {
      if (e.button !== 0 || stroke || busy) return;
      const s = candidate(e);
      if (!s) return;
      e.preventDefault();
      stroke = s;
      roll.setPointerCapture(e.pointerId);
      preview.remove();
    },
    true,
  );
  roll.addEventListener("pointermove", (e) => {
    if (stroke && stroke.id !== e.pointerId) return;
    const s = stroke || candidate(e);
    if (!s) {
      preview.remove();
      return;
    }
    show(s, e, !!stroke);
  });
  roll.addEventListener("pointerleave", () => {
    if (!stroke) preview.remove();
  });
  roll.addEventListener("lostpointercapture", (e) => {
    if (e.pointerId === stroke?.id) reset();
  });
  roll.addEventListener(
    "click",
    (e) => {
      if (candidate(e)) e.stopImmediatePropagation();
    },
    true,
  );
  roll.addEventListener("pointerup", async (e) => {
    if (stroke?.id !== e.pointerId) return;
    const s = stroke,
      action = show(s, e, true);
    stroke = null;
    preview.remove();
    if (!action || s.index !== index()) return;
    if (
      state.playing[s.index] &&
      !(await ask(
        "Painting during playback can change live output immediately. Apply this stroke?",
      ))
    )
      return;
    if (await send(action)) {
      if (action.spread) expanded.clear();
      resetClip();
      if (!action.spread) expanded.add(s.track);
      renderTimeline(true);
      info.textContent = "Stroke applied · Undo to revert";
    }
  });
}
