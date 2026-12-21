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
if (typeof module !== "undefined") module.exports = { suggestCue };

function installTimelineCues() {
  const dialog = $("timelineCue"),
    jump = $("cueJump"),
    preview = $("previewLights");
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
    const enabled = !!t && operator(),
      active = !!t && state.preview === t.name;
    preview.disabled = $("marker").disabled = !enabled;
    preview.setAttribute("aria-pressed", String(active));
    preview.textContent = active ? "Preview on" : "Preview lights";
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
          esc(detail(m)) +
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
  preview.onclick = () =>
    send({
      op: "preview",
      index: state.preview === current().name ? null : index(),
    });
  return { draw, flags, add, edit, go };
}
