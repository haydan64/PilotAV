"use strict";
const effectOrders = ["Forward", "Reverse", "Center out", "Edges in", "Mirror out", "Mirror in"];
function effectTitle(f) {
  if (!f.linked) return f.preset + " · " + f.frequency + " Hz";
  return "FX " + f.linked + " · " + (state.show.effect_presets?.[f.linked]?.name || "Missing");
}
function clipLayers(clip) {
  return (clip.effects || []).flatMap((f) => {
    if (!f.linked) return [f];
    return (state.show.effect_presets?.[f.linked]?.layers || []).map((layer) => ({
      ...layer, start: f.start, length: f.length,
      phase: layer.phase + (f.source_offset || 0) * layer.frequency * 360,
    }));
  });
}
function appendEffectLibrary(select) {
  const entries = Object.entries(state.show.effect_presets || {});
  if (!entries.length) return;
  const group = document.createElement("optgroup");
  group.label = "Linked show effects";
  for (const [id, fx] of entries)
    group.append(new Option("FX " + id + " · " + fx.name, "library:" + id));
  select.append(group);
}
function createEffectEditor() {
  const form = $("effectForm"), list = $("effectList"), layers = $("effectLayers");
  const library = () => state.show.effect_presets || {};
  let selected, previous, show, dirty, playing = true, clock = 0, lastFrame = 0;
  const defaults = () => ({
    preset: "Pulse", param: "intensity", low: 0, high: 80, frequency: 0.5,
    phase: 0, spread: 360, order: "Forward", start: 0,
  });
  function usage(id) {
    return state.show.timelines.reduce((n, t) => n + t.tracks.reduce((m, tr) =>
      m + tr.clips.filter((c) => c.effects?.some((fx) => fx.linked === id)).length, 0), 0);
  }
  function update() {
    const count = selected ? usage(selected) : 0;
    const operator = state.user === "operator";
    $("effectDelete").disabled = !operator || !selected || !!count;
    $("effectUse").disabled = !operator || !selected || dirty;
    $("effectSave").disabled = !operator;
    $("effectAdd").disabled = layers.children.length >= 16;
    $("effectNote").textContent = count
      ? "Save updates " + count + " linked clip" + (count === 1 ? "" : "s") +
        (state.armed ? " · Output armed" : "")
      : "Save this effect, then use the effect brush on a lighting track.";
  }
  function change() {
    dirty = true;
    update();
  }
  function add(fx) {
    const row = document.createElement("div");
    row.className = "effectLayer";
    const field = (title, key, control) => {
      const label = document.createElement("label");
      label.textContent = title;
      control.dataset.key = key;
      control.value = fx[key];
      control.required = true;
      label.append(control);
      row.append(label);
      return control;
    };
    function select(title, key, choices) {
      const el = document.createElement("select");
      for (const item of choices) el.add(new Option(item, item));
      return field(title, key, el);
    }
    const shape = select("Waveform", "preset", brushLibrary.effect);
    const param = field("Parameter", "param", document.createElement("input"));
    param.setAttribute("list", "brushParams");
    param.maxLength = 48;
    function target() {
      param.disabled = automaticEffect(shape.value);
      if (param.disabled) {
        param.value = Object.keys(effectValues({ ...defaults(), preset: shape.value }, 0)).join("/");
      } else if (param.value.includes("/")) param.value = "intensity";
    }
    shape.onchange = target;
    target();
    for (const [title, key, min, max] of [
      ["Min %", "low", 0, 100], ["Max %", "high", 0, 100],
      ["Rate Hz", "frequency", 0.01, 10], ["Phase °", "phase", -3600, 3600],
      ["Spread °", "spread", 0, 720],
    ]) {
      const input = document.createElement("input");
      Object.assign(input, { type: "number", min, max, step: "any" });
      field(title, key, input);
    }
    select("Order", "order", effectOrders);
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "×";
    remove.title = "Remove layer";
    remove.onclick = () => {
      if (layers.children.length === 1) return tell("Keep at least one layer", true);
      row.remove();
      change();
    };
    row.append(remove);
    layers.append(row);
  }
  function draft() {
    return [...layers.children].map((row) => {
      const fx = defaults();
      for (const el of row.querySelectorAll("[data-key]"))
        fx[el.dataset.key] = el.type === "number" ? +el.value : el.value.trim();
      fx.param = fx.param.toLowerCase();
      return fx;
    });
  }
  function load(id, copy) {
    selected = id;
    previous = JSON.stringify(library()[id]);
    show = state.name;
    dirty = false;
    let next = 1;
    while (library()[next]) next++;
    const fx = copy || library()[id];
    $("effectNumber").value = id || next;
    $("effectNumber").disabled = !!id;
    $("effectName").value = fx?.name || "";
    layers.replaceChildren();
    for (const layer of fx?.layers || [defaults()]) add(layer);
    clock = 0;
    draw(true);
  }
  async function discard() {
    return !dirty || await ask("Discard unsaved effect changes?");
  }
  function draw(changed) {
    if (!changed) return;
    if (show !== state.name) return load(Number(Object.keys(library())[0]) || null);
    const group = $("effectGroup"), old = group.value;
    group.replaceChildren(new Option("8 sample fixtures", ""));
    for (const id of Object.keys(state.show.patch.groups))
      group.add(new Option(groupTrackLabel("Group " + id), id));
    group.value = old;
    $("brushParams").replaceChildren(...[...new Set(Object.values(state.values)
      .flatMap((v) => Object.keys(v)))].map((k) => new Option(k, k)));
    list.replaceChildren();
    for (const [number, fx] of Object.entries(library())) {
      const id = Number(number), button = document.createElement("button");
      button.textContent = number + " · " + fx.name;
      button.setAttribute("aria-pressed", String(id === selected));
      button.onclick = async () => { if (await discard()) load(id); };
      list.append(button);
    }
    if (!list.children.length) list.textContent = "No saved effects yet";
    update();
  }
  form.oninput = (e) => { if (e.target !== $("effectGroup")) change(); };
  $("effectNew").onclick = async () => { if (await discard()) load(null); };
  $("effectCopy").onclick = () => {
    load(null, { name: (val("effectName") + " copy").slice(0, 80), layers: draft() });
    change();
  };
  $("effectRevert").onclick = () => load(library()[selected] ? selected : null);
  $("effectAdd").onclick = () => {
    add({ ...defaults(), preset: "Circle", low: 45, high: 55, frequency: 0.15 });
    change();
  };
  function stale() {
    if (previous === JSON.stringify(library()[selected])) return false;
    tell("Effect changed elsewhere. Revert before editing.", true);
    return true;
  }
  form.onsubmit = async (e) => {
    e.preventDefault();
    const id = num("effectNumber"), preset = { name: val("effectName"), layers: draft() };
    if (stale()) return;
    if (await send({ op: "effectLibrary", id, preset, create: !selected })) load(id);
  };
  $("effectDelete").onclick = async () => {
    const id = selected;
    if (!(await ask("Delete effect " + id + "?")) || stale()) return;
    if (await send({ op: "effectLibrary", id, preset: null, create: false })) load(null);
  };
  $("effectUse").onclick = () => {
    if (stale()) return;
    showPage("Timeline");
    document.querySelector('[data-tool="effect"]').click();
    $("brushPreset").value = "library:" + selected;
    $("brushPreset").onchange();
  };
  $("effectPause").onclick = () => {
    playing = !playing;
    $("effectPause").textContent = playing ? "Pause" : "Resume";
  };
  function simulate() {
    if (view !== "Effects" || !state || document.hidden || !layers.children.length) {
      lastFrame = 0;
      return;
    }
    const now = performance.now();
    if (playing && lastFrame) clock += (now - lastFrame) / 1000;
    lastFrame = now;
    const canvas = $("effectStage"), ctx = canvas.getContext("2d");
    const ids = state.show.patch.groups[val("effectGroup")] || [1,2,3,4,5,6,7,8];
    const fx = draft();
    canvas.width = Math.max(1, canvas.clientWidth);
    const visible = Math.min(ids.length, Math.max(1, Math.floor(canvas.width / 36)));
    const width = canvas.width / visible;
    ctx.textAlign = "center";
    ctx.font = "12px Segoe UI";
    for (let i = 0; i < visible; i++) {
      const index = Math.floor(i * ids.length / visible);
      const v = Object.assign({}, ...fx.map((f) => effectValues(f, clock, index, ids.length)));
      const x = width * (i + 0.5);
      const p = x + ((v.pan ?? 50) - 50) * width / 150;
      const y = 52 + ((v.tilt ?? 50) - 50) * 0.72;
      ctx.strokeStyle = "#334453";
      ctx.beginPath();
      ctx.moveTo(x, 95);
      ctx.lineTo(p, y);
      ctx.stroke();
      ctx.fillStyle = color(v);
      ctx.beginPath();
      ctx.arc(p, y, 10, 0, 2 * Math.PI);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#a3bdcb";
      ctx.fillText(ids[index], x, 120);
    }
  }
  setInterval(simulate, 50);
  return { draw, async open(id) {
    if (await discard()) { showPage("Effects"); load(id); }
  }};
}
