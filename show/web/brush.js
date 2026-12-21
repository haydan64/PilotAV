"use strict";
const effectGroups = {
  "Single parameter / merged row": [
    "Pulse", "Strobe", "Sine", "Triangle", "Sawtooth", "Chase", "Flicker",
  ],
  Color: ["Rainbow", "Color sweep", "Sunset", "Aurora", "White bloom"],
  "Pan / Tilt": ["Pan sweep", "Tilt sweep", "Circle", "Figure eight", "Diagonal sweep"],
  "Zoom / Focus": ["Lens breathe", "Zoom counterfocus"],
};
function automaticEffect(name) {
  return Object.values(effectGroups).slice(1).some((names) => names.includes(name));
}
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
  effect: Object.values(effectGroups).flat(),
};
function brushClip(start, length, settings) {
  const { preset, low, high, frequency, phase, spread } = settings;
  const effect = settings.tool === "effect",
    keys = Object.create(null);
  const members = settings.members;
  const automatic = effect && automaticEffect(preset);
  const param = members?.[0] || (automatic ? "auto" : settings.param.trim().toLowerCase());
  if (!/^[a-z][a-z0-9_]*$/.test(param)) throw Error("Enter a parameter");
  if (!(length > 0 && low >= 0 && high <= 100 && high >= low))
    throw Error("Check range and levels");
  if (
    effect &&
    (!(frequency >= 0.01 && frequency <= 10 && spread >= 0 && spread <= 720) ||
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
    if (!brushLibrary.effect.includes(preset)) throw Error("Unknown effect");
    const fx = { preset, param, frequency, phase, low, high, start: 0, spread, order: settings.order || "Forward" };
    if (automatic) {
      const channels = Object.keys(effectValues(fx, 0));
      if (members && channels.some((k) => !members.includes(k)))
        throw Error(preset + " needs " + channels.join(" / "));
      fx.param = channels.join("/");
    }
    const effects = members && !automatic
      ? members.map((param) => ({ ...fx, param }))
      : [fx];
    return { start, length, offset: 0, keys, effects };
  }
  return { start, length, offset: 0, keys };
}
// Rendering only. Playback evaluates the same continuous functions in Rust.
function effectValues(f, time, member = 0, count = 1) {
  const { phase, frequency, low, high, preset, param } = f;
  const dt = time - f.start;
  if (f.length != null && (dt < 0 || dt >= f.length)) return {};
  const wrap = (x) => x - Math.floor(x),
    wave = (x) => 0.5 - 0.5 * Math.cos(2 * Math.PI * x);
  const edge = Math.min(member, count - member - 1);
  const pairs = Math.ceil(count / 2);
  const fraction = {
    Forward: member / count,
    Reverse: (count - member - 1) / count,
    "Center out": (pairs - 1 - edge) / pairs,
    "Edges in": edge / pairs,
    "Mirror in": edge / pairs,
    "Mirror out": (pairs - 1 - edge) / pairs,
  }[f.order || "Forward"];
  const mirror = member >= pairs && ["Mirror in", "Mirror out"].includes(f.order);
  const delay = (f.spread || 0) * fraction + (mirror ? 180 : 0);
  const shifted = phase - delay;
  const remainder = shifted % 360;
  const degrees = preset === "Flicker" ? shifted : remainder < 0 ? remainder + 360 : remainder;
  const cycle = dt * frequency + degrees / 360,
    u = wrap(cycle);
  let parts;
  switch (preset) {
    case "Rainbow":
      parts = Object.fromEntries(
        ["red", "green", "blue"].map((k, i) => [
          k,
          Math.min(1, Math.max(0, Math.abs(wrap(u - i / 3) * 6 - 3) - 1)),
        ]),
      );
      break;
    case "Color sweep":
      parts = { red: wave(u), green: 0, blue: 1 - wave(u) };
      break;
    case "Sunset":
      parts = { red: 1, green: 0.15 + 0.45 * wave(u), blue: 0.35 * (1 - wave(u)) };
      break;
    case "Aurora":
      parts = { red: 0.35 * wave(u), green: wave(u + 0.25), blue: 1 - 0.5 * wave(u) };
      break;
    case "White bloom":
      parts = { red: wave(u), green: 0.6 * wave(u), blue: 0.25 * wave(u), white: wave(u) ** 4 };
      break;
    case "Figure eight":
      parts = { pan: wave(u), tilt: wave(2 * u + 0.25) };
      break;
    case "Diagonal sweep":
      parts = { pan: wave(u), tilt: 1 - wave(u) };
      break;
    case "Lens breathe":
      parts = { zoom: wave(u), focus: 0.25 + 0.5 * wave(u) };
      break;
    case "Zoom counterfocus":
      parts = { zoom: wave(u), focus: 1 - wave(u) };
      break;
    case "Circle":
      parts = { pan: wave(u), tilt: wave(u + 0.25) };
      break;
    case "Pan sweep":
    case "Tilt sweep":
      parts = { [preset.split(" ")[0].toLowerCase()]: wave(u) };
      break;
    default:
      parts = {
        [param]:
          {
            Pulse: wave(u) ** 3,
            Strobe: +(u < 0.5),
            Chase: +(u < 0.25),
            Triangle: 1 - Math.abs(u * 2 - 1),
            Sawtooth: u,
            Flicker: wrap(
              Math.sin((Math.floor(cycle) + 1) * 12.9898) * 43758.5453,
            ),
          }[preset] ?? wave(u),
      };
  }
  return Object.fromEntries(
    Object.entries(parts).map(([k, v]) => [k, low + (high - low) * v]),
  );
}
if (typeof module !== "undefined")
  module.exports = { brushClip, brushLibrary, effectValues };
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
    const custom = preset.value.startsWith("library:");
    for (const node of all(".effectSetting")) node.hidden = tool.value !== "effect" || custom;
    for (const id of ["brushParam", "brushMin", "brushMax"])
      $(id).parentElement.hidden = custom || tool.value === "transition";
    $("brushParam").disabled = automaticEffect(preset.value);
    $("brushSpread").value = preset.value === "Chase" ? 360 : 0;
    if (preset.value === "Strobe") $("brushHz").value = 1;
    reset();
  }
  function mode() {
    const transition = tool.value === "transition",
      active = ["key", "effect", "transition"].includes(tool.value),
      effect = tool.value === "effect";
    $("brushBar").hidden = !active;
    for (const b of ["brushParam", "brushMin", "brushMax"])
      $(b).parentElement.hidden = transition;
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
    preset.replaceChildren();
    if (effect) {
      for (const [label, names] of Object.entries(effectGroups)) {
        const group = document.createElement("optgroup");
        group.label = label;
        group.append(...names.map((name) => new Option(name, name)));
        preset.append(group);
      }
      appendEffectLibrary(preset);
    } else {
      const names = transition ? ["Linear", "Smooth", "Remove"] : Object.keys(brushLibrary.key);
      preset.append(...names.map((name) => new Option(name, name)));
    }
    if (active) {
      const names = new Set(
        Object.values(state.values).flatMap((v) => Object.keys(v)),
      );
      $("brushParams").replaceChildren(
        ...[...names].map((k) => new Option(k, k)),
      );
    }
    settings();
    if (transition)
      info.textContent = "Drag inward from an edge or across a join";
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
      (lane.matches(".compact, [data-group]") &&
        !(lane.hasAttribute("data-group") && tool.value === "effect")) ||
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
    if (tool.value === "transition") {
      const clips = current().tracks[s.track].clips;
      const end = start + length;
      const join = clips.findIndex(
        (c, j) =>
          j > 0 &&
          Math.abs(clips[j - 1].start + clips[j - 1].length - c.start) < 1e-6 &&
          start < c.start &&
          end > c.start,
      );
      const j =
        join >= 0
          ? join
          : clips.findIndex(
              (c) => origin >= c.start && origin <= c.start + c.length,
            );
      const c = clips[j];
      if (!c) throw Error("Start inside a lighting clip");
      const enter = join >= 0 || origin - c.start < c.start + c.length - origin;
      const amount = preset.value === "Remove" ? 0 : Math.min(c.length, length);
      const transition = {
        ...c.transition,
        smooth: preset.value === "Smooth",
        [enter ? "enter" : "exit"]: amount,
      };
      if (enter) transition.cross = join >= 0 && amount > 0;
      preview.innerHTML = "";
      preview.style.left =
        num("labels") +
        (enter ? c.start : c.start + c.length - amount) * num("zoom") +
        "px";
      preview.style.width = amount * num("zoom") + "px";
      lane.append(preview);
      info.textContent =
        (join >= 0 ? "Crossfade" : enter ? "Fade in" : "Fade out") +
        " · " +
        amount.toFixed(2) +
        " s";
      return {
        op: "clip",
        track: s.track,
        index: s.index,
        rev: s.rev,
        source: s.track,
        remove: j,
        clip: { ...c, transition },
      };
    }
    const settings = {
      tool: tool.value,
      preset: preset.value,
      param: lane.dataset.param || val("brushParam"),
      members: lane.dataset.group?.split(","),
      low: num("brushMin"),
      high: num("brushMax"),
      frequency: num("brushHz"),
      phase: num("brushPhase"),
      spread: tool.value === "effect" ? num("brushSpread") : 0,
      order: val("brushOrder"),
    };
    const custom = preset.value.startsWith("library:");
    const saved = custom && state.show.effect_presets?.[preset.value.slice(8)];
    if (custom && !saved) throw Error("Reselect a saved effect");
    const clip = saved
      ? { start, length, offset: 0, keys: {}, effects: [{ linked: Number(preset.value.slice(8)), start: 0 }] }
      : brushClip(start, length, settings);
    if (saved) {
      const supported = settings.members || (lane.dataset.param ? [lane.dataset.param] : trackParameters(s.track));
      const missing = saved.layers.flatMap((fx) => Object.keys(effectValues(fx, 0)))
        .filter((k) => !supported.includes(k));
      if (missing.length) throw Error("Choose a track with " + [...new Set(missing)].join(", "));
    }
    const width = length * num("zoom");
    const layers = saved ? saved.layers : clip.effects;
    const fx = layers?.[0];
    const curves = fx
      ? layers.flatMap((effect) =>
          Object.keys(effectValues(effect, 0)).map((name) => [name, null, effect]),
        )
      : Object.entries(clip.keys);
    const lines = curves.map(
      ([name, keys, effect]) => {
        const pts = [];
        const samples = Math.max(48, Math.min(400, Math.ceil(width)));
        for (let i = 0; i <= samples; i++) {
          const time = (length * i) / samples;
          pts.push(
            (i / samples) * 100 +
              "," +
              (46 -
                (effect ? effectValues(effect, time)[name] : interpolate(keys, time)) *
                  0.42),
          );
        }
        const color = curveColors[name] || "#eafaff";
        return (
          '<polyline fill="none" stroke="' +
          color +
          '" stroke-width="1.5" vector-effect="non-scaling-stroke" points="' +
          pts.join(" ") +
          '"/>'
        );
      },
    );
    preview.innerHTML =
      '<svg viewBox="0 0 100 50" preserveAspectRatio="none">' +
      lines.join("") +
      "</svg>";
    preview.style.left = num("labels") + start * num("zoom") + "px";
    preview.style.width = width + "px";
    lane.append(preview);
    info.textContent =
      (saved ? saved.name : fx ? fx.preset : Object.keys(clip.keys).join(" / ")) +
      " · " +
      start.toFixed(2) +
      "–" +
      (start + length).toFixed(2) +
      " s" +
      (layers?.some((fx) => fx.spread) ? " · group spread" : "");
    return {
      op: "brush",
      index: s.index,
      track: s.track,
      rev: s.rev,
      clip,
      spread: 0,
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
    if (await send(action)) {
      resetClip();
      if (action.op === "brush" && !expanded.has(s.track))
        expanded.set(s.track, new Map());
      if (s.lane.dataset.group)
        expanded.get(s.track)?.set(s.lane.dataset.row, "open");
      renderTimeline(true);
      info.textContent = "Stroke applied · Undo to revert";
    }
  });
}
