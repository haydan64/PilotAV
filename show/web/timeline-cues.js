"use strict";
function suggestCue(markers, time) {
  const prev = markers.filter((m) => m.time < time).at(-1)?.number,
    next = markers.find((m) => m.time > time)?.number;
  let n =
    prev == null
      ? time === 0
        ? 0
        : next == null
          ? 1
          : next / 2
      : next == null
        ? Math.floor(prev) + 1
        : (prev + next) / 2;
  const taken = new Set(markers.map((m) => m.number));
  if (!Number.isFinite(n) || taken.has(n)) {
    n = 0;
    while (taken.has(n)) n++;
  }
  return n;
}
// A lighting capture overlays a stopped clock without changing its transport.
function lightingState(transport, captured) {
  if (transport === "Playing" || transport === "Holding") return transport;
  return captured ? "Captured" : transport;
}
if (typeof module !== "undefined") module.exports = { suggestCue, lightingState };

function installTimelineCues() {
  const dialog = $("timelineCue"),
    jump = $("cueJump"),
    control = $("timelineControl");
  let editing,
    pending = false;
  const operator = () => state.user === "operator";
  const label = (m) => "Q" + m.number + (m.name ? " · " + m.name : "");
  const detail = (m) =>
    label(m) +
    " · " +
    m.time +
    " s · " +
    (m.pause ? "Pause" : "Continue") +
    (m.repeat ? " · Loop" : "");
  function draw(t, changed) {
    const enabled = !!t && operator();
    const status = t ? lightingState(state.transport[index()], state.preview === t.name) : "";
    const release = ["Playing", "Holding", "Captured"].includes(status);
    $("transportState").textContent = status;
    control.disabled = $("marker").disabled = !enabled;
    control.textContent = release ? "Release" : "Capture";
    control.title = release
      ? "Release timeline lighting and leave the playhead here"
      : "Show lighting at this playhead without playing. Changes live lights when armed.";
    control.onclick = () => release
      ? editTime("transport", { mode: "release" })
      : send({ op: "preview", index: index() });
    if (!changed) return;
    const old = jump.dataset.timeline === t?.name ? jump.value : "";
    jump.dataset.timeline = t?.name ?? "";
    jump.replaceChildren(
      ...(t?.markers ?? []).map((m) => new Option(detail(m), String(m.number))),
    );
    if (!jump.options.length) jump.add(new Option("No cues", ""));
    if (old !== "" && t?.markers.some((m) => m.number === Number(old)))
      jump.value = old;
    jump.disabled = !t?.markers.length;
    $("cueEdit").disabled = $("cueGo").disabled = !enabled || jump.disabled;
  }
  function flags(t, left, zoom) {
    return t.markers
      .map((m, i) => {
        const width = Math.max(
          4,
          Math.min(
            220,
            ((t.markers[i + 1]?.time ?? m.time + 220 / zoom) - m.time) * zoom -
              2,
          ),
        );
        return (
          '<button class="cueFlag" data-cue-index="' +
          i +
          '" title="' +
          esc(
            detail(m) +
              " · Click to edit, drag to move, Ctrl to bypass snapping",
          ) +
          '" aria-label="Edit ' +
          esc(detail(m)) +
          '" style="left:' +
          (left + m.time * zoom) +
          "px;width:" +
          width +
          'px">' +
          esc(label(m)) +
          (m.pause ? " Ⅱ" : " ▸") +
          (m.repeat ? " ↻" : "") +
          "</button>"
        );
      })
      .join("");
  }
  const roll = $("roll");
  let drag = null,
    blockClick = false;
  function cancelDrag() {
    if (!drag) return;
    const { flag, left, active } = drag;
    blockClick = active;
    drag = null;
    flag.classList.remove("moving", "snapped");
    flag.style.left = left;
    showSnapLine(null);
  }
  roll.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary || e.button !== 0) return;
    blockClick = false;
    const flag = e.target.closest("[data-cue-index]");
    if (!flag || drag || pending || busy || !operator()) return;
    const i = +flag.dataset.cueIndex;
    drag = {
      flag,
      i,
      left: flag.style.left,
      x: e.clientX,
      scroll: roll.scrollLeft,
      pointer: e.pointerId,
      rev: state.rev,
      ti: index(),
      timeline: current(),
      active: false,
    };
    flag.setPointerCapture(e.pointerId);
  });
  function project(e) {
    if (!drag || e.pointerId !== drag.pointer) return;
    const d = drag;
    if (d.rev !== state.rev || d.ti !== index() || !d.flag.isConnected) {
      cancelDrag();
      return;
    }
    const dx = e.clientX - d.x + roll.scrollLeft - d.scroll;
    if (!d.active && Math.abs(dx) < 3) return;
    d.active = true;
    const zoom = num("zoom"),
      marker = d.timeline.markers[d.i];
    const raw = Math.max(
      0,
      Math.round((marker.time + dx / zoom) * 1000) / 1000,
    );
    const { start, edge } = snapTimeline(d.timeline, raw, zoom, {
      marker: true,
      bypass: e.ctrlKey,
    });
    d.flag.style.left = num("labels") + start * zoom + "px";
    d.flag.classList.add("moving");
    d.flag.classList.toggle("snapped", edge !== null);
    showSnapLine(edge);
    tell(
      label(marker) +
        " · " +
        start.toFixed(3) +
        " s" +
        (edge !== null ? " · Snapped" : ""),
    );
    return start;
  }
  roll.addEventListener("pointermove", project);
  roll.addEventListener("pointerup", async (e) => {
    if (!drag || e.pointerId !== drag.pointer) return;
    const d = drag,
      time = project(e);
    cancelDrag();
    if (time == null) return;
    const markers = d.timeline.markers.slice(),
      marker = markers[d.i];
    if (time === marker.time) return;
    if (markers.some((m, j) => j !== d.i && Math.abs(m.time - time) < 1e-8))
      return tell("Another cue is already at that time.", true);
    markers[d.i] = { ...marker, time };
    markers.sort((a, b) => a.time - b.time);
    if (await send({ op: "markers", index: d.ti, rev: d.rev, markers })) {
      jump.value = String(marker.number);
      tell(label(marker) + " moved to " + time.toFixed(3) + " s");
    }
  });
  roll.addEventListener(
    "click",
    (e) => {
      if (blockClick && e.detail && e.target.closest("[data-cue-index]")) {
        e.stopImmediatePropagation();
        e.preventDefault();
        blockClick = false;
      }
    },
    true,
  );
  for (const event of ["pointercancel", "lostpointercapture"])
    roll.addEventListener(event, (e) => {
      if (drag?.pointer === e.pointerId) cancelDrag();
    });
  document.addEventListener("keydown", (e) => {
    if (drag && e.key === "Escape") {
      cancelDrag();
      tell("Cue move canceled");
    }
  });
  function go(i) {
    const m = current()?.markers[i];
    if (m && operator())
      return editTime("transport", { mode: "goto", cue: m.number });
  }
  function open(time, i = -1) {
    if (!operator() || !current() || pending) return;
    const markers = current().markers,
      m = markers[i];
    editing = { markers, i, index: index(), rev: state.rev };
    $("cueHeading").textContent = m ? "Edit timeline cue" : "Add timeline cue";
    $("tcNumber").value = m?.number ?? suggestCue(markers, time);
    $("tcTime").value = time;
    $("tcName").value = m?.name ?? "";
    $("tcArrival").value = m && !m.pause ? "continue" : "pause";
    $("tcLoop").checked = !!m?.repeat;
    $("tcError").textContent = "";
    $("tcDelete").hidden = !m;
    dialog.showModal();
    $("tcName").focus();
  }
  function edit(i) {
    const marker = current()?.markers[i];
    if (marker) open(marker.time, i);
  }
  function add(time) {
    const i = current()?.markers.findIndex((m) => m.time === time);
    if (i >= 0) edit(i);
    else open(time);
  }
  async function save(remove) {
    if (pending) return;
    const { markers, i, index: ti, rev } = editing;
    const result = markers.filter((_, j) => j !== i);
    const number = num("tcNumber"),
      time = num("tcTime");
    const error = $("tcError");
    if (remove) {
      if (
        i < 0 ||
        !(await ask("Delete " + label(markers[i]) + " from this timeline?"))
      )
        return;
    } else {
      if (result.some((m) => m.number === number))
        return (error.textContent = "That cue number is already in use.");
      if (result.some((m) => m.time === time))
        return (error.textContent = "There is already a cue at this time.");
      result.push({
        number,
        time,
        name: val("tcName"),
        pause: val("tcArrival") === "pause",
        repeat: $("tcLoop").checked,
      });
      result.sort((a, b) => a.time - b.time);
    }
    pending = true;
    try {
      if (await send({ op: "markers", index: ti, rev, markers: result })) {
        if (!remove) jump.value = String(number);
        dialog.close();
      } else
        error.textContent = $("feedback").textContent || "Cue change failed";
    } finally {
      pending = false;
    }
  }
  $("tcCancel").onclick = () => dialog.close();
  $("tcDelete").onclick = () => save(true);
  submit("timelineCueForm", () => save(false));
  $("marker").onclick = () => add(current().position);
  const selected = () =>
    current().markers.findIndex((m) => m.number === Number(jump.value));
  $("cueEdit").onclick = () => edit(selected());
  $("cueGo").onclick = () => go(selected());
  $("releasePreview").onclick = () => send({ op: "preview", index: null });
  return { draw, flags, add, edit, go };
}
