"use strict";
// Sheet coordinates are independent of the viewport and of legacy canvas dimensions.
function sheetView(items, width, height, zoom) {
  let left = Infinity,
    right = -Infinity,
    top = Infinity,
    bottom = -Infinity;
  for (const o of items) {
    const a = (o.angle * Math.PI) / 180,
      c = Math.abs(Math.cos(a)),
      s = Math.abs(Math.sin(a));
    const dx = (o.w * c + o.h * s) / 2,
      dy = (o.h * c + o.w * s) / 2,
      x = o.x + o.w / 2,
      y = o.y + o.h / 2;
    left = Math.min(left, x - dx);
    right = Math.max(right, x + dx);
    top = Math.min(top, y - dy);
    bottom = Math.max(bottom, y + dy);
  }
  if (!items.length) {
    left = top = 0;
    right = 1136;
    bottom = 640;
  }
  const available = Math.max(1, width - 32) / (right - left);
  const scale =
    Number(zoom) ||
    Math.min(
      2,
      available,
      zoom === "fit" ? Math.max(1, height - 32) / (bottom - top) : Infinity,
    );
  return {
    scale,
    x: (width - (right + left) * scale) / 2,
    y:
      zoom === "0" && (bottom - top) * scale > height - 32
        ? 16 - top * scale
        : (height - (top + bottom) * scale) / 2,
  };
}
function magicSelection(current, ids, extend, toggle) {
  if (!extend) return [...new Set(ids)];
  const selected = new Set(current);
  if (toggle && ids.every((id) => selected.has(id)))
    return current.filter((id) => !ids.includes(id));
  return [...new Set([...current, ...ids])];
}
function inBox(box, fixtures) {
  return fixtures.filter(
    (f) =>
      f.left <= box.right &&
      f.right >= box.left &&
      f.top <= box.bottom &&
      f.bottom >= box.top,
  );
}
// Compact ascending runs without changing the order in which fixtures were picked.
function channelExpression(ids) {
  const parts = [];
  for (let start = 0; start < ids.length; ) {
    let end = start;
    while (end + 1 < ids.length && ids[end + 1] === ids[end] + 1) end++;
    if (end - start >= 2) parts.push(ids[start] + " Thru " + ids[end]);
    else parts.push(...ids.slice(start, end + 1));
    start = end + 1;
  }
  return parts.join(" + ");
}
function sheetDraft(value, prefix, ids) {
  // A hand-edited address or standalone command belongs to the operator.
  const rest =
    prefix && value.startsWith(prefix) ? value.slice(prefix.length) : value;
  if (
    rest.trim() &&
    !/^(at|full|out|set|color|home)\b/i.test(rest.trimStart()) &&
    !(prefix && value.startsWith(prefix))
  )
    return { value, prefix: "" };
  const next = ids.length ? channelExpression(ids) + " " : "";
  return { value: next + rest.trimStart(), prefix: next };
}
function sheetCommand(value, prefix) {
  const tail =
    prefix && value.startsWith(prefix) ? value.slice(prefix.length).trim() : "";
  // These verbs use the desk selection implicitly or address a cue sheet.
  return /^(record|update|release|clear|go|next)\b/i.test(tail)
    ? tail
    : value.trim();
}
if (typeof module !== "undefined")
  module.exports = {
    sheetView,
    magicSelection,
    inBox,
    channelExpression,
    sheetDraft,
    sheetCommand,
  };
function createMagicSheets() {
  const el = (id) => $("ms" + id),
    board = el("Board"),
    viewport = el("Viewport");
  let idx = 0,
    picked = -1,
    edit = false,
    undo = [],
    redo = [],
    last = null,
    owner = null,
    dragging = null,
    scale = 1,
    tx = 0,
    ty = 0,
    pan = null;
  const sheets = () => state?.show?.magic ?? [],
    sheet = () => sheets()[idx],
    operator = () => state.user === "operator";
  const options = (id, arr) => {
    const node = el(id),
      old = node.value;
    node.replaceChildren(...arr.map(([v, name]) => new Option(name, v)));
    if (arr.some(([v]) => String(v) === old)) node.value = old;
  };
  function targets() {
    const k = el("Kind").value,
      { patch, timelines, sheets: cues } = state.show;
    const list =
      k === "fixture" || k === "fader"
        ? Object.entries(patch.fixtures).map(([id, f]) => [
            id,
            id + " · " + (f.label || f.model || f.profile),
          ])
        : k === "group" || k === "groupFader"
          ? Object.keys(patch.groups).map((id) => [
              id,
              [
                "Group " + id,
                groupDisplayName(state.show, id),
                patch.groups[id].length + " ch",
              ]
                .filter(Boolean)
                .join(" · "),
            ])
          : k === "cue"
            ? Object.entries(cues).flatMap(([s, c]) =>
                Object.entries(c).map(([n, v]) => [
                  JSON.stringify([s, +n]),
                  s + " · " + n + " " + v.name,
                ]),
              )
            : k === "timeline"
              ? timelines.map((t) => [t.name, t.name])
              : null;
    el("Target").hidden = !list;
    el("Mode").hidden = k !== "timeline";
    el("LevelRow").hidden = k !== "level";
    options("Target", list?.length ? list : [["", "No available targets"]]);
    el("Add").disabled = list?.length === 0;
  }
  el("Kind").onchange = targets;
  function reset() {
    picked = -1;
    undo = [];
    redo = [];
    last = null;
  }
  function choose(i, editing) {
    reset();
    idx = i;
    edit = editing;
    el("Zoom").value = "fit";
    viewport.scrollTo(0, 0);
    draw();
  }
  async function create(layout, rev = state.rev) {
    if (await send({ op: "magic", index: null, layout, rev }))
      choose(sheets().length - 1, true);
  }
  const tile = (kind, props = {}) => ({
    kind,
    x: 16,
    y: 16,
    w: 104,
    h: 64,
    color: "#345469",
    label: "",
    shape: "tile",
    angle: 0,
    ...props,
  });
  const grid = (ids) =>
    ids.map((id, i) =>
      tile("fixture", {
        id,
        x: 16 + (i % 10) * 112,
        y: 16 + Math.floor(i / 10) * 72,
      }),
    );
  let newRev;
  el("New").onclick = el("Start").onclick = () => {
    newRev = state.rev;
    el("Name").value = "Sheet " + (sheets().length + 1);
    el("Create").showModal();
    el("Name").select();
  };
  el("Cancel").onclick = () => el("Create").close();
  el("Form").onsubmit = (e) => {
    e.preventDefault();
    const name = el("Name").value.trim(),
      t = el("Template").value;
    if (!name) return;
    el("Create").close();
    create(
      {
        name,
        items: grid(
          t === "patch"
            ? Object.keys(state.show.patch.fixtures).map(Number)
            : t === "selection"
              ? selection
              : [],
        ),
      },
      newRev,
    );
  };
  el("List").onchange = () => choose(+el("List").value, false);
  el("Edit").onclick = () => {
    edit = !edit;
    picked = -1;
    draw();
  };
  async function update(
    next,
    select = picked,
    rev = state.rev,
    mode = "change",
  ) {
    const before = sheet(),
      i = idx;
    if (
      !edit ||
      !before ||
      busy ||
      !(await send({ op: "magic", layout: next, index: i, rev })) ||
      idx !== i
    ) {
      draw();
      return;
    }
    if (mode === "undo") {
      undo.pop();
      redo.push(before);
    } else {
      undo.push(before);
      if (undo.length > 40) undo.shift();
      if (mode === "redo") redo.pop();
      else redo = [];
    }
    picked = select;
    draw();
  }
  el("Undo").onclick = () => update(undo.at(-1), -1, state.rev, "undo");
  el("Redo").onclick = () => update(redo.at(-1), -1, state.rev, "redo");
  for (const op of ["Copy", "Rename"])
    el(op).onclick = async () => {
      const s = sheet(),
        rev = state.rev,
        name = (
          await ask(
            op + " magic sheet",
            s.name + (op === "Copy" ? " copy" : ""),
          )
        )?.trim();
      if (name)
        op === "Copy"
          ? create({ ...s, name }, rev)
          : update({ ...s, name }, -1, rev);
    };
  el("Delete").onclick = async () => {
    const rev = state.rev,
      index = idx;
    if (
      (await ask(
        "Delete magic sheet " + sheet().name + " and all its controls?",
      )) &&
      (await send({ op: "magic", index, layout: null, rev }))
    )
      choose(0, false);
  };
  el("Export").onclick = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(
      new Blob([JSON.stringify(sheet(), null, 2)], {
        type: "application/json",
      }),
    );
    a.download = sheet().name + ".magic.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  el("Import").onclick = () => el("File").click();
  el("File").onchange = async () => {
    const file = el("File").files[0],
      rev = state.rev;
    if (!file) return;
    el("File").value = "";
    try {
      if (file.size > 1800000) throw Error("File too large");
      const layout = JSON.parse(await file.text());
      const name = await ask(
        "Import as a new magic sheet",
        layout.name || "Imported",
      );
      if (name) await create({ ...layout, name }, rev);
    } catch (e) {
      tell("Cannot import sheet · " + e.message, true);
    }
  };
  el("Flow").onchange = () =>
    update({ ...sheet(), responsive: el("Flow").checked });
  const replace = (items, select = picked, rev = state.rev) =>
    update({ ...sheet(), items }, select, rev);
  function add(objects) {
    const items = sheet().items.slice();
    const startX = Math.round((16 - tx) / scale),
      startY = Math.round((16 - ty) / scale);
    const width = Math.max(128, (viewport.clientWidth - 32) / scale);
    for (const o of objects) {
      let x = startX,
        y = startY;
      while (
        items.some(
          (a) =>
            x < a.x + a.w + 4 &&
            x + o.w + 4 > a.x &&
            y < a.y + a.h + 4 &&
            y + o.h + 4 > a.y,
        )
      ) {
        x += o.w + 8;
        if (x + o.w > startX + width) {
          x = startX;
          y += o.h + 8;
        }
      }
      items.push({ ...o, x, y });
    }
    replace(items, items.length - 1).then(() => {
      const o = sheet()?.items[picked];
      if (
        o &&
        (el("Zoom").value === "custom" || el("Zoom").value === "0") &&
        (o.y + o.h) * scale + ty > viewport.clientHeight
      ) {
        ty = viewport.clientHeight - 16 - (o.y + o.h) * scale;
        transformView(true);
      }
    });
  }
  el("Batch").onclick = () => add(grid(selection));
  el("Add").onclick = () => {
    const k = el("Kind").value,
      v = el("Target").value,
      o = tile(k);
    if (["fixture", "group", "fader", "groupFader"].includes(k)) o.id = +v;
    if (["fader", "groupFader", "status", "timeline", "cue"].includes(k))
      o.w = 184;
    if (k === "level") o.level = +el("Level").value;
    if (k === "cue") [o.sheet, o.number] = JSON.parse(v);
    if (k === "timeline") {
      o.name = v;
      o.mode = el("Mode").value;
    }
    if (k === "label") o.label = "Label";
    add([o]);
  };
  el("Duplicate").onclick = () => add([sheet().items[picked]]);
  for (const op of ["Back", "Front", "Remove"])
    el(op).onclick = () => {
      const items = sheet().items.slice(),
        [o] = items.splice(picked, 1);
      if (op === "Front") items.push(o);
      if (op === "Back") items.unshift(o);
      replace(
        items,
        op === "Back" ? 0 : op === "Front" ? items.length - 1 : -1,
      );
    };
  function change(props, rev = state.rev) {
    const items = sheet().items.slice();
    items[picked] = { ...items[picked], ...props };
    return replace(items, picked, rev);
  }
  for (const k of ["Label", "Color", "X", "Y", "W", "H", "Angle"])
    el(k).onchange = () =>
      change({
        [k.toLowerCase()]: ["Label", "Color"].includes(k)
          ? el(k).value
          : +el(k).value,
      });
  el("Shape").onchange = () => change({ shape: el("Shape").value });
  function inspect() {
    const o = sheet()?.items[picked];
    el("Inspector").hidden = !o;
    for (const b of board.children)
      b.classList.toggle("picked", edit && +b.dataset.i === picked);
    if (!o) return;
    el("ShapeRow").hidden = o.kind !== "fixture";
    if (document.activeElement !== el("Shape")) el("Shape").value = o.shape;
    el("Heading").textContent = o.kind + " " + (o.id ?? "");
    for (const k of ["Label", "Color", "X", "Y", "W", "H", "Angle"])
      if (document.activeElement !== el(k)) el(k).value = o[k.toLowerCase()];
  }
  function geometry(b, o) {
    Object.assign(b.style, {
      left: o.x + "px",
      top: o.y + "px",
      width: o.w + "px",
      height: o.h + "px",
      transform: "rotate(" + o.angle + "deg)",
    });
    b.style.setProperty("--turn", -o.angle + "deg");
    b.style.setProperty("--paint", o.color);
    const symbol = ["spot", "wash", "cyc", "mover"].includes(o.shape);
    const size = symbol
      ? Math.min(30, o.w * 0.35)
      : o.shape === "tile"
        ? 15
        : Math.min(26, o.h * 0.26);
    b.style.fontSize = size + "px";
    const text = b.querySelector("span");
    text.style.width = (o.angle % 180 === 90 ? o.h : o.w) + "px";
    if (o.shape !== "tile" && !symbol)
      text.style.fontSize =
        Math.min(size, Math.max(11, (o.w * 2.5) / (o.label.length + 1))) + "px";
  }
  const members = (o) =>
    ["group", "groupFader"].includes(o.kind)
      ? state.show.patch.groups[o.id]
      : ["fixture", "fader"].includes(o.kind)
        ? [o.id]
        : [];
  function build(s) {
    board.replaceChildren(
      ...s.items.map((o, i) => {
        const slider = ["fader", "groupFader"].includes(o.kind);
        const b = document.createElement(slider ? "div" : "button");
        b.dataset.i = i;
        b.className = "msItem " + o.shape + " " + o.kind;
        b.innerHTML = "<span></span><small></small><u></u>";
        if (slider) {
          const input = document.createElement("input");
          input.type = "range";
          input.setAttribute("aria-label", o.label || o.kind + " " + o.id);
          input.disabled = edit || !operator();
          input.oninput = () =>
            (b.querySelector("small").textContent = input.value + "%");
          input.onchange = () =>
            command(
              (o.kind === "groupFader" ? "Group " : "") +
                o.id +
                " At " +
                input.value,
            );
          b.append(input);
        }
        geometry(b, o);
        return b;
      }),
    );
  }
  function paint(o, i) {
    const b = board.children[i],
      k = o.kind,
      ids = members(o),
      timeline = state.show.timelines.findIndex((t) => t.name === o.name);
    const selected = ids.length && ids.every((n) => selection.includes(n)),
      cue =
        k === "cue" &&
        state.calls.some(([s, n]) => s === o.sheet && n === o.number);
    const level = ids.length
      ? Math.max(...ids.map((n) => state.values[n]?.intensity || 0))
      : 0;
    const inactive =
      ["focusPalette", "effect"].includes(k) ||
      (k === "timeline" && timeline < 0) ||
      (k === "cue" && !state.show.sheets[o.sheet]?.[o.number]);
    const label =
      o.label ||
      {
        fixture: o.id,
        group: groupDisplayName(state.show, o.id) || "Group " + o.id,
        fader: "Ch " + o.id,
        groupFader: groupDisplayName(state.show, o.id) || "Group " + o.id,
        level: "At " + o.level + "%",
        release: "Release",
        cue: o.sheet + " · GO " + o.number,
        timeline: o.mode + " · " + o.name,
        status: state.armed ? "DMX LIVE" : "DMX off",
        disarm: "Stop all outputs",
      }[k] ||
      "";
    b.querySelector("span").textContent = label;
    const detail = b.querySelector("small");
    if (!b.contains(document.activeElement) || !b.querySelector("input"))
      detail.textContent = inactive
        ? "Unavailable"
        : ids.length && o.shape === "tile"
          ? Math.round(level) + "%"
          : k === "status"
            ? state.obs.timeline
              ? "OBS linked"
              : "OBS off"
            : k === "timeline"
              ? state.positions[timeline].toFixed(2) + " s"
              : "";
    const slider = b.querySelector("input");
    if (slider && document.activeElement !== slider) slider.value = level;
    b.title = [
      k,
      o.id ?? "",
      label,
      ids.length ? ids.join(", ") + " · " + level.toFixed(1) + "%" : "",
      inactive ? "Unavailable" : "",
      k === "colorPalette" ? "Selected RGB/W channels only" : "",
    ]
      .filter(Boolean)
      .join(" · ");
    b.classList.toggle(
      "active",
      !!(selected || cue || (k === "timeline" && state.playing[timeline])),
    );
    b.classList.toggle("unavailable", inactive);
    b.classList.toggle("lit", level > 0);
    b.style.setProperty(
      "--light",
      ids.length === 1 ? color(state.values[ids[0]]) : "var(--amber)",
    );
    if (o.shape !== "tile") {
      const rgb = o.color
        .slice(1)
        .match(/../g)
        .map((x) => parseInt(x, 16));
      b.style.color =
        rgb[0] * 0.299 + rgb[1] * 0.587 + rgb[2] * 0.114 > 145
          ? "#111722"
          : "white";
    }
    b.disabled =
      !edit && (inactive || (!operator() && !["fixture", "group"].includes(k)));
  }
  function transformView(custom = false) {
    if (custom) {
      el("Zoom").value = "custom";
      el("Zoom").querySelector('[value="custom"]').textContent =
        Math.round(scale * 100) + "% · Free";
    }
    board.style.transform =
      "translate(" + tx + "px," + ty + "px) scale(" + scale + ")";
    const step = 16 * scale;
    viewport.style.backgroundSize =
      (step < 8 ? 16 : step) + "px " + (step < 8 ? 16 : step) + "px";
    viewport.style.backgroundPosition = tx + "px " + ty + "px";
  }
  function fit() {
    const s = sheet(),
      flow = s?.responsive && !edit;
    viewport.classList.toggle("canvas", !!s && !flow);
    viewport.classList.toggle("grid", !!s && edit);
    board.classList.toggle("flow", !!flow);
    if (!s || !viewport.clientWidth || !viewport.clientHeight) return;
    if (flow) {
      board.style.transform = "none";
      return;
    }
    if (el("Zoom").value !== "custom") {
      const v = sheetView(
        s.items,
        viewport.clientWidth,
        viewport.clientHeight,
        el("Zoom").value,
      );
      scale = v.scale;
      tx = v.x;
      ty = v.y;
    }
    transformView();
  }
  let continuing = false,
    hand = false;
  const extend = (e) => continuing || e.ctrlKey || e.metaKey || e.shiftKey;
  function select(ids, add, toggle = true) {
    selection = magicSelection(selection, ids, add, toggle);
    continuing = !!selection.length;
    windowDraw();
  }
  el("Pan").onclick = () => {
    hand = !hand;
    el("Pan").setAttribute("aria-pressed", String(hand));
    viewport.classList.toggle("hand", hand);
  };
  function cancelGesture() {
    pan = null;
    el("Marquee").hidden = true;
    viewport.classList.remove("panning");
    for (const b of board.querySelectorAll(".candidate"))
      b.classList.remove("candidate");
  }
  viewport.onpointerdown = (e) => {
    if (
      !viewport.classList.contains("canvas") ||
      pan ||
      dragging ||
      ![0, 1].includes(e.button)
    )
      return;
    const b = e.target.closest(".msItem"),
      o = b && sheet().items[+b.dataset.i];
    const move = e.button === 1 || edit || hand;
    if (e.button === 0 && b && (edit || o.kind !== "fixture")) return;
    if (edit) {
      picked = -1;
      inspect();
    }
    e.preventDefault();
    viewport.setPointerCapture(e.pointerId);
    pan = {
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      tx,
      ty,
      move,
      first: o?.id,
      add: extend(e),
    };
    if (move) viewport.classList.add("panning");
  };
  viewport.onpointermove = (e) => {
    const p = pan;
    if (p?.id !== e.pointerId) return;
    if (p.move) {
      tx = p.tx + e.clientX - p.x;
      ty = p.ty + e.clientY - p.y;
      transformView(true);
      return;
    }
    if (!p.fixtures && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 4) return;
    p.fixtures ??= Array.from(board.querySelectorAll(".fixture"), (node) => {
      const { left, right, top, bottom } = node.getBoundingClientRect();
      return {
        node,
        id: sheet().items[+node.dataset.i].id,
        left,
        right,
        top,
        bottom,
      };
    });
    const box = {
      left: Math.min(p.x, e.clientX),
      right: Math.max(p.x, e.clientX),
      top: Math.min(p.y, e.clientY),
      bottom: Math.max(p.y, e.clientY),
    };
    const rect = viewport.getBoundingClientRect(),
      marquee = el("Marquee");
    marquee.hidden = false;
    Object.assign(marquee.style, {
      left: box.left - rect.left + "px",
      top: box.top - rect.top + "px",
      width: box.right - box.left + "px",
      height: box.bottom - box.top + "px",
    });
    const hit = new Set(inBox(box, p.fixtures));
    for (const f of p.fixtures)
      f.node.classList.toggle("candidate", hit.has(f));
    p.ids = Array.from(hit, (f) => f.id);
  };
  viewport.onpointerup = (e) => {
    const p = pan;
    if (p?.id !== e.pointerId) return;
    if (!p.move) viewport.onpointermove(e);
    cancelGesture();
    if (p.move) return;
    if (p.ids) select(p.ids, p.add, false);
    else if (p.first != null) select([p.first], p.add);
    else if (!e.shiftKey && !e.ctrlKey && !e.metaKey) select([], false);
  };
  viewport.onlostpointercapture = (e) => {
    if (pan?.id === e.pointerId) cancelGesture();
  };
  viewport.addEventListener(
    "wheel",
    (e) => {
      if (
        !viewport.classList.contains("canvas") ||
        e.ctrlKey ||
        e.metaKey ||
        dragging ||
        pan
      )
        return;
      e.preventDefault();
      const rect = viewport.getBoundingClientRect(),
        x = e.clientX - rect.left,
        y = e.clientY - rect.top;
      const delta = e.deltaY * (e.deltaMode ? 16 : 1);
      const next = Math.max(
        Math.min(scale, 0.001),
        Math.min(8, scale * Math.exp(-delta * 0.0015)),
      );
      tx = x - ((x - tx) * next) / scale;
      ty = y - ((y - ty) * next) / scale;
      scale = next;
      transformView(true);
    },
    { passive: false },
  );
  new ResizeObserver(fit).observe(viewport);
  el("Zoom").onchange = fit;
  function draw() {
    if (!state || view !== "Magic") return;
    if (owner !== state.name) {
      owner = state.name;
      idx = Math.max(
        0,
        sheets().findIndex((s) => s.name === initialSheet),
      );
      initialSheet = null;
      edit = false;
      reset();
    }
    if (!operator()) edit = false;
    if (!sheet()) {
      idx = 0;
      edit = false;
      reset();
    }
    const s = sheet();
    el("Tools").hidden = !edit;
    el("Run").hidden = !s || edit;
    el("Empty").hidden = !!s;
    el("Bounds").hidden = !s;
    for (const k of ["Start", "New", "Import"]) el(k).disabled = !operator();
    el("List").disabled = el("Export").disabled = el("Pop").disabled = !s;
    document.title =
      (s?.name || "Magic Sheets") + " · " + state.name + " · PilotAV";
    el("Edit").disabled = !operator() || !s;
    el("Edit").textContent = edit ? "Done editing" : "Edit layout";
    el("Edit").classList.toggle("primary", edit);
    if (last?.show !== state.show || last?.idx !== idx || last?.edit !== edit) {
      cancelGesture();
      if (hand && (edit || s?.responsive || last?.idx !== idx))
        el("Pan").click();
      el("Pan").hidden = !!s?.responsive;
      options(
        "List",
        s ? sheets().map((v, i) => [i, v.name]) : [["", "No sheets"]],
      );
      el("List").value = s ? idx : "";
      if (s) {
        if (dragging) dragging = null;
        board.classList.toggle("editing", edit);
        el("Flow").checked = s.responsive;
        if (edit) targets();
        build(s);
        fit();
      }
      last = { show: state.show, idx, edit };
    }
    if (!s) {
      fit();
      return;
    }
    el("Zoom").disabled = s.responsive && !edit;
    el("Undo").disabled = !undo.length;
    el("Redo").disabled = !redo.length;
    el("Batch").disabled = !selection.length;
    el("Hint").textContent = selection.length
      ? "Ch " + selection.join(", ")
      : "Click to add · Drag to select · Scroll to zoom";
    for (const b of el("Run").querySelectorAll("[data-cmd]"))
      b.disabled = !operator() || !selection.length;
    s.items.forEach(paint);
    if (edit && !dragging) inspect();
  }
  el("Clear").onclick = () => {
    select([], false);
  };
  function windowDraw() {
    populateCommand(selection, true);
    shareSelection(false, true);
    updateSelectionLabels();
    draw();
  }
  board.onclick = (e) => {
    const b = e.target.closest(".msItem");
    if (!b || edit) return;
    const i = +b.dataset.i,
      o = sheet().items[i],
      k = o.kind;
    if (["fixture", "group"].includes(k)) {
      select(members(o), extend(e));
      return;
    }
    if (!operator()) return;
    if (k === "colorPalette") send({ op: "magicColor", index: idx, item: i });
    if (k === "cue") send({ op: "command", line: "Go " + o.number }, o.sheet);
    if (k === "timeline")
      send({
        op: "transport",
        index: state.show.timelines.findIndex((t) => t.name === o.name),
        mode: o.mode,
      });
    if (k === "level" || k === "release") {
      if (!selection.length) return tell("Select fixtures first", true);
      command(k === "level" ? "At " + o.level : "Release");
    }
    if (k === "disarm") send({ op: "arm", enable: false });
  };
  board.onpointerdown = (e) => {
    if (!edit || e.button !== 0 || busy || dragging || pan) return;
    const b = e.target.closest(".msItem");
    picked = b ? +b.dataset.i : -1;
    inspect();
    if (!b) return;
    e.preventDefault();
    board.setPointerCapture(e.pointerId);
    dragging = {
      b,
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      resize: e.target.tagName === "U",
      rev: state.rev,
      o: sheet().items[picked],
    };
  };
  board.onpointermove = (e) => {
    const d = dragging;
    if (!d || d.id !== e.pointerId) return;
    const dx = Math.round((e.clientX - d.x) / scale),
      dy = Math.round((e.clientY - d.y) / scale),
      o = d.o;
    if (!dx && !dy && !d.next) return;
    const clamp = (n, min, max) => Math.min(max, Math.max(min, n));
    const angle = (o.angle * Math.PI) / 180,
      c = Math.cos(angle),
      s = Math.sin(angle);
    d.next = d.resize
      ? {
          w: clamp(o.w + Math.round(dx * c + dy * s), 32, 65535),
          h: clamp(o.h + Math.round(dy * c - dx * s), 24, 65535),
        }
      : {
          x: o.x + dx,
          y: o.y + dy,
        };
    geometry(d.b, { ...o, ...d.next });
  };
  board.onpointerup = (e) => {
    const d = dragging;
    if (!d || d.id !== e.pointerId) return;
    dragging = null;
    if (d.next)
      change(d.next, d.rev).then(() => {
        last = null;
        draw();
      });
  };
  board.onlostpointercapture = () => {
    if (dragging) {
      dragging = null;
      last = null;
      draw();
    }
  };
  return {
    draw,
    sheetName: () => sheet()?.name,
    updateGroupNumbers(before, after) {
      const removed = Object.keys(before).filter((id) => !after[id]);
      if (!removed.length) return;
      const added = Object.keys(after).filter((id) => !before[id]);
      if (removed.length !== 1 || added.length !== 1) {
        reset();
        return;
      }
      for (const history of [undo, redo]) {
        for (const snapshot of history) {
          for (const item of snapshot.items) {
            if (
              (item.kind === "group" || item.kind === "groupFader") &&
              item.id === Number(removed[0])
            )
              item.id = Number(added[0]);
          }
        }
      }
    },
    endSelection() {
      continuing = false;
    },
  };
}
