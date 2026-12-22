"use strict";
const $ = (id) => document.getElementById(id),
  all = (q) => [...document.querySelectorAll(q)];
const esc = (s) =>
  String(s).replace(/[&<>"']/g, (c) => "&#" + c.charCodeAt(0) + ";");
const num = (id) => Number($(id).value),
  val = (id) => $(id).value.trim();
let state,
  selection = [],
  view = "Fixtures",
  token = sessionStorage.pilotav,
  online = false,
  busy = false,
  reading = false;
const pages = all("section").map((x) => x.id);
all(".logo").forEach((x) => x.append($("brand").content.cloneNode(true)));
function ask(message, initial = null) {
  const dialog = $("question");
  $("questionText").textContent = message;
  $("answer").hidden = initial === null;
  $("answer").value = initial ?? "";
  dialog.returnValue = "";
  dialog.showModal();
  if (initial !== null) $("answer").select();
  return new Promise((resolve) => {
    dialog.onclose = () =>
      resolve(
        dialog.returnValue === "ok"
          ? initial === null
            ? true
            : $("answer").value
          : null,
      );
  });
}
function tell(s, err = false) {
  $("feedback").textContent = s;
  $("feedback").className = err ? "err" : "";
}
function showPage(name) {
  view = pages.includes(name) ? name : "Fixtures";
  location.hash = view;
  document.title = view + " · PilotAV";
  pages.forEach((id) => ($(id).hidden = id !== view));
  all("nav button").forEach((b) =>
    b.classList.toggle("on", b.dataset.page === view),
  );
  if (state) draw(true);
}
pages.forEach((id) => {
  const b = document.createElement("button");
  b.dataset.page = id;
  b.textContent = id === "Magic" ? "Magic Sheets" : id;
  b.onclick = () => showPage(id);
  document.querySelector("nav").append(b);
});
showPage(location.hash.slice(1));
// Pop-outs inherit a copy of sessionStorage from their opener. Share only selection,
// never credentials or control commands, over a desk-specific same-origin channel.
const linkId = (sessionStorage.pilotavLink ||= Array.from(
  crypto.getRandomValues(new Uint32Array(4)),
).join("-"));
const deskLink =
  typeof BroadcastChannel === "function"
    ? new BroadcastChannel("pilotav-" + linkId)
    : null;
const seed = JSON.parse(sessionStorage.pilotavPopout || "null");
delete sessionStorage.pilotavPopout;
let initialSheet = seed?.sheet,
  initialSelection = seed?.selection;
function popOut() {
  const url = new URL(location.href);
  url.hash = view;
  sessionStorage.pilotavPopout = JSON.stringify({
    show: state.name,
    sheet: view === "Magic" ? magic.sheetName() : null,
    selection,
  });
  const popup = window.open(
    url.href,
    "_blank",
    "popup=yes,width=1120,height=780,resizable=yes,scrollbars=yes",
  );
  delete sessionStorage.pilotavPopout;
  if (!popup) tell("Allow pop-up windows for PilotAV and retry", true);
  else popup.focus();
}
$("window").onclick = $("msPop").onclick = popOut;
function parameterDrawer(open) {
  $("parameterDrawer").hidden = !open;
  for (const b of all("[data-drawer]")) {
    b.setAttribute("aria-expanded", String(open));
    b.textContent = open ? "Parameters ▾" : "Parameters ▴";
  }
  if (open) drawParameters();
}
all("[data-drawer]").forEach(
  (b) => (b.onclick = () => parameterDrawer($("parameterDrawer").hidden)),
);
$("closeParams").onclick = () => parameterDrawer(false);
function drawParameters() {
  if ($("parameterDrawer").hidden) return;
  const panel = $("paramSliders"),
    params = new Map();
  const priority = [
    "intensity",
    "red",
    "green",
    "blue",
    "white",
    "amber",
    "uv",
    "pan",
    "tilt",
    "zoom",
    "focus",
    "shutter",
    "strobe",
  ];
  for (const id of selection) {
    for (const [name, value] of Object.entries(state.values[id] || {})) {
      if (name === "reserved") continue;
      if (!params.has(name)) params.set(name, []);
      params.get(name).push(value);
    }
  }
  $("paramSummary").textContent = selection.length
    ? "Ch " + selection.join(", ")
    : "Select fixtures on a Magic Sheet or in Fixtures";
  const names = [...params.keys()].sort(
    (a, b) =>
      (priority.indexOf(a) < 0 ? 100 : priority.indexOf(a)) -
        (priority.indexOf(b) < 0 ? 100 : priority.indexOf(b)) ||
      a.localeCompare(b),
  );
  const signature = JSON.stringify([state.name, state.user, selection, names]);
  if (panel.dataset.signature !== signature) {
    panel.dataset.signature = signature;
    panel.replaceChildren(
      ...names.map((name) => {
        const item = document.createElement("div");
        item.innerHTML =
          '<div class="row"><strong></strong><small></small></div><div class="row"><input type="range" min="0" max="100" step="0.1"><input type="number" min="0" max="100" step="any">%</div>';
        const [slider, number] = item.querySelectorAll("input");
        const label =
          name === "uv" ? "UV" : name[0].toUpperCase() + name.slice(1);
        item.querySelector("strong").textContent = label;
        item.querySelector("small").textContent =
          params.get(name).length + " / " + selection.length;
        slider.setAttribute("aria-label", label + " slider");
        number.setAttribute("aria-label", label + " percentage");
        slider.disabled = number.disabled = state.user !== "operator";
        slider.oninput = () => (number.value = slider.value);
        number.oninput = () => {
          if (number.value !== "") slider.value = number.value;
        };
        slider.onchange = number.onchange = async () => {
          if (panel.dataset.signature !== signature || !item.isConnected)
            return;
          if (number.value === "" || !number.checkValidity()) {
            number.reportValidity();
            return;
          }
          await send({ op: "parameter", name, value: Number(number.value) });
          if (item.isConnected) {
            if (item.contains(document.activeElement))
              document.activeElement.blur();
            drawParameters();
          }
        };
        return item;
      }),
    );
  }
  names.forEach((name, i) => {
    const item = panel.children[i],
      levels = params.get(name);
    if (item.contains(document.activeElement)) return;
    const [slider, number] = item.querySelectorAll("input"),
      mixed = levels.some((v) => v !== levels[0]);
    slider.value = levels.reduce((a, b) => a + b, 0) / levels.length;
    number.value = mixed ? "" : +levels[0].toFixed(3);
    number.placeholder = mixed ? "Mixed" : "";
    item.classList.toggle("mixed", mixed);
  });
}
function updateSelectionLabels() {
  const ids = selection.join(", "),
    summary = selection.length ? "Ch " + ids : "No fixtures selected";
  $("selected").textContent = selection.length + " selected";
  drawParameters();
  $("selected").title = summary;
  $("cueSelection").textContent = summary;
  $("selectionCount").textContent = "Shared track (" + selection.length + ")";
  $("selectionTrack").title = "One track for " + summary;
  $("selectionTrack").disabled =
    !selection.length ||
    state.user !== "operator" ||
    !state.show.timelines.length;
}
let commandPrefix = "";
function populateCommand(ids, local = false) {
  const input = $("cmd");
  const draft = sheetDraft(input.value, commandPrefix, ids);
  commandPrefix = draft.prefix;
  if (input.value !== draft.value) input.value = draft.value;
  if (
    local &&
    commandPrefix &&
    state.user === "operator" &&
    !matchMedia("(pointer: coarse)").matches
  ) {
    input.focus({ preventScroll: true });
    input.setSelectionRange(input.value.length, input.value.length);
  }
}
function clearGeneratedCommand() {
  if (commandPrefix && $("cmd").value === commandPrefix) {
    $("cmd").value = "";
    commandPrefix = "";
  }
}
$("cmd").oninput = () => {
  if (!$("cmd").value.startsWith(commandPrefix)) commandPrefix = "";
};
function shareSelection(done, fromSheet = false) {
  deskLink?.postMessage({ show: state.name, selection, done, fromSheet });
}
function pickedFixtures() {
  if (commandPrefix) populateCommand(selection);
  magic.endSelection();
  shareSelection(false);
  draw(true);
}
if (deskLink)
  deskLink.onmessage = ({ data }) => {
    if (
      !online ||
      !token ||
      !data ||
      data.show !== state.name ||
      !Array.isArray(data.selection)
    )
      return;
    const next = data.selection.filter(
      (n) => Number.isInteger(n) && state.values[n],
    );
    if (data.done) {
      magic.endSelection();
      clearGeneratedCommand();
    } else if (data.fromSheet || commandPrefix) populateCommand(next);
    if (selection.join(",") !== next.join(",")) {
      selection = next;
      updateSelectionLabels();
      if (view === "Magic") magic.draw();
      if (view === "Fixtures" || view === "Groups") draw(true);
    }
    if (data.done) sync();
  };
async function api(path, body) {
  const r = await fetch("/" + path, {
    method: body ? "POST" : "GET",
    headers: {
      Authorization: token || "",
      "Content-Type": "application/json",
      ...(path === "state" && online && state
        ? {
            "X-Show-Revision": state.rev,
            "X-Frame-Generation": state.generation,
          }
        : {}),
    },
    body: JSON.stringify(body),
    cache: "no-store",
    signal: AbortSignal.timeout(5000),
  });
  if (r.status === 401) {
    token = "";
    delete sessionStorage.pilotav;
    document.querySelector("main").hidden = true;
    $("login").hidden = false;
  }
  if (!r.ok) throw Error(await r.text());
  return r.json();
}
function connection(ok) {
  online = ok;
  $("offline").hidden = ok;
  for (const el of [
    $("parameterDrawer"),
    $("desk"),
    $("blind"),
    $("files"),
    $("console"),
    $("file"),
    $("outputToggle"),
    $("outputMenu"),
  ])
    el.inert = !ok;
  if (!ok) {
    if ($("outputMenu").matches(":popover-open")) $("outputMenu").hidePopover();
    closeTimelineMenu();
    for (const modal of all("dialog[open]")) modal.close("cancel");
    $("cmd").value = "";
    commandPrefix = "";
    $("mode").textContent = "Offline";
  }
}
async function sync(force = false) {
  if (!token || reading || busy) return;
  reading = true;
  try {
    const data = await api("state");
    if (busy) return;
    const changed =
      !online ||
      data.rev !== state?.rev ||
      data.obsDevices.some((d,i) => d.duration !== state?.obsDevices?.[i]?.duration) ||
      force;
    if (!online || data.name !== state?.name) {
      selection =
        data.name === seed?.show && initialSelection ? initialSelection : [];
      commandPrefix = "";
      $("cmd").value = "";
      if (initialSelection && seed?.sheet && data.name === seed.show)
        populateCommand(selection.filter((n) => data.values[n]));
      initialSelection = null;
      resetClip();
    }
    if (data.show && state?.name === data.name) {
      magic.updateGroupNumbers(state.show.patch.groups, data.show.patch.groups);
    }
    state = { ...state, ...data };
    state.show.timelines.forEach((t, i) => (t.position = data.positions[i]));
    selection = selection.filter((n) => state.values[n]);
    connection(true);
    $("login").hidden = true;
    document.querySelector("main").hidden = false;
    draw(changed, changed || !!data.values);
  } catch (e) {
    connection(false);
    tell(e.message, true);
  } finally {
    reading = false;
  }
}
async function send(action, sheet = val("sheet") || "Main") {
  if (!online) return false;
  // A save or edit can take seconds. Safety requests are revision-independent
  // on the server and must not clear the in-flight edit's busy flag.
  if (busy) {
    if (!((action.op === "arm" && action.enable === false) ||
          action.op === "stopLighting")) return false;
    try {
      await api("action", { rev: state.rev, action });
      tell(action.op === "stopLighting" ? "Lighting stop requested" : "All output stops requested");
      return true;
    } catch (err) {
      tell("Output stop unconfirmed. " + err.message, true);
      return false;
    } finally {
      await sync(true);
    }
  }
  busy = true;
  const sentSelection = selection;
  let seekOnly = false;
  try {
    const r = await api("action", {
      rev: action.rev ?? state.rev,
      selection,
      sheet,
      action,
    });
    if (
      selection === sentSelection ||
      selection.join(",") === sentSelection.join(",")
    )
      selection = r.selection || [];
    if (
      [
        "command",
        "magicColor",
        "parameter",
        "transport",
        "arm",
        "record",
        "track",
        "tracks",
        "clip",
        "brush",
        "editPatch",
        "open",
        "new",
      ].includes(action.op)
    ) {
      magic.endSelection();
      clearGeneratedCommand();
      shareSelection(true);
    }
    // A successful seek changes no show structure. Request only the
    // clock/frame delta unless another operator has edited since this seek.
    if (
      action.op === "transport" &&
      action.mode === "seek" &&
      r.rev === state.rev + 1
    ) {
      state.rev = r.rev;
      seekOnly = true;
    }
    if (action.op === "arm")
      tell(action.enable ? "Lighting enabled" : "Lighting off · Playback stops requested · OBS control released");
    else if (action.op === "stopLighting") tell("Lighting off");
    else tell(action.line || action.op + " · OK");
    return true;
  } catch (e) {
    tell(e.message, true);
    if (e.name === "TypeError" || e.name === "TimeoutError") connection(false);
    return false;
  } finally {
    busy = false;
    while (reading) await new Promise((resolve) => setTimeout(resolve, 10));
    await sync(!seekOnly);
  }
}
$("login").onsubmit = async (e) => {
  e.preventDefault();
  try {
    token = sessionStorage.pilotav = (
      await api("login", { user: val("user"), password: $("password").value })
    ).token;
    $("password").value = "";
    $("error").textContent = "";
    await sync();
  } catch (e) {
    $("error").textContent = e.message;
  }
};
$("logout").onclick = async () => {
  try {
    await api("action", { rev: state.rev, action: { op: "logout" } });
  } finally {
    delete sessionStorage.pilotav;
    location.reload();
  }
};
function listVersions(item) {
  $("versions").hidden = !item?.versions?.length;
  $("versionList").replaceChildren();
  for (const id of item?.versions || []) {
    $("versionList").append(
      new Option(new Date(id).toLocaleString(), String(id)),
    );
  }
}
$("file").onclick = async () => {
  $("name").value = state.name;
  $("libraryError").textContent = "";
  $("library").textContent = "Loading…";
  listVersions(null);
  $("files").showModal();
  try {
    const files = await api("files");
    const shows = files.filter((f) => f.source === "show");
    const update = () =>
      listVersions(shows.find((f) => f.name === val("name")));
    $("name").oninput = update;
    update();
    $("library").replaceChildren();
    if (!files.length) $("library").textContent = "No saved shows yet";
    for (const f of files) {
      const row = document.createElement("button");
      row.type = "button";
      const label = document.createElement("strong");
      label.textContent = f.name;
      const kind = document.createElement("span");
      kind.textContent = f.versions === null ? "Unreadable" : f.source;
      const date = document.createElement("small");
      date.textContent = new Date(f.modified).toLocaleString();
      row.append(label, kind, date);
      row.onclick = () => {
        $("name").value = f.name;
        update();
        for (const b of $("library").children)
          b.classList.toggle("on", b === row);
        $("libraryError").textContent = "";
        $(f.source === "show" ? "open" : f.source).focus();
      };
      $("library").append(row);
    }
  } catch (e) {
    $("library").textContent = "";
    $("libraryError").textContent = e.message;
  }
};
$("cancel").onclick = () => $("files").close();
for (const id of [
  "new",
  "open",
  "backup",
  "autosave",
  "save",
  "restoreVersion",
])
  $(id).onclick = async () => {
    const name = val("name"),
      rev = state.rev;
    const version = id === "restoreVersion" ? num("versionList") : null;
    if (!name) {
      $("libraryError").textContent = "Enter a show name";
      return;
    }
    const actionName =
      id === "restoreVersion"
        ? "Open version from " + new Date(version).toLocaleString()
        : id;
    const question =
      id === "save"
        ? "Save the current look as " +
          name +
          " and replace any file of this name?"
        : actionName +
          " · " +
          name +
          "? This disarms output and replaces unsaved changes.";
    if (!(await ask(question))) return;
    if (
      await send({
        rev,
        op: ["new", "save"].includes(id) ? id : "open",
        name,
        version,
        backup: id === "backup",
        autosave: id === "autosave",
      })
    ) {
      $("files").close();
      if (id !== "save") {
        resetClip();
        expanded.clear();
        draw(true);
      }
    } else $("libraryError").textContent = $("feedback").textContent;
  };
function submit(id, fn) {
  $(id).onsubmit = (e) => {
    e.preventDefault();
    fn(Object.fromEntries(new FormData(e.target)));
  };
}
let fixtureDefinition, importing = false, library = [];
const definitionMode = $("definitionMode");
function clearDefinition() {
  fixtureDefinition = null;
  $("definitionFile").value = "";
  $("fixtureModel").value = "";
  definitionMode.hidden = $("clearDefinition").hidden = $("fixtureMap").hidden = true;
  $("patch").elements.profile.disabled = false;
}
function previewMode() {
  const mode = fixtureDefinition?.modes[definitionMode.selectedIndex];
  if (!mode) return;
  $("fixtureMap").innerHTML = "<strong>" + esc(mode.footprint) + " DMX slots</strong>" +
    statusTable(["Parameter", "Coarse / fine", "Home %", "Physical / ranges"],
      mode.parameters.map(p=>[p.name,[p.coarse,p.fine].filter(Boolean).join(" / "),
        p.initial == null ? "Profile" : Number(p.initial).toFixed(2),
        [p.physical?.join(" … "),...(p.ranges||[]).map(r=>r.name+" "+r.low+"–"+r.high)].filter(Boolean).join(" · ")]));
}
function useDefinition(d) {
  if (!Array.isArray(d.modes) || !d.modes.length || d.modes.length>64 ||
      d.modes.some(m=>!Array.isArray(m.parameters))) throw Error("Invalid fixture modes");
  fixtureDefinition=d;
  definitionMode.replaceChildren(...d.modes.map(m=>
    new Option(d.model+" / "+m.name+" ("+m.footprint+" slots)",m.name)));
  definitionMode.hidden=$("clearDefinition").hidden=$("fixtureMap").hidden=false;
  $("patch").elements.profile.disabled=true;
  previewMode();
}
function showModels() {
  const maker=val("fixtureMaker");
  $("fixtureModel").replaceChildren(new Option("Basic profile",""),
    ...library.filter(d=>!maker || maker===d.manufacturer)
      .map(d=>new Option(d.manufacturer+" · "+d.model+" ("+d.modes+") · "+d.id.slice(0,6),d.id)));
}
async function refreshProfiles() {
  library=(await api("fixtures")).sort((a,b)=>a.manufacturer.localeCompare(b.manufacturer)||a.model.localeCompare(b.model));
  $("fixtureMaker").replaceChildren(new Option("All manufacturers",""),
    ...[...new Set(library.map(d=>d.manufacturer))].map(s=>new Option(s,s)));
  showModels();
}
$("addPatch").ontoggle=async()=>{
  if ($("addPatch").open && !importing && !fixtureDefinition && state?.user==="operator")
    try { await refreshProfiles(); } catch(e) { tell(e.message,true); }
};
$("fixtureMaker").onchange=()=>{clearDefinition();showModels();};
$("fixtureModel").onchange=async()=>{
  const id=val("fixtureModel");
  clearDefinition();
  if(!id) return;
  $("fixtureModel").value=id;
  importing=true;
  try{
    const d=await api("fixtures?id="+id);
    if(val("fixtureModel")===id) useDefinition(d);
  }catch(e){clearDefinition();tell(e.message,true);}
  finally{importing=false;}
};
$("clearDefinition").onclick=clearDefinition;
definitionMode.onchange=previewMode;
async function importProfiles(files) {
  if(importing || !files.length) return;
  importing=true;
  clearDefinition();
  const report=[];
  let chosen;
  const controls=["definitionFile","fixtureMaker","fixtureModel","clearDefinition"];
  for(const id of controls) $(id).disabled=true;
  try{
    for(const file of files) {
      $("fixtureReport").textContent="Reading "+file.name;
      try{
        if(/\.gdtf$/i.test(file.name)){
          if(file.size>32*1024*1024) throw Error("Archive exceeds 32 MiB");
          const response=await fetch("/fixtures",{method:"POST",headers:{Authorization:token},
            body:file,signal:AbortSignal.timeout(35000)});
          if(!response.ok) throw Error(await response.text());
          const result=await response.json();
          chosen=result;
          report.push(file.name+" · Library · "+result.definition.modes.length+" modes",...result.warnings);
        }else if(/\.json$/i.test(file.name)){
          if(file.size>512*1024) throw Error("Definition exceeds 512 KiB");
          chosen={definition:JSON.parse(await file.text())};
          report.push(file.name+" · JSON preview only");
        }else throw Error("Expected GDTF or JSON");
      }catch(e){report.push(file.name+" · "+e.message);}
    }
    if(chosen?.id) await refreshProfiles();
    if(chosen){
      $("fixtureModel").value=chosen.id||"";
      useDefinition(chosen.definition);
    }
  }catch(e){clearDefinition();report.push(e.message);}
  finally{
    for(const id of controls) $(id).disabled=false;
    $("fixtureReport").textContent=report.join("\n");
    importing=false;
  }
}
$("definitionFile").onchange=e=>importProfiles([...e.target.files]);
for (const event of ["dragover","dragleave","drop"]) $("fixtureDrop").addEventListener(event,e=>{
  e.preventDefault();
  $("fixtureDrop").classList.toggle("over",event==="dragover");
  if(event==="drop") importProfiles([...e.dataTransfer.files]);
});
submit("patch", async (p) => {
  if (importing) return tell("Wait for the definition to load");
  const definition = fixtureDefinition;
  const mode = definition?.modes[definitionMode.selectedIndex];
  if (
    await send({
      op: "patch",
      definition, mode: mode?.name,
      first: +p.first,
      count: +p.count,
      fixture: {
        label: p.label,
        address: +p.address,
        universe: +p.universe,
        profile: p.profile ?? "",
      },
    })
  ) {
    const fields = $("patch").elements;
    fields.first.value = +p.first + +p.count;
    fields.address.value =
      +p.address +
      p.count *
        (mode?.footprint || { Dimmer: 1, RGB: 3, RGBW: 4, IRGB: 4, Mover: 12 }[p.profile] ||
          p.profile.split(",").length);
  }
});
function focusLabel() {
  $("newLabel").scrollIntoView({ block: "nearest" });
  $("newLabel").select();
}
$("labelFixtures").onclick = focusLabel;
let labelKey = "";
function drawLabelEditor() {
  const ids = selection.length
    ? selection.slice()
    : state.locating
      ? [state.locating]
      : [];
  const labels = ids.map((id) => state.show.patch.fixtures[id].label);
  const key = JSON.stringify([state.name, ids, labels, state.user]);
  $("addPatch").hidden = state.armed || state.user !== "operator";
  $("patchLocked").hidden = !state.armed || state.user !== "operator";
  if (key === labelKey) return;
  labelKey = key;
  const input = $("newLabel"),
    save = $("applyLabel"),
    feedback = $("labelFeedback");
  const mixed = new Set(labels).size > 1;
  $("labelChannels").textContent = ids.length
    ? (selection.length ? "Ch " : "Locating Ch ") + ids.join(", ")
    : "Select a fixture";
  input.disabled = $("labelFixtures").disabled =
    !ids.length || state.user !== "operator";
  input.value = mixed ? "" : (labels[0] ?? "");
  input.placeholder = mixed
    ? "Multiple labels"
    : ids.length
      ? "Unlabeled"
      : "Select a row first";
  save.textContent =
    ids.length > 1 ? "Save label for " + ids.length : "Save label";
  save.disabled = true;
  feedback.textContent = "";
  input.oninput = () => {
    save.disabled = input.disabled || (!mixed && input.value === labels[0]);
    feedback.textContent = "";
  };
  submit("labelForm", async () => {
    if (save.disabled || labelKey !== key) return;
    const label = input.value;
    if (
      mixed &&
      !label &&
      !confirm("Clear all " + ids.length + " fixture labels?")
    )
      return;
    const ok = await send({ op: "labelFixtures", ids, label });
    if (ok) {
      if (
        ids.join(",") ===
        (selection.length ? selection : [state.locating]).join(",")
      )
        feedback.textContent = label ? "Label updated" : "Label cleared";
      tell("Updated label · Ch " + ids.join(", "));
    } else if (labelKey === key)
      feedback.textContent = $("feedback").textContent;
  });
}
function patchFields() {
  const op = val("operation");
  const place = op === "repatch" || op === "duplicate";
  $("moveFields").hidden = $("allowWrap").hidden = !place;
  $("newUniverse").disabled = $("newAddress").disabled = !place;
  $("copyFirst").hidden = $("newChannel").disabled = op !== "duplicate";
  $("removeWarning").hidden = op !== "remove";
  $("applyPatch").textContent = op === "remove" ? "Remove fixtures" : "Apply";
  $("patchError").textContent = "";
}
$("operation").onchange = patchFields;
$("cancelPatch").onclick = () => $("patchDialog").close();
$("manage").onclick = () => {
  const fixtures = state.show.patch.fixtures;
  const source = fixtures[selection[0]];
  if (!source) return;
  const rev = state.rev;
  $("editIds").textContent = selection.join(", ");
  $("newUniverse").value = source.universe || "";
  $("newAddress").value = source.address || "";
  $("newChannel").value = Number(Object.keys(fixtures).at(-1)) + 1;
  $("operation").value = "repatch";
  $("wrap").checked = false;
  patchFields();
  $("patchDialog").showModal();
  submit("editPatch", async () => {
    const mode = val("operation");
    const edit = { mode };
    if (mode === "duplicate") edit.first = num("newChannel");
    if (mode === "repatch" || mode === "duplicate") {
      edit.universe = num("newUniverse");
      edit.address = num("newAddress");
      edit.wrap = $("wrap").checked;
    }
    if (
      mode === "remove" &&
      !(await ask(
        "Remove the listed fixtures and clear timeline undo history?",
      ))
    )
      return;
    if (await send({ op: "editPatch", rev, edit })) $("patchDialog").close();
    else $("patchError").textContent = $("feedback").textContent;
  });
};
const groupEditor = createGroupEditor();
const effectEditor = createEffectEditor();
submit("group", async (g) => {
  const rev = state.rev;
  if (
    state.show.patch.groups[g.id] &&
    !(await ask("Replace the members of Group " + g.id + "?"))
  )
    return;
  return send({ op: "group", id: +g.id, members: g.members, rev });
});
submit("route", (r) =>
  send({ op: "map", logical: +r.logical, output: +r.output }),
);
submit("record", (r) =>
  send({
    op: "record",
    name: r.name,
    number: +r.number,
    delay: +r.delay,
    fade: +r.fade,
  }),
);
const command = (line) => send({ op: "command", line });
$("clearCmd").onclick = () => {
  commandPrefix = "";
  $("cmd").value = "";
  selection = [];
  pickedFixtures();
  $("cmd").focus();
};
submit("console", async () => {
  const draft = $("cmd").value,
    line = sheetCommand(draft, commandPrefix);
  if (line && (await command(line)) && $("cmd").value === draft) {
    $("cmd").value = "";
    commandPrefix = "";
  }
});
all("[data-cmd]").forEach((b) => (b.onclick = () => command(b.dataset.cmd)));
const color = (p, scale = (p.intensity ?? 100) / 100) =>
  "rgb(" +
  ["red", "green", "blue"]
    .map((k) => Math.round((p[k] ?? 100) * 2.55 * scale))
    .join(",") +
  ")";
function visible() {
  const q = val("filter").toLowerCase(),
    patch = state.show.patch;
  return Object.keys(patch.fixtures)
    .map(Number)
    .filter((n) => {
      const f = patch.fixtures[n];
      return (
        (!$("lit").checked || state.values[n].intensity > 0) &&
        (q.startsWith("group ")
          ? patch.groups[q.slice(6)]?.includes(n)
          : [
              n,
              f.label,
              f.model,
              f.profile,
              f.universe ? "u" + f.universe : "unpatched",
            ]
              .join(" ")
              .toLowerCase()
              .includes(q))
      );
    });
}
$("filter").oninput = $("lit").onchange = () => draw(true);
$("all").onclick = () => {
  selection = visible();
  pickedFixtures();
};
function releaseLocate() {
  if (state.locating)
    return send({ op: "locate", id: state.locating, enable: false });
}
$("releaseLocate").onclick = releaseLocate;
function locateFixture(id, configure) {
  if (state.locating === id && !configure) return releaseLocate();
  const f = state.show.patch.fixtures[id],
    profile = state.locateProfiles[id];
  if (!profile) return;
  const rev = state.rev;
  let open = profile.open;
  if (profile.shutter && open == null) {
    const key = JSON.stringify(["locate", state.name, f.model, f.profile]);
    let stored = sessionStorage.getItem(key);
    if (configure || stored == null) {
      const input = prompt(
        "What shutter setting holds this light open without strobing?\n" +
          (f.model || f.profile) +
          "\nEnter the working percentage with a % sign (e.g. 100%), or a raw DMX value (0–255). A plain 100 means 39.2%.\nShift-click Locate to change this profile in this tab.",
        stored ?? "",
      );
      if (input === null) return;
      const value = input.trim();
      if (/^\d{1,3}(?:\.\d+)?%$/.test(value) && parseFloat(value) <= 100)
        stored = String(Math.round((parseFloat(value) * 255) / 100));
      else if (/^\d{1,3}$/.test(value) && Number(value) <= 255) stored = value;
      else
        return tell(
          "Use a percentage from 0% to 100% or a DMX value from 0 to 255",
          true,
        );
      sessionStorage.setItem(key, stored);
    }
    open = Number(stored);
  }
  return send({ op: "locate", id, open, rev, enable: true });
}
$("fixtures").onclick = (e) => {
  const n = Number(e.target.closest("tr")?.dataset.id);
  if (!n) return;
  if (e.target.closest("[data-locate]")) return locateFixture(n, e.shiftKey);
  if (e.shiftKey && selection.length) {
    let a = selection.at(-1);
    selection = visible().filter(
      (i) => i >= Math.min(n, a) && i <= Math.max(a, n),
    );
  } else if (e.ctrlKey || e.metaKey)
    selection = selection.includes(n)
      ? selection.filter((i) => i !== n)
      : [...selection, n];
  else selection = [n];
  pickedFixtures();
};
$("sheet").oninput = () => draw(true);
function draw(changed, frameChanged = true) {
  const { show, values, owners, armed, user } = state;
  $("file").textContent = state.name + " ▾";
  $("file").disabled = user !== "operator";
  const obsActive = state.obsDevices.filter(d => d.timeline !== null);
  if ($("outputMenu").matches(":popover-open")) drawOutputChecks();
  const activeOutputs = [
    armed && "Lighting",
    obsActive.length && "OBS ×" + obsActive.length,
    state.playbackActive && "Playback ×" + state.playbackActive,
  ].filter(Boolean);
  $("mode").textContent = state.sandbox ? "Outputs locked"
    : activeOutputs.length ? "Live · " + activeOutputs.join(" + ")
    : state.pendingStops ? "Stopping" : "Outputs off";
  if (state.recovery) $("mode").textContent += " / RECOVERY - AUTOSAVE OFF";
  if (state.pendingStops) $("mode").textContent += " / STOP UNCONFIRMED " + state.pendingStops;
  const endPreview = $("releasePreview");
  const captured = show.timelines.findIndex((t) => t.name === state.preview);
  endPreview.hidden = captured < 0 || lightingState(state.transport[captured], true) !== "Captured";
  endPreview.disabled = user !== "operator";
  if (state.preview)
    endPreview.textContent =
      (endPreview.disabled ? "Captured · " : "Release · ") + state.preview;
  const release = $("releaseLocate");
  release.hidden = !state.locating;
  release.disabled = user !== "operator";
  if (state.locating)
    release.textContent =
      (release.disabled ? "Locating Ch " : "End Locate · Ch ") + state.locating;
  $("mode").className = armed || obsActive.length || state.playbackActive || state.pendingStops ? "live" : "";
  $("manage").disabled = armed || !selection.length || user !== "operator";
  updateSelectionLabels();
  $("last").textContent = user + " / " + state.last;
  if (changed) {
    $("sheets").innerHTML = Object.keys(show.sheets)
      .map((s) => "<option>" + esc(s) + "</option>")
      .join("");
    $("groups").innerHTML = Object.entries(show.patch.groups)
      .map(
        ([n, ids]) =>
          '<button data-group="' +
          n +
          '">G' +
          n +
          " · " +
          esc(groupDisplayName(show, n) || ids.join(", ")) +
          "</button>",
      )
      .join("");
    all("#groups [data-group]").forEach(
      (b) =>
        (b.onclick = () => {
          selection = show.patch.groups[b.dataset.group].slice();
          pickedFixtures();
        }),
    );
  }
  if (view === "Effects") effectEditor.draw(changed);
  else if (view === "Groups") groupEditor.draw(changed);
  else if (view === "Magic") magic.draw();
  else if (view === "Fixtures") {
    drawLabelEditor();
    if (!frameChanged) return;
    const ids = visible();
    $("total").textContent = ids.length + " fixtures";
    $("empty").hidden = !!ids.length;
    const html = ids
      .map((n) => {
        const f = show.patch.fixtures[n],
          p = values[n],
          o = owners[n] || {};
        return (
          '<tr data-id="' +
          n +
          '" class="' +
          (selection.includes(n) ? "on" : "") +
          '"><td>' +
          n +
          "</td><td>" +
          esc(f.label) +
          '</td><td title="' +
          esc(f.profile) +
          '">' +
          esc(f.model || f.profile) +
          "</td><td>" +
          (f.universe ? f.universe + " / " + f.address : "Unpatched") +
          '</td><td style="background:linear-gradient(90deg,#38555b ' +
          p.intensity +
          '%,transparent 0)">' +
          p.intensity.toFixed(1) +
          '%</td><td><div style="background:' +
          color(p) +
          ';height:14px"></div></td><td title="' +
          esc(JSON.stringify(o)) +
          '">' +
          esc(o.intensity || "—") +
          "</td><td>" +
          (state.locateProfiles?.[n]
            ? '<button type="button" data-locate aria-label="Locate channel ' +
              n +
              '" title="' +
              (state.locating === n
                ? "Release to current levels"
                : armed
                  ? "Flash once per second until released"
                  : "Preview repeating flash in sandbox") +
              (state.locateProfiles[n].shutter &&
              state.locateProfiles[n].open == null
                ? " · Shift-click to set shutter"
                : "") +
              '" ' +
              'aria-pressed="' +
              (state.locating === n) +
              '" ' +
              (user !== "operator" ? "disabled" : "") +
              ">" +
              (state.locating === n ? "End Locate" : "Locate") +
              "</button>"
            : "—") +
          "</td></tr>"
        );
      })
      .join("");
    if (changed || html !== draw.rows) {
      $("fixtures").innerHTML = html;
      draw.rows = html;
    }
    if (changed) {
      const p = values[selection[0]] || {};
      $("params").innerHTML = Object.entries(p)
        .map(
          ([k, v]) =>
            "<label>" +
            esc(k) +
            '<input type="number" min="0" max="100" step=".1" data-param="' +
            esc(k) +
            '" value="' +
            v.toFixed(1) +
            '"></label>',
        )
        .join("");
      all("#params [data-param]").forEach(
        (x) =>
          (x.onchange = () =>
            command("Set " + x.dataset.param + " " + x.value)),
      );
    }
  } else if (view === "Cues" && changed) {
    const sheet = val("sheet") || "Main";
    $("active").textContent = state.calls
      .map(([s, n]) => s + " Q" + n)
      .join(" · ");
    $("cues").innerHTML = Object.entries(show.sheets[sheet] || {})
      .map(
        ([n, c]) =>
          '<tr class="' +
          (state.calls.some(([s, i]) => s === sheet && i == n) ? "on" : "") +
          '"><td>' +
          n +
          "</td><td>" +
          esc(c.name) +
          "</td><td>" +
          c.delay +
          "s</td><td>" +
          c.fade +
          "s</td><td>" +
          Object.entries(c.look)
            .map(
              ([id, p]) =>
                '<button title="Edit recorded values in blind mode" data-exclude="' +
                n +
                " " +
                id +
                '">' +
                id +
                " · " +
                p.intensity.toFixed(0) +
                "%</button>",
            )
            .join("") +
          '</td><td><button data-go="' +
          n +
          '">GO</button></td></tr>',
      )
      .join("");
    all("[data-go]").forEach(
      (b) => (b.onclick = () => command("Go " + b.dataset.go)),
    );
    all("[data-exclude]").forEach(
      (b) =>
        (b.onclick = async () => {
          const [number, id] = b.dataset.exclude.split(" ").map(Number);
          const rev = state.rev;
          $("blindTitle").textContent =
            "Blind · " + sheet + " Q" + number + " / Ch " + id;
          $("blindParams").innerHTML = Object.entries(
            show.sheets[sheet][number].look[id],
          )
            .map(
              ([k, v]) =>
                "<label>" +
                esc(k) +
                '<input type="number" name="' +
                esc(k) +
                '" step="any" min="0" max="100" required value="' +
                v +
                '"></label>',
            )
            .join("");
          $("exitBlind").onclick = () => $("blind").close();
          $("exclude").onclick = () => {
            $("blind").close();
            send({ op: "exclude", number, id, rev });
          };
          submit("blindEdit", (data) => {
            $("blind").close();
            send({
              op: "blind",
              number,
              id,
              rev,
              values: Object.fromEntries(
                Object.entries(data).map(([k, v]) => [k, +v]),
              ),
            });
          });
          $("blind").showModal();
        }),
    );
  } else if (view === "Output") {
    $("net").textContent =
      state.protocol +
      " / " +
      (state.destination || "No destination configured") +
      " via " +
      state.interface +
      " · " +
      state.status;
    $("packets").textContent = state.frames + " packets sent";
    $("addressPriority").hidden = state.protocol !== "sACN";
    $("addressPriority").disabled = armed || user !== "operator";
    $("lightingSettings").disabled = armed || user !== "operator";
    if (!frameChanged) return;
    const html = Object.entries(state.dmx)
      .map(
        ([u, slots]) =>
          "<h2>Output universe " +
          u +
          (state.lighting.disabled.includes(+u) ? " / DISABLED" :
            state.protocol === "sACN" ? " / Priority " + (state.lighting.overrides[u] ?? state.priority) : " / Enabled") +
          (state.protocol === "sACN" && state.lighting.pap?.[u] ? " / PAP enabled" : "") +
          (state.targets[u] ? " · " + esc(state.targets[u]) : "") +
          '</h2><div class="universe">' +
          slots
            .map(
              (v, i) =>
                '<div style="background:rgb(' +
                [25 + v * 0.25, 25 + v * 0.38, 26 + v * 0.45] +
                ')"><small>' +
                (i + 1) +
                (state.protocol === "sACN" && state.lighting.pap?.[u] ? " P" + state.lighting.pap[u][i] : "") +
                "</small>" +
                v +
                "</div>",
            )
            .join("") +
          "</div>",
      )
      .join("");
    if (changed || html !== draw.dmx) {
      $("monitor").innerHTML = html;
      draw.dmx = html;
    }
  } else if (view === "Timeline") renderTimeline(changed);
  else if (view === "Status") renderStatus();
  if (changed && ["Playback", "Media"].includes(view)) refreshManagers();
}
function statusTable(headers, rows) {
  const heading = headers.map((h) => "<th>" + esc(h) + "</th>").join("");
  const body = rows
    .map(
      (row) =>
        "<tr>" + row.map((v) => "<td>" + esc(v) + "</td>").join("") + "</tr>",
    )
    .join("");
  return (
    "<table><thead><tr>" +
    heading +
    "</tr></thead><tbody>" +
    body +
    "</tbody></table>"
  );
}
function renderStatus() {
  const { timing, show, values, owners, playing, calls } = state;
  if (!$("engineStats").hidden) {
    $("engineStats").innerHTML = statusTable(
      ["Show Engine", "Current value"],
      [
        ["Show", state.name],
        ["Revision", state.rev],
        ["Fixtures", Object.keys(values).length],
        ["Active timelines", playing.filter(Boolean).length],
        ["Called sheets", calls.length],
        ["Clock", "Internal · 25 ms target"],
        ["Engine cycles", timing.ticks],
        ["Last interval", timing.interval_ms.toFixed(2) + " ms"],
        ["Peak tick lateness", timing.max_lateness_ms.toFixed(2) + " ms"],
        ["Missed 25 ms periods", timing.missed_periods],
        ["Missed before sleep / after work", timing.missed_in_work+" / "+(timing.missed_periods-timing.missed_in_work)],
        ["Peak worker / wake delay", timing.max_work_ms.toFixed(2)+" / "+timing.max_wake_ms.toFixed(2)+" ms"],
        ["Peak frame build / UDP", timing.max_eval_ms.toFixed(2)+" / "+timing.max_send_ms.toFixed(2)+" ms"],
        ["Frame build / UDP ≥25 ms", timing.slow_eval+" / "+timing.slow_send],
        ["Longest interval", timing.longest_ms.toFixed(2) + " ms"],
        ["Intervals ≥ 50 ms", timing.late],
        ["Last edit", state.last || "—"],
      ],
    );
  } else if (!$("lightingStats").hidden) {
    const counts = new Map();
    for (const f of Object.values(show.patch.fixtures))
      if (f.universe) counts.set(f.universe, (counts.get(f.universe) || 0) + 1);
    $("lightingStats").innerHTML =
      statusTable(
        ["Lighting", "Current value"],
        [
          ["Lighting", state.armed ? "Live" : "Sandbox"],
          ...(show.timelines.some(t => t.obs_track) ? state.obsDevices : [])
            .map(d => [d.name, d.timeline === null ? "Off" : d.timeline + " · " + d.status]),
          ["Output status", state.status],
          ["Web listener", state.webBind],
          ["Lighting interface", state.interface],
          ["Lighting subnet", state.subnet || "Unrestricted"],
          ["Protocol", state.protocol],
          ["Destination", state.destination || "None"],
          ["sACN priority", state.protocol === "sACN" ? state.priority : "—"],
          ["UDP packets sent since startup", state.frames],
        ],
      ) +
      statusTable(
        [
          "Logical universe",
          "Mapped output",
          "Destination",
          "Fixtures",
          "Nonzero slots",
        ],
        [...counts]
          .sort(([a], [b]) => a - b)
          .map(([u, count]) => {
            const dest = show.patch.routes[u] ?? u;
            return [
              u,
              dest,
              state.targets[dest] || "—",
              count,
              state.dmx[dest].filter((v) => v > 0).length,
            ];
          }),
      );
  } else {
    const order = show.timelines.map((t, i) => [
      "Timeline " + (i + 1),
      t.name,
      lightingState(state.transport[i], state.preview === t.name),
      t.position.toFixed(3) + " s",
    ]);
    order.push([
      "Manual",
      "Programmer",
      Object.keys(show.manual).length + " channels",
      "—",
    ]);
    for (const [sheet, number] of [...calls].reverse())
      order.push(["Cue sheet", sheet, "Called", "Q" + number]);
    $("stack").innerHTML = statusTable(
      ["Highest first", "Source", "State", "Position"],
      order,
    );
    const id = num("inspectChannel") || selection[0] || Object.keys(values)[0];
    $("inspected").textContent = values[id]
      ? "Ch " + id + " · " + show.patch.fixtures[id].label
      : "No patched channel";
    const imported = show.patch.definitions?.[show.patch.fixtures[id]?.model];
    const params = imported?.definition?.modes.find(m => m.name === imported.mode)?.parameters;
    function rangeName(p,v) {
      const attr = params?.find(a => a.name === p);
      if (!attr) return "";
      const level = Math.round(v*(attr.fine ? 65535 : 255)/100);
      return attr.ranges?.find(r => r.low <= level && level <= r.high)?.name || "";
    }
    $("ownership").innerHTML = statusTable(
      ["Parameter", "Value", "Programmed range", "Owner"],
      Object.entries(values[id] || {}).map(([p, v]) => [
        p,
        v.toFixed(2) + "%",
        rangeName(p,v),
        owners[id]?.[p] ?? "Base look",
      ]),
    );
  }
}
all("[data-panel]").forEach(
  (b) =>
    (b.onclick = () => {
      for (const tab of all("[data-panel]")) {
        tab.setAttribute("aria-pressed", String(tab === b));
        $(tab.dataset.panel).hidden = tab !== b;
      }
      renderStatus();
    }),
);
$("inspectChannel").oninput = renderStatus;
$("follow").onclick = () => {
  $("inspectChannel").value = "";
  renderStatus();
};
$("addressPriority").onclick = () => {
  const settings = structuredClone(state.lighting);
  const raw = prompt("Mapped output universe (1-63999)");
  if (raw === null) return;
  const u = Number(raw);
  if (!Number.isInteger(u) || u < 1 || u > 63999) return tell("Invalid universe");
  const range = prompt("Address or range (1-512), or off to remove all address priorities", "1-512");
  if (range === null) return;
  settings.pap ??= {};
  if (range === "off") delete settings.pap[u];
  else {
    const match = /^([0-9]+)(?:-([0-9]+))?$/.exec(range);
    if (!match) return tell("Enter an address or range");
    const start = Number(match[1]), end = Number(match[2] ?? match[1]);
    if (start < 1 || start > end || end > 512) return tell("Use addresses 1-512");
    const base = settings.overrides[u] ?? state.priority;
    const value = prompt("Priority 0-200. Zero releases the address. New maps initialize other slots to " + base, String(base));
    if (value === null) return;
    if (!/^[0-9]+$/.test(value) || Number(value)>200) return tell("Use priority 0-200");
    settings.pap[u] ??= Array(512).fill(base);
    settings.pap[u].fill(Number(value), start-1, end);
  }
  send({op:"lighting", settings});
};
$("lightingSettings").onclick = () => {
  const settings = structuredClone(state.lighting);
  const id = prompt("Mapped output universe, or blank for show priority", "");
  if (id === null) return;
  const u = Number(id);
  if (id && (!Number.isInteger(u) || u < 1 || u > 63999)) return tell("Invalid universe");
  const value = prompt(id ? "Priority 0-200, blank to inherit, or off" : "Show priority 0-200",
    id ? (settings.disabled.includes(u) ? "off" : settings.overrides[u] ?? "") : state.priority);
  if (value === null) return;
  if (id) {
    settings.disabled = settings.disabled.filter(n => n !== u);
    if (value === "off") settings.disabled.push(u);
    else if (value === "") delete settings.overrides[u];
    else settings.overrides[u] = Number(value);
  } else settings.priority = Number(value);
  if (!(id && ["off", ""].includes(value)) && (!/^\d+$/.test(value) || Number(value)>200))
    return tell("Use priority 0-200");
  send({op:"lighting", settings});
};
let multi = [], copiedSet = null;
let selectedClip = null,
  clipboard = null,
  expanded = new Map();
const index = () => num("timeline"),
  current = () => state.show.timelines[index()];
const editTime = (op, data = {}) => send({ op, index: index(), ...data });

function linkedObs(t) {
  return state.obsDevices.filter(d => d.timeline === t?.name)
    .sort((a,b) => b.duration - a.duration)[0];
}
const catalogDevices = new Map();
function catalogDevice() {
  const name = current()?.name;
  const live = state.obsDevices.findIndex(d => d.timeline === name);
  return live >= 0 ? live : catalogDevices.get(name) ?? 0;
}
async function toggleObs(i = index(), device) {
  if (device === undefined && state.obsDevices.length > 1) {
    outputMenu.showPopover();
    return;
  }
  device ??= 0;
  const link = state.obsDevices[device];
  const rev = state.rev, t = state.show.timelines[i];
  if (!t?.obs_track) return;
  if (link.timeline === t.name)
    return send({ op: "obs", device, index: null, rev });
  if (
    await ask(
      "Enable " + link.name + " for " +
        t.name +
        "? This can switch Program and move visible media immediately, even with lighting disarmed. Restarting the engine disables the link.",
    )
  ) {
    return send({ op: "obs", device, index: i, rev });
  }
}
async function removeObs() {
  const rev = state.rev,
    i = index();
  if (await ask("Remove this OBS track? OBS playback will stay as-is."))
    await send({ op: "obsTrack", index: i, track: null, rev });
}
$("addTime").onclick = async () => {
  const name = await ask("Timeline name", "");
  if (name && (await editTime("timeline", { name }))) {
    $("timeline").value = state.show.timelines.length - 1;
    $("timeline").onchange();
  }
};
$("timeline").onchange = () => {
  expanded.clear();
  resetClip();
  renderTimeline(true);
};
$("raise").onclick = async () => {
  if (await editTime("raise")) {
    $("timeline").value = 0;
    $("timeline").onchange();
  }
};
async function addTrack(target) {
  if (!current() || !target)
    return tell("Select a timeline and target first", true);
  if (await editTime("track", { target })) {
    $("track").value = current().tracks.length - 1;
    resetClip();
    renderTimeline(true);
  }
}
installTrackDialog();
$("selectionTrack").onclick = () => addTrack(selection.join(" + "));
all("[data-mode]").forEach(
  (b) => (b.onclick = () => editTime("transport", { mode: b.dataset.mode })),
);
for (const op of ["undo", "redo"])
  $(op).onclick = async () => {
    const order = () =>
      JSON.stringify(current()?.tracks.map((tr) => tr.target));
    const previous = order();
    if (await send({ op })) {
      if (previous !== order()) expanded.clear();
      resetClip();
      renderTimeline(true);
    }
  };
const timelineCues = installTimelineCues();
function addKey(param = "intensity", time = 0, value = 100, curve = "Linear") {
  const div = document.createElement("div");
  div.className = "key";
  div.innerHTML =
    '<input title="Parameter" required value="' +
    esc(param) +
    '"><input title="Local seconds" type="number" required min="0" step="any" value="' +
    time +
    '"><input title="Percent" type="number" required min="0" max="100" step="any" value="' +
    value +
    '"><select title="Curve"><option>Linear</option><option>Smooth</option><option>Hold</option></select><button type="button" title="Remove key">×</button>';
  div.querySelector("select").value = curve;
  div.lastChild.onclick = () => div.remove();
  $("keys").append(div);
}
$("key").onclick = () => addKey("intensity", num("length") + num("offset"), 0);
let clipExtras = {};
function loadClip(c, i, j) {
  multi = [];
  $("clipNotice").textContent = "Ctrl/Cmd-click clips to select together. Apply changes live.";

  $("onSheet").hidden = true;
  clipExtras = { transition: c.transition, effects: c.effects };
  $("effectInspector").replaceChildren();
  for (const [i, fx] of (c.effects || []).entries()) {
    const row = document.createElement("div");
    row.className = "fxEdit";
    row.innerHTML =
      "<strong>" +
      esc(fx.preset) +
      " · " +
      esc(fx.param) +
      '</strong><button type="button" title="Remove effect">×</button>';
    if (fx.linked) {
      const button = document.createElement("button");
      button.type = "button";
      button.style.gridColumn = "span 4";
      button.textContent = "Edit linked effect";
      button.onclick = () => effectEditor.open(fx.linked);
      row.querySelector("strong").textContent = effectTitle(fx);
      row.append(button);
    } else {
    for (const key of ["frequency", "phase", "low", "high", "spread"]) {
      const label = document.createElement("label");
      label.textContent = key === "frequency" ? "Hz" : key;
      const field = document.createElement("input");
      field.type = "number";
      field.step = "any";
      field.value = fx[key] ?? 0;
      field.required = true;
      field.dataset.setting = key;
      label.append(field);
      row.append(label);
    }
    const order = document.createElement("select");
    order.title = "Fixture order";
    for (const name of effectOrders) order.add(new Option(name, name));
    order.value = fx.order || "Forward";
    row.append(order);
    }
    row.dataset.fx = i;
    row.querySelector("button").onclick = () => row.remove();
    $("effectInspector").append(row);
  }
  selectedClip = j == null ? null : { track: i, remove: j, rev: state.rev };
  $("track").value = i;
  $("start").value = c.start;
  $("length").value = c.length;
  $("offset").value = c.offset;
  $("fromKey").value = c.offset;
  $("toKey").value = c.offset + c.length;
  $("keys").replaceChildren();
  for (const [p, keys] of Object.entries(c.keys))
    for (const k of keys) addKey(p, k.time, k.value, k.curve);
  $("apply").textContent = selectedClip ? "Update clip" : "Create clip";
}
// Keep blind data outside the live inspector, transport and show snapshots.
// A release changes the revision, so recheck the exact source before storage.
let blindDraft;
function endBlindDraft() {
  blindDraft = null;
  $("blindTimeline").close();
  $("blindClip").textContent = "Edit saved clip in blind…";
}
$("blindClip").onclick = () => {
  if (!blindDraft) {
    if (!selectedClip || selectedClip.rev !== state.rev || multi.length)
      return tell("Select one saved lighting clip", true);
    const {track,remove} = selectedClip;
    const tr = current().tracks[track];
    if (tr.target.startsWith("@")) return tell("Open the child timeline to edit keys", true);
    const clip = tr.clips[remove];
    blindDraft = {show:state.name, name:current().name, target:tr.target, track,
      index:index(), clip:remove, original:structuredClone(clip), keys:structuredClone(clip.keys),
      undo:[], redo:[]};
    $("blindClip").textContent = "Resume blind draft…";
    $("blindClipTitle").textContent = "BLIND · " + current().name + " · " + tr.target;
    $("blindParam").replaceChildren(...trackParameters(track).map(p=>new Option(p,p)));
    $("blindAt").min = clip.start;
    $("blindAt").max = clip.start+clip.length;
    $("blindAt").value = Math.max(clip.start,Math.min(clip.start+clip.length,current().position));
    $("blindFeedback").textContent = "Key values before effects and transitions";
  }
  drawBlind();
  $("blindTimeline").showModal();
};
function blindPoint() {
  const {original,keys} = blindDraft;
  const param = val("blindParam"), list = keys[param] || [];
  const local = original.offset + num("blindAt") - original.start;
  const n = list.findIndex(k=>Math.abs(k.time-local)<1e-7);
  return {param,list,local,n};
}
function drawBlind() {
  const d = blindDraft, {param,list,local,n} = blindPoint();
  const value = list.length ? interpolate(list,local) : 0;
  $("blindLevel").value = +value.toFixed(4);
  $("blindCurve").value = list[n]?.curve || "Linear";
  $("blindReadout").textContent = list.length ?
    param + " · " + value.toFixed(2) + "% " + (n<0 ? "interpolated" : "at key") : "Uncontrolled";
  $("blindUndo").disabled = !d.undo.length;
  $("blindRedo").disabled = !d.redo.length;
  $("blindRemove").disabled = n<0;
  $("blindStore").disabled = !d.undo.length;
  $("blindPoints").replaceChildren(...list.flatMap(k=>{
    const at = d.original.start+(k.time-d.original.offset);
    if (at<d.original.start || at>d.original.start+d.original.length) return [];
    const b=document.createElement("button");
    b.type="button";
    b.textContent=at.toFixed(3)+" s · "+k.value+"% · "+k.curve;
    b.onclick=()=>{ $("blindAt").value=at; drawBlind(); };
    return [b];
  }));
}
$("blindParam").onchange=$("blindAt").oninput=drawBlind;
function changeBlind(remove) {
  const d=blindDraft, {param,list,local,n}=blindPoint();
  if (!param || (remove && n<0)) return;
  const next=list.slice();
  if(remove) next.splice(n,1);
  else {
    const k={time:n<0 ? Math.max(0,local) : list[n].time,
      value:num("blindLevel"),curve:val("blindCurve")};
    if(n<0) next.push(k); else next[n]=k;
    next.sort((a,b)=>a.time-b.time);
  }
  d.undo.push(d.keys);
  if(d.undo.length>40) d.undo.shift();
  d.redo=[];
  d.keys={...d.keys,[param]:next};
  if(!next.length) delete d.keys[param];
  drawBlind();
  $("blindFeedback").textContent="Draft updated locally";
}
$("blindTimelineForm").onsubmit=e=>{ e.preventDefault(); changeBlind(false); };
$("blindRemove").onclick=()=>changeBlind(true);
for(const [id,from,to] of [["blindUndo","undo","redo"],["blindRedo","redo","undo"]])
  $(id).onclick=()=>{
    const d=blindDraft;
    if(!d[from].length) return;
    d[to].push(d.keys);
    d.keys=d[from].pop();
    drawBlind();
  };
$("blindKeep").onclick=()=>$("blindTimeline").close();
$("blindDrop").onclick=endBlindDraft;
$("blindStore").onclick=async ()=>{
  const d=blindDraft, t=state.show.timelines[d.index], tr=t?.tracks[d.track];
  if(d.show!==state.name || t?.name!==d.name || tr?.target!==d.target ||
     JSON.stringify(tr.clips[d.clip])!==JSON.stringify(d.original)) {
    $("blindFeedback").textContent="Original changed. Draft retained. Review before discarding.";
    return;
  }
  const {index,track,clip,keys}=d;
  if(await send({op:"blindKeys",index,track,clip,keys,rev:state.rev})) {
    endBlindDraft();
    resetClip();
    renderTimeline(true);
  } else $("blindFeedback").textContent=$("feedback").textContent;
};
function resetClip() {
  loadClip(
    {
      start: 0,
      length: 5,
      offset: 0,
      keys: { intensity: [{ time: 0, value: 100, curve: "Linear" }] },
    },
    num("track"),
    null,
  );
}
$("fresh").onclick = () => {
  resetClip();
  renderTimeline(true);
};
function draft() {
  const keys = Object.create(null);
  for (const row of all(".key")) {
    const [p, t, v, c] = row.children;
    (keys[p.value.trim()] ??= []).push({
      time: +t.value,
      value: +v.value,
      curve: c.value,
    });
  }
  for (const a of Object.values(keys)) a.sort((a, b) => a.time - b.time);
  return {
    transition: clipExtras.transition,
    effects: all(".fxEdit").map((row) => ({
      ...clipExtras.effects[+row.dataset.fx],
      order: row.querySelector("select")?.value,
      ...Object.fromEntries(
        [...row.querySelectorAll("input")].map((f) => [
          f.dataset.setting,
          +f.value,
        ]),
      ),
    })),
    start: num("start"),
    length: num("length"),
    offset: num("offset"),
    keys,
  };
}
async function put(clip, replace) {
  if (!current()?.tracks.length) return tell("Create a track first", true);
  if (replace && selectedClip?.rev !== state.rev)
    return tell("Show changed. Reselect clip.", true);
  if (
    replace &&
    clip &&
    current().tracks[selectedClip.track].target.startsWith("@") !==
      current().tracks[num("track")].target.startsWith("@")
  )
    return tell("Incompatible track", true);
  const nested = current().tracks[num("track")]?.target.startsWith("@");
  if (clip && nested) clip.keys = {};
  if (
    clip &&
    !nested &&
    !Object.keys(clip.keys).length &&
    !clip.effects?.length
  )
    return tell("Add a keyframe", true);
  if (
    await editTime("clip", {
      track: num("track"),
      remove: replace ? selectedClip.remove : null,
      source: replace ? selectedClip.track : null,
      clip,
    })
  ) {
    resetClip();
    renderTimeline(true);
  }
}
submit("clip", () => put(draft(), !!selectedClip));
$("copy").onclick = () => {
  graphKeys.forget();
  if (multi.length) {
    if (selectedClip?.rev !== state.rev) return tell("Reselect after changes", true);
    copiedSet = snapshotSet();
    clipboard = null;
    return tell(copiedSet.length + " clips copied. Paste at playhead");
  }
  copiedSet = null;
  clipboard = draft();
  tell("Clip copied");
};
function snapshotSet() {
  return multi.map(([i,j]) => {
    const tr = current().tracks[i];
    return [i, tr.clips[j], tr.target];
  });
}
async function batch(mode) {
  if (!current() || (mode !== "paste" && selectedClip?.rev !== state.rev))
    return tell("Reselect after changes", true);
  const remove = mode === "paste" ? [] : multi;
  try {
    const insert = mode === "delete" ? [] :
      placeSet(mode === "paste" ? copiedSet : snapshotSet(), current().position, current().tracks);
    if (await editTime("clipBatch", { remove, insert })) {
      resetClip();
      renderTimeline(true);
      tell("Clips updated together · Undo available");
    }
  } catch (e) { tell(e.message, true); }
}
$("paste").onclick = () => copiedSet ? batch("paste") :
  clipboard && put({ ...clipboard, start: num("start") }, false);
$("delete").onclick = () => multi.length ? batch("delete") : selectedClip && put(null, true);
$("moveSet").onclick = () => {
  if (!selectedClip) return tell("Select clips first", true);
  if (!multi.length) multi = [[selectedClip.track, selectedClip.remove]];
  return batch("move");
};
$("findTrack").oninput = () => renderTimeline(true);
function reviseKeys(delta) {
  if (selectedClip && selectedClip.rev !== state.rev) return tell("Reselect after changes", true);
  if (!$("clip").reportValidity()) return;
  try {
    const c = draft();
    c.keys = changeRange(c.keys, $("fromKey").valueAsNumber, $("toKey").valueAsNumber, delta);
    loadClip(c, selectedClip?.track ?? num("track"), selectedClip?.remove);
    tell("Draft only · Apply to commit or reselect to discard");
  } catch (e) { tell(e.message, true); }
}
$("shiftKeys").onclick = () => reviseKeys($("shiftBy").valueAsNumber);
$("deleteKeys").onclick = () => reviseKeys(null);
$("zoom").oninput = $("labels").oninput = () => renderTimeline(true);
function paint(c, z) {
  if (c.effects?.length) return "linear-gradient(115deg,#125466,#253b5e)";
  if (!Object.keys(c.keys).length) return "#526178";
  const keys = {};
  for (const k of ["intensity", "red", "green", "blue"])
    if (c.keys[k]?.length) keys[k] = c.keys[k];
  const stops = previewPoints(keys, c.offset, c.length, z)
    .map(({ x, values }) => color(values) + " " + x + "px")
    .join(",");
  return "linear-gradient(90deg," + stops + ") border-box";
}
const drawWaveforms = waveformView($("roll"), () => token);
function renderTimeline(changed) {
  if (changed) closeTimelineMenu();
  const box = $("roll"),
    z = num("zoom"),
    l = num("labels");
  if (changed) {
    const old = index();
    $("timeline").innerHTML = state.show.timelines
      .map((t, i) => '<option value="' + i + '">' + esc(t.name) + "</option>")
      .join("");
    $("timeline").value = Math.min(
      old,
      Math.max(0, state.show.timelines.length - 1),
    );
  }
  const t = current(),
    p = t?.position || 0;
  const obs = linkedObs(t) ?? state.obsDevices[0],
    linked = !!t && obs.timeline === t.name;
  timelineCues.draw(t, changed);
  for (const op of ["undo","redo"]) {
    const n = state[op+"Count"] || 0;
    $(op).disabled = !n || state.user !== "operator" || state.playing.some(Boolean);
    $(op).title = state.playing.some(Boolean) ? "Stop timelines first" : n + " edits available";
  }
  $("addTrack").disabled = !t || state.user !== "operator";
  const main = state.mainIndex === index();
  $("clock").disabled = !main || state.user !== "operator";
  if (changed) $("clockRate").value = state.show.frame_rate || "30";
  $("clockRate").disabled = !main || state.playing.some(Boolean) || state.user !== "operator";
  $("prevFrame").disabled = $("nextFrame").disabled = $("clock").disabled || state.playing[index()];
  $("clock").title = main
    ? "Go to timecode · Main clock continues past the last clip"
    : "Private clock · Embedded copies follow their parent";
  $("master").disabled = main || !t || state.user !== "operator";
  $("master").textContent = main ? "Main" : "Set main";
  $("embed").disabled = !t || state.user !== "operator";
  $("clock").textContent = main
    ? formatTimecode(p)
    : "Private · " +
      String(Math.floor(p / 60)).padStart(2, "0") +
      ":" +
      (p % 60).toFixed(3).padStart(6, "0");
  $("clock").style.color = state.playing[index()] ? "#a6ecc7" : "";
  if (!t) {
    drawWaveforms(null);
    box.innerHTML = '<div class="empty">Add a timeline to begin</div>';
    $("track").replaceChildren();
    return;
  }
  // Keep the main ruler usable past the last programmed event. Grow in
  // chunks between gestures so playback doesn't rebuild tracks every tick.
  if (
    main &&
    !changed &&
    p + 10 >= Number(box.dataset.horizon) &&
    !box.querySelector(":active")
  )
    changed = true;
  if (changed) {
    const old = num("track");
    $("track").innerHTML = t.tracks
      .map(
        (tr, i) =>
          '<option value="' +
          i +
          '">' +
          esc(groupTrackLabel(tr.target)) +
          "</option>",
      )
      .join("");
    $("track").value = Math.min(old, t.tracks.length - 1);
    box.style.setProperty("--unit", z + "px");
    box.style.setProperty("--labels", l + "px");
    let duration = Math.max(
      60,
      p + (main ? 60 : 10),
      (t.markers.at(-1)?.time ?? 0) + 10,
      t.obs_track
        ? (t.obs_track.clips?.at(-1)?.start ?? t.obs_track.start) +
            (linked ? obs.duration : 0) +
            10
        : 0,
    );
    for (const tr of [...t.tracks, ...(t.playback || [])])
      for (const c of tr.clips)
        duration = Math.max(duration, c.start + c.length + 10);
    for (const c of t.media || [])
      duration = Math.max(duration, c.start + c.length + 10);
    box.dataset.horizon = String(duration);
    const width = Math.min(16000000, l + duration * z);
    const lane = (label, cls = "", attr = "") =>
      '<div class="lane ' +
      cls +
      '" style="width:' +
      width +
      'px" ' +
      attr +
      "><b>" +
      label +
      "</b>";
    let html = lane(
      '<button class="laneAdd" title="Add tracks">' +
        icon("plus") +
        "Tracks…</button>",
      "ruler",
    );
    for (
      let i = 0;
      i < duration;
      i += Math.max(Math.ceil(52 / z), Math.ceil(duration / 2000))
    )
      html += '<span style="left:' + (l + i * z + 4) + 'px">' + i + "s</span>";
    html += timelineCues.flags(t, l, z);
    html += "</div>";
    $("mediaOpen").disabled = state.user !== "operator";
    for (const [i, tr] of (t.playback || []).entries()) {
      html += lane(
        `<strong title="Playback Engine · ${esc(tr.name)}">${esc(tr.name)}</strong><button type="button" data-add-media title="Add clip at playhead" ${state.user === "operator" ? "" : "disabled"}>+ Clip</button>`,
        "mediaLane playerLane",
        `data-engine="${i}"`,
      );
      if (!tr.clips.length)
        html += `<small style="left:${l + 16}px">Click to add a clip</small>`;
      for (const [j, c] of tr.clips.entries())
        html += `<button data-media="${j}" draggable="${state.user === "operator"}" style="left:${l + c.start * z}px;width:${Math.max(3, c.length * z - 1)}px" title="${esc(c.name)} · ${c.start.toFixed(3)} s · ${c.length.toFixed(3)} s">${esc(c.name)}</button>`;
      html += "</div>";
    }
    for (const [i, c] of (t.media || []).entries()) {
      html +=
        lane(
          esc(c.output) +
            " · " +
            (c.audio_only ? "Audio" : "Video") +
            " " +
            (i + 1),
          "mediaLane",
        ) +
        `<button data-media="${i}" style="left:${l + c.start * z}px;width:${Math.max(6, c.length * z)}px" title="Edit playback clip">${esc(c.name)}</button></div>`;
    }
    if (t.obs_track) {
      const disabled = state.user !== "operator" ? "disabled" : "";
      const empty =
        !t.obs_track.clips?.length &&
        !t.tracks.some((tr) => tr.target.startsWith("@") && tr.clips.length);
      html += lane(
        `<button class="caret" id="obsCaret" aria-label="OBS source automation" aria-expanded="${obsEditor.open()}" ${disabled}>${obsEditor.open() ? "▾" : "▸"}</button>` +
          '<label><input type="checkbox" aria-label="Enable live OBS control" id="obsEnabled" ' +
          (linked
            ? "checked "
            : empty
              ? 'disabled title="Add a scene first" '
              : "") +
          disabled +
          '>OBS</label><button id="addScene" title="Add scene at playhead" ' +
          disabled +
          ">" +
          icon("plus") +
          'Scene</button><button id="removeObs" title="Remove OBS track" ' +
          disabled +
          ">" +
          icon("close") +
          "</button>",
        "obsLane" + (linked ? " live" : ""),
      );
      const scenes = t.obs_track.clips || [];
      html += '<div class="obsRail" style="left:' + l + 'px">';
      scenes.forEach((clip, j) => {
        const start = clip.start * z;
        const end = scenes[j + 1]?.start * z;
        const span = Number.isFinite(end) ? end - start : width - l - start;
        html +=
          '<button class="sceneClip" data-scene="' +
          j +
          '" draggable="' +
          (state.user === "operator") +
          '" style="left:' +
          start +
          "px;width:" +
          Math.max(2, span - 2) +
          'px" title="' +
          esc(
            clip.scene +
              " · " +
              clip.start +
              " s · Click to edit or drag to move",
          ) +
          '" ' +
          disabled +
          ">" +
          esc(clip.scene) +
          " · " +
          clip.start +
          " s</button>";
      });
      html +=
        "</div><output>" + '<small id="obsStatus"></small></output></div>';
    }
    if (t.obs_track && obsEditor.open())
      html += obsEditor.rows(lane, width, l, z);
    t.tracks.forEach((tr, i) => {
      const fixture = state.show.patch.fixtures[tr.target];
      const label = fixture
        ? "Ch " + tr.target + (fixture.label ? " · " + fixture.label : "")
        : groupTrackLabel(tr.target);
      if (!("#" + (i+1) + " " + label + " " + tr.target).toLowerCase()
          .includes(val("findTrack").trim().toLowerCase())) return;
      html += lane(
        `<button class="grip" draggable="true" title="Drag to change priority" aria-label="Move track ${i + 1}">⠿</button>
        ${tr.target.startsWith("@") ? "" : `<button class="caret" aria-expanded="${expanded.has(i)}" aria-label="Parameters for ${esc(tr.target)}">${expanded.has(i) ? "▾" : "▸"}</button>`}
        <button class="trackMenuButton" draggable="true" aria-haspopup="menu" title="Track ${i + 1} · ${esc(label)} · Click for actions or drag to change priority"><small>#${i + 1}</small> ${esc(label)}</button>`,
        "trackLane" + (num("track") === i ? " chosen" : ""),
        'data-tr="' + i + '"',
      );
      tr.clips.forEach((c, j) => {
        const picked = selectedClip?.rev === state.rev && (multi.length
          ? multi.some(([a,b]) => a === i && b === j)
          : selectedClip.track === i && selectedClip.remove === j);
        html +=
          '<button class="' +
          (picked ? "picked" : "") +
          '" data-clip="' +
          j +
          '" title="' +
          c.start +
          "s · " +
          c.length +
          's" style="left:' +
          (l + c.start * z) +
          "px;width:" +
          Math.max(2, c.length * z) +
          "px;background:" +
          paint(c, z) +
          '">' +
          clipDecorations(c, tr, z) +
          '<i data-edge="left" title="Drag start"></i><i data-edge="right" title="Drag end"></i></button>';
      });
      html += "</div>";
      if (expanded.has(i)) html += parameterLanes(i, tr, lane, l, z);
    });
    box.innerHTML = html + '<div id="head"></div>';
    $("head").style.height = box.scrollHeight + "px";
    drawWaveforms(t, z, l, state.user === "operator");
    if (t.obs_track) {
      obsEditor.bind();
      $("obsEnabled").onclick = (e) => {
        e.preventDefault();
        toggleObs();
      };

      $("addScene").onclick = () => openScene(current().position);
      all("[data-scene]").forEach(
        (b) =>
          (b.onclick = () => {
            const j = +b.dataset.scene;
            openScene(current().obs_track.clips[j].start, j);
          }),
      );
      $("removeObs").onclick = removeObs;
    }
  }
  if (t.obs_track) {
    const active = (t.obs_track.clips || []).findLastIndex((c) => c.start <= p);
    all("[data-scene]").forEach((b) =>
      b.classList.toggle("active", +b.dataset.scene === active),
    );
  }
  if (t.obs_track)
    $("obsStatus").textContent = linked
      ? obs.status +
        (obs.duration ? " · " + obs.duration.toFixed(2) + " s" : "")
      : obs.timeline
        ? "OBS follows " + obs.timeline
        : t.obs_track.clips?.length
          ? "Control off · Enable OBS to follow playback"
          : "Empty · Add a scene at the playhead or right-click a time";
  if ($("head")) $("head").style.left = l + p * z + "px";
}
let drag = null;
$("roll").ondragstart = (e) => {
  const media = e.target.closest("[data-engine] [data-media]");
  if (media) {
    drag = {
      engine: +media.closest("[data-engine]").dataset.engine,
      slot: +media.dataset.media,
      index: index(),
      rev: state.rev,
      dx: e.clientX - media.getBoundingClientRect().left,
    };
    e.dataTransfer.setData("text/plain", "PilotAV media clip");
    return;
  }
  if (e.target.closest(".trackLane > b")) {
    if (state.user !== "operator") return e.preventDefault();
    drag = {
      row: +e.target.closest(".lane").dataset.tr,
      index: index(),
      rev: state.rev,
    };
    e.dataTransfer.setData("text/plain", "PilotAV track");
    return;
  }
  const scene = e.target.closest("[data-scene]");
  if (scene) {
    drag = {
      scene: +scene.dataset.scene,
      track: current().obs_track,
      index: index(),
      rev: state.rev,
      dx: e.clientX - scene.getBoundingClientRect().left,
    };
    e.dataTransfer.setData("text/plain", "PilotAV scene clip");
    return;
  }
};
function clearDrop() {
  for (const el of all(".dropAbove,.dropBelow"))
    el.classList.remove("dropAbove", "dropBelow");
}
$("roll").ondragend = () => {
  drag = null;
  clearDrop();
  showSnapLine(null);
  $("snapGuide")?.remove();
};
function showSnapLine(edge) {
  let guide = $("edgeGuide");
  if (edge == null) {
    guide?.remove();
    return;
  }
  if (!guide) {
    guide = document.createElement("div");
    guide.id = "edgeGuide";
    guide.style.height = $("head").style.height;
    $("roll").append(guide);
  }
  guide.style.left = num("labels") + edge * num("zoom") + "px";
}
function dropStart(e, lane, d) {
  const c = current().tracks[d.track].clips[d.remove],
    z = num("zoom");
  const raw = Math.max(
    0,
    Math.round(
      ((e.clientX - lane.getBoundingClientRect().left - num("labels") - d.dx) /
        z) *
        1000,
    ) / 1000,
  );
  return snapTimeline(current(), raw, z, {
    length: c.length,
    destination: +lane.dataset.tr,
    exclude: e.altKey ? null : c,
    bypass: e.ctrlKey,
  });
}
function sceneDrop(e, lane, d) {
  const zoom = num("zoom");
  const raw = Math.max(
    0,
    Math.round(
      ((e.clientX - d.dx - lane.getBoundingClientRect().left - num("labels")) *
        1000) /
        zoom,
    ) / 1000,
  );
  return snapTimeline(current(), raw, zoom, { scene: true, bypass: e.ctrlKey });
}
function playerDrop(e, d) {
  const lane = e.target.closest("[data-engine]");
  if (
    !lane ||
    +lane.dataset.engine !== d.engine ||
    d.index !== index() ||
    d.rev !== state.rev
  )
    return;
  const c = current().playback[d.engine].clips[d.slot],
    zoom = num("zoom");
  const raw = Math.max(
    0,
    Math.round(
      ((e.clientX - lane.getBoundingClientRect().left - num("labels") - d.dx) *
        1000) /
        zoom,
    ) / 1000,
  );
  const { start, edge } = snapTimeline(current(), raw, zoom, {
    length: c.length,
    exclude: c,
    bypass: e.ctrlKey,
    player: d.engine,
  });
  return { clip: { ...c, start }, edge };
}
$("roll").ondragover = (e) => {
  if (drag?.engine != null) {
    e.preventDefault();
    showSnapLine(playerDrop(e, drag)?.edge);
    return;
  }
  if (drag) e.preventDefault();
  if (drag?.scene != null) {
    const lane = e.target.closest(".obsLane");
    showSnapLine(
      lane && drag.rev === state.rev && drag.index === index()
        ? sceneDrop(e, lane, drag).edge
        : null,
    );
  }
  if (drag?.row != null) {
    clearDrop();
    const lane = e.target.closest("[data-tr]");
    if (lane && +lane.dataset.tr !== drag.row)
      lane.classList.add(
        +lane.dataset.tr > drag.row ? "dropBelow" : "dropAbove",
      );
  }
};
$("roll").ondrop = (e) => {
  showSnapLine(null);
  $("snapGuide")?.remove();
  e.preventDefault();
  if (drag?.engine != null) {
    const d = drag,
      result = playerDrop(e, d);
    drag = null;
    if (result)
      send({
        op: "media",
        index: d.index,
        rev: d.rev,
        engine: d.engine,
        slot: d.slot,
        clip: result.clip,
      });
    return;
  }
  if (drag?.row != null) {
    const d = drag,
      lane = e.target.closest("[data-tr]");
    drag = null;
    clearDrop();
    if (lane && d.index === index() && d.rev === state.rev)
      moveTrack(d, +lane.dataset.tr);
    return;
  }
  if (drag?.scene != null) {
    const d = drag;
    drag = null;
    const lane = e.target.closest(".obsLane");
    if (!lane || d.rev !== state.rev || d.index !== index()) return;
    const { start } = sceneDrop(e, lane, d);
    saveSceneChange(d, { ...d.track.clips[d.scene], start });
    return;
  }
};
$("split").onclick = () => {
  if (!selectedClip || selectedClip.rev !== state.rev)
    return tell("Select a clip to split", true);
  const c = current().tracks[selectedClip.track].clips[selectedClip.remove],
    start = current().position;
  if (start <= c.start || start >= c.start + c.length)
    return tell("Seek inside the clip first", true);
  $("track").value = selectedClip.track;
  put(
    {
      ...c,
      start,
      offset: c.offset + (start - c.start),
      length: c.start + c.length - start,
    },
    false,
  );
};
let rangeBuffer;
const graphKeys = installGraphSelection();
$("compactTracks").onclick = () => {
  const on = $("roll").classList.toggle("dense");
  $("compactTracks").setAttribute("aria-pressed", String(on));
};
function installGraphSelection() {
  const roll = $("roll");
  let picked, dragging, buffer, hover;
  const ghost = document.createElementNS("http://www.w3.org/2000/svg","g");
  ghost.setAttribute("class","keyGhost");
  function clear() {
    picked = dragging = hover = null;
    ghost.remove();
    for (const el of all("#roll circle.keySelected")) el.classList.remove("keySelected");
  }
  function hit(e) {
    const svg = e.target.closest(".sub[data-param] svg[data-clip]");
    if (!svg || val("brushTool") !== "select" || busy || !current()) return;
    const {tr,param} = svg.closest(".sub").dataset;
    const track = +tr, j = +svg.dataset.clip, c = current().tracks[track].clips[j];
    return {svg,param,track,j,c,rev:state.rev,index:index(),
      local:c.offset + Math.max(0,Math.min(c.length,(e.clientX-svg.getBoundingClientRect().left)/num("zoom")))};
  }
  function valid(x) {
    return x?.svg.isConnected && x.index === index() && state.rev === x.rev;
  }
  function paint() {
    for (const point of picked.svg.querySelectorAll("circle[data-key]"))
      point.classList.toggle("keySelected",picked.ids.has(+point.dataset.key));
    tell(picked.ids.size + " keys · " + picked.param + " · ← → one frame · ↑ ↓ 1% · Shift ×10");
  }
  function range(a,b) {
    const {c,param} = picked;
    picked.ids = new Set();
    (c.keys[param] || []).forEach((k,i)=>{
      if (k.time >= Math.min(a,b)-1e-7 && k.time <= Math.max(a,b)+1e-7)
        picked.ids.add(i);
    });
    paint();
  }
  function shade(x,at,length,points=[]) {
    const z=num("zoom"), left=(at-x.c.offset)*z;
    ghost.innerHTML = '<rect y="0" height="53" x="'+left+'" width="'+Math.max(2,length*z)+'"/>'+
      points.map(k=>'<circle r="4" cx="'+(left+k.time*z)+'" cy="'+(48-.44*k.value)+'"/>').join("");
    x.svg.append(ghost);
  }
  roll.addEventListener("pointerdown",e=>{
    if (e.button!==0 || e.defaultPrevented) return;
    const x=hit(e);
    if (!x || !(e.shiftKey || e.ctrlKey || e.metaKey)) return clear();
    e.preventDefault();
    e.stopImmediatePropagation();
    ghost.remove();
    hover=null;
    if (!valid(picked) || picked.svg!==x.svg) {
      clear();
      picked={...x,ids:new Set()};
    }
    const n=e.target.dataset.key;
    if(n!=null) {
      const at=x.c.keys[x.param][+n].time;
      if(e.shiftKey && picked.anchor!=null) range(picked.anchor,at);
      else {
        if(!picked.ids.delete(+n)) picked.ids.add(+n);
        picked.anchor=at;
        paint();
      }
    } else {
      dragging={id:e.pointerId,from:x.local};
      picked.anchor=x.local;
      roll.setPointerCapture(e.pointerId);
    }
  },true);
  roll.addEventListener("pointermove",e=>{
    if (dragging && e.pointerId===dragging.id && valid(picked)) {
      const at=picked.c.offset+Math.min(picked.c.length,Math.max(0,
        (e.clientX-picked.svg.getBoundingClientRect().left)/num("zoom")));
      range(dragging.from,at);
      shade(picked,Math.min(at,dragging.from),Math.abs(at-dragging.from));
      return;
    }
    ghost.remove();
    hover=null;
    if (!buffer || !(e.ctrlKey || e.metaKey)) return;
    const x=hit(e);
    if(!x || x.param!==buffer.param || x.local+buffer.length>x.c.offset+x.c.length) return;
    hover=x;
    shade(x,x.local,buffer.length,buffer.keys[x.param]);
  });
  roll.addEventListener("lostpointercapture",()=>{
    if(dragging) { dragging=null; ghost.remove(); }
  });
  roll.addEventListener("pointerleave",()=>{hover=null;ghost.remove();});
  roll.addEventListener("click",e=>{
    if(hit(e) && (e.ctrlKey || e.metaKey || e.shiftKey)) e.stopImmediatePropagation();
  },true);
  document.addEventListener("keyup",e=>{
    if(e.key==="Control" || e.key==="Meta") { hover=null;ghost.remove(); }
  });
  async function commit(x,keys,keep) {
    if (state.user!=="operator") return;
    if (!Object.keys(keys).length && !x.c.effects?.length)
      return tell("Delete the clip to remove its last control",true);
    clear();
    if(await send({op:"clip",index:x.index,rev:x.rev,source:x.track,track:x.track,
                   remove:x.j,clip:{...x.c,keys}})) {
      if(index()!==x.index || state.rev!==x.rev+1) return;
      const clip=current().tracks[x.track].clips[x.j];
      loadClip(clip,x.track,x.j);
      renderTimeline(true);
      if(keep) {
        const lane=all("#roll .sub[data-param]").find(el=>+el.dataset.tr===x.track && el.dataset.param===x.param);
        const svg=lane?.querySelector('svg[data-clip="'+x.j+'"]');
        if(svg) {
          picked={...x,svg,rev:state.rev,c:clip,ids:keep,anchor:null};
          paint();
        }
      }
    }
  }
  function keyboard(e) {
    if(e.key==="Escape") { clear();buffer=null;return false; }
    const ctrl=e.ctrlKey||e.metaKey, key=e.key.toLowerCase();
    if(ctrl && key==="v" && buffer) {
      if(valid(hover)) commit(hover,pasteRange(hover.c.keys,buffer,hover.local));
      else tell("Hold Ctrl/Cmd over a matching expanded parameter with room for the range",true);
      return true;
    }
    if(!valid(picked) || !picked.ids.size) {
      if(ctrl && key==="c") buffer=null;
      return false;
    }
    const {ids,c,param}=picked, list=c.keys[param];
    const points=list.filter((_,i)=>ids.has(i));
    if(ctrl && key==="c") {
      buffer={param,...copyRange({[param]:points},points[0].time,points.at(-1).time)};
      tell(points.length+" keys copied · Ctrl/Cmd-hover over "+param+" to preview");
      return true;
    }
    if(ctrl || (key!=="delete" && !key.startsWith("arrow"))) return false;
    if(busy || e.repeat) return true;
    try {
      const step=e.shiftKey?10:1;
      const dt=step*((key==="arrowright")-(key==="arrowleft"))/timebase(state.show.frame_rate).fps;
      const dv=step*((key==="arrowup")-(key==="arrowdown"));
      const moved=new Set();
      const result=editPoints(list,ids,key==="delete"?null:k=>{
        let time=k.time+dt;
        if(time<c.offset-1e-7 || time>c.offset+c.length+1e-7) throw Error("Move stays inside the clip");
        time=Math.max(c.offset,Math.min(time,c.offset+c.length));
        moved.add(time);
        return {...k,time,value:k.value+dv};
      });
      const keys={...c.keys,[param]:result};
      if(!result.length) delete keys[param];
      const keep=new Set();
      result.forEach((k,i)=>{if(moved.has(k.time))keep.add(i);});
      commit(picked,keys,keep.size?keep:null);
    } catch(error) { tell(error.message,true); }
    return true;
  }
  return {keyboard,clear,forget:()=>{clear();buffer=null;}};
}
$("copyKeys").onclick = () => {
  rangeBuffer = copyRange(draft().keys, num("fromKey"), num("toKey"));
  tell(rangeBuffer ? "Keyframes copied" : "No keys in range", !rangeBuffer);
};
function pasteKeys(data) {
  if (selectedClip && selectedClip.rev !== state.rev)
    return tell("Reselect the clip after changes", true);
  if (!data) return tell("Choose a valid range first", true);
  const c = draft();
  c.keys = pasteRange(c.keys, data, num("fromKey"));
  loadClip(c, selectedClip?.track ?? num("track"), selectedClip?.remove);
  tell("Review keys, then apply clip");
}
$("pasteKeys").onclick = () => pasteKeys(rangeBuffer);
$("generate").onclick = () => {
  const c = draft(),
    length = num("toKey") - num("fromKey");
  if (!(length > 0 && num("hz") >= 0.01 && num("hz") <= 10))
    return tell("Check the effect range and frequency (0.01–10 Hz)", true);
  c.effects.push({
    preset: val("effect"),
    param: "intensity",
    frequency: num("hz"),
    phase: 0,
    low: 0,
    high: 100,
    start: num("fromKey"),
    length,
  });
  loadClip(c, selectedClip?.track ?? num("track"), selectedClip?.remove);
  tell("Review the effect, then apply the clip");
};
// Keep the final pointer position while a previous seek is in flight.
let scrub = null,
  pendingSeek = null,
  seeking = false;
async function scrubTo(e) {
  const { left, zoom, i, name } = scrub;
  const position = Math.max(
    0,
    Math.round(((e.clientX - left + $("roll").scrollLeft) * 1000) / zoom) /
      1000,
  );
  pendingSeek = { position, i, name };
  if (seeking) return;
  seeking = true;
  try {
    while (pendingSeek) {
      const next = pendingSeek,
        selected = selectedClip,
        rev = state.rev;
      pendingSeek = null;
      if (
        index() !== next.i ||
        current()?.name !== next.name ||
        !(await editTime("transport", {
          mode: "seek",
          position: next.position,
        })) ||
        state.rev !== rev + 1
      ) {
        pendingSeek = null;
        break;
      }
      if (selected?.rev === rev) selected.rev = state.rev;
    }
  } finally {
    seeking = false;
  }
}
$("roll").onpointerdown = (e) => {
  const lane = e.target.closest(".ruler");
  if (
    e.target.closest("b,[data-cue-index]") ||
    !lane ||
    e.button !== 0 ||
    scrub ||
    busy ||
    state.user !== "operator"
  )
    return;
  e.preventDefault();
  $("roll").setPointerCapture(e.pointerId);
  scrub = {
    id: e.pointerId,
    left:
      lane.getBoundingClientRect().left + num("labels") + $("roll").scrollLeft,
    zoom: num("zoom"),
    i: index(),
    name: current().name,
    x: e.clientX,
  };
  scrubTo(e);
};
$("roll").onpointermove = (e) => {
  if (scrub?.id === e.pointerId && e.clientX !== scrub.x) {
    scrub.x = e.clientX;
    scrubTo(e);
  }
};
$("roll").onpointerup = (e) => {
  if (scrub?.id === e.pointerId && e.clientX !== scrub.x) scrubTo(e);
  scrub = null;
};
$("roll").onlostpointercapture = () => {
  scrub = null;
};
$("roll").onclick = (e) => {
  const media = e.target.closest("[data-media]");
  const player = e.target.closest("[data-engine]");
  if (player) {
    const engine = +player.dataset.engine;
    if (media) return openMedia(+media.dataset.media, engine);
    if (e.target.closest("[data-add-media]"))
      return openMedia(undefined, engine);
    if (e.target.closest("b"))
      return openTimelineMenu(e.target, e.clientX, e.clientY);
    const start = Math.max(
      0,
      Math.round(
        ((e.clientX - player.getBoundingClientRect().left - num("labels")) *
          1000) /
          num("zoom"),
      ) / 1000,
    );
    return openMedia(undefined, engine, start);
  }
  if (media) return openMedia(+media.dataset.media);
  const lane = e.target.closest(".lane");
  if (
    !lane ||
    lane.classList.contains("obsLane") ||
    lane.classList.contains("obsSource")
  )
    return;
  const flag = e.target.closest("[data-cue-index]");
  if (flag) return timelineCues.edit(+flag.dataset.cueIndex);
  if (e.target.closest(".laneAdd")) return $("addTrack").click();
  if (e.target.closest(".trackLane > b") && !e.target.closest(".caret")) {
    $("track").value = lane.dataset.tr;
    resetClip();
    for (const row of all(".trackLane"))
      row.classList.toggle("chosen", row === lane);
  }
  const menuButton =
    e.target.closest(".trackLane > b") && !e.target.closest(".caret")
      ? lane.querySelector(".trackMenuButton")
      : null;
  if (menuButton) {
    const rect = menuButton.getBoundingClientRect();
    openTimelineMenu(menuButton, rect.left, rect.bottom);
    return;
  }
  const i = +lane.dataset.tr,
    clip = e.target.closest("[data-clip]");
  const time = Math.max(
    0,
    Math.round(
      ((e.clientX - lane.getBoundingClientRect().left - num("labels")) /
        num("zoom")) *
        10,
    ) / 10,
  );
  if (lane.classList.contains("ruler")) return;
  if (lane.dataset.row && (e.target.closest("b") || !lane.dataset.param)) {
    const rows = expanded.get(i);
    const { row, mode } = lane.dataset;
    const split = e.target.closest(".splitParams");
    const next = split
      ? mode === "split" ? "open" : "split"
      : mode === "closed" ? "open" : "closed";
    rows.set(row, next);
    if (!lane.hasAttribute("data-group") && next === "open") {
      $("brushParam").value = row;
      $("track").value = i;
      resetClip();
      $("keys").replaceChildren();
      addKey(row);
    }
    renderTimeline(true);
    return;
  }
  if (e.target.closest(".caret")) {
    $("track").value = i;
    resetClip();
    if (!expanded.delete(i)) expanded.set(i, new Map());
  } else if (clip) {
    const j = +clip.dataset.clip;
    const next = (e.ctrlKey || e.metaKey) && selectedClip?.rev === state.rev
      ? (multi.length ? [...multi] : [[selectedClip.track, selectedClip.remove]]) : [];
    const found = next.findIndex(([a,b]) => a === i && b === j);
    if (found < 0) next.push([i,j]);
    else next.splice(found,1);
    if (!next.length) resetClip();
    else {
      const [a,b] = next.at(-1);
      loadClip(current().tracks[a].clips[b], a, b);
      if (next.length > 1) {
        multi = next;
        $("clipNotice").textContent = next.length + " clips · Copy, Move and Delete affect all. Inspector edits last only.";
      }
    }
  } else {
    resetClip();
    $("track").value = i;
    $("start").value = time;
  }
  renderTimeline(true);
};
document.addEventListener("keydown", (e) => {
  if (
    !online ||
    !$("timelineMenu").hidden ||
    $("timelineCue").open ||
    $("sheetKey").open ||
    $("embedDialog").open ||
    $("playbackSetup").open ||
    $("mediaDialog").open ||
    $("sceneDialog").open ||
    $("newTracks").open ||
    $("msCreate").open ||
    $("patchDialog").open ||
    $("blindTimeline").open ||
    $("blind").open ||
    $("question").open ||
    $("files").open ||
    e.target.matches("input,select,textarea")
  )
    return;
  if (e.key === "/") {
    e.preventDefault();
    $("cmd").focus();
  }
  if (view !== "Timeline") return;
  if (graphKeys.keyboard(e)) { e.preventDefault(); return; }
  const op =
    e.ctrlKey || e.metaKey
      ? { c: "copy", v: "paste", z: e.shiftKey ? "redo" : "undo", y: "redo" }[e.key.toLowerCase()]
      : e.key === "Delete"
        ? "delete"
        : null;
  if (op) {
    e.preventDefault();
    $(op).click();
  }
});
const magic = createMagicSheets();
installBrushes();
resetClip();
sync();
setInterval(() => {
  if (token) sync();
}, 250);

function installTrackDialog() {
  const dialog = $("newTracks"),
    rows = $("batchRows");
  let selected = [],
    timeline,
    revision,
    firstTrack;
  let receivers = [];
  const kinds = [
    ["channel", "Channel"],
    ["group", "Group"],
    ["shared", "Shared target"],
    ["timeline", "Nested timeline"],
    ["playback", "Playback Engine"],
    ["obs", "OBS program"],
  ];
  function addRow(kind = "channel", target = "") {
    const row = document.createElement("div");
    row.className = "batchRow";
    row.innerHTML =
      '<label>Count<input aria-label="Track count" type="number" min="1" max="1024" required value="1"></label><label>Type<select aria-label="Track type"></select></label><label class="batchTarget">Target<input aria-label="Track target"></label><button type="button" title="Remove row" aria-label="Remove row">×</button><small></small>';
    const type = row.querySelector("select"),
      count = row.querySelector("input"),
      field = row.querySelector(".batchTarget");
    type.replaceChildren(...kinds.map(([id, label]) => new Option(label, id)));
    type.value = kind;
    function configure(value) {
      let input = document.createElement("input");
      if (type.value === "group") {
        input = document.createElement("select");
        const groups = state.show.patch.groups;
        const ids = Object.keys(groups);
        input.add(
          new Option(ids.length ? "Select group…" : "No groups available", ""),
        );
        for (const id of ids) {
          const size = groups[id].length;
          input.add(
            new Option(
              groupTrackLabel("Group " + id) +
                " · " +
                size +
                (size === 1 ? " fixture" : " fixtures"),
              id,
            ),
          );
        }
        if (value && groups[value]) input.value = value;
      } else if (type.value === "timeline") {
        input = document.createElement("select");
        input.replaceChildren(
          ...state.show.timelines
            .filter((_, i) => i !== timeline)
            .map((t) => new Option(t.name, t.name)),
        );
      } else if (type.value === "playback") {
        input = document.createElement("select");
        const used = state.show.timelines[timeline]?.playback || [];
        const available = receivers.filter(
          (r) => !used.some((t) => t.id === r.id),
        );
        if (!available.length)
          input.add(
            new Option(
              receivers.length ? "Already on timeline" : "No claimed engines",
              "",
            ),
          );
        for (const r of available)
          input.add(
            new Option(
              r.name +
                " · " +
                (r.online ? "Online" : "Offline") +
                " · " +
                r.id.slice(0, 6),
              r.id,
            ),
          );
      } else if (type.value === "obs") {
        input.disabled = true;
        input.value = "Program media";
      } else {
        input.value = value;
        input.placeholder =
          type.value === "shared" ? "1 + 3 or Group 2" : "First number";
        if (type.value !== "shared") {
          input.type = "number";
          input.min = 1;
          input.step = 1;
        }
      }
      input.required = true;
      input.setAttribute("aria-label", "Track target");
      field.replaceChildren(type.value === "group" ? "Group" : "Target", input);
      count.disabled = ["obs", "playback"].includes(type.value);
      if (count.disabled) count.value = 1;
    }
    type.onchange = () => {
      configure("");
      preview();
    };
    row.querySelector("button").onclick = () => {
      row.remove();
      preview();
    };
    configure(target);
    rows.append(row);
  }
  function preview() {
    const targets = [],
      playback = [];
    let obs = 0,
      problem = "",
      total = 0;
    const patch = state.show.patch;
    for (const row of rows.children) {
      const kind = row.querySelector("select").value,
        n = +row.querySelector("input").value,
        value = row.querySelector(".batchTarget").lastElementChild.value.trim();
      let note = "",
        error = "";
      total += n;
      if (!Number.isInteger(n) || n < 1 || total > 1024)
        error = "Choose 1–1024 tracks per batch";
      else if (kind === "playback") {
        const device = receivers.find((d) => d.id === value);
        if (!device)
          error = receivers.length
            ? "No other engines available"
            : "Claim an engine in Playback first";
        else if (playback.some((t) => t.id === value))
          error = "Choose a different engine";
        else {
          playback.push({ id: device.id, name: device.name });
          note = "Starts empty · Add clips on the lane";
        }
      } else if (kind === "obs") {
        if (++obs > 1 || state.show.timelines[timeline]?.obs_track)
          error = "Only one OBS track per timeline";
        note = "Starts at zero · off until enabled";
      } else if (kind === "group") {
        const ids = Object.keys(patch.groups),
          start = ids.indexOf(value);
        if (start < 0)
          error = ids.length
            ? "Select a group"
            : "Create a group in Groups first";
        else if (start + n > ids.length)
          error =
            "Only " + (ids.length - start) + " groups available from here";
        else {
          const batch = ids.slice(start, start + n).map((id) => "Group " + id);
          note =
            n === 1
              ? patch.groups[value].length + " members"
              : batch.join(", ");
          targets.push(...batch);
        }
      } else if (!value) error = "Choose a target";
      else if (kind === "channel") {
        const start = Number(value);
        for (let i = 0; i < n; i++) {
          const id = start + i;
          const entry = patch.fixtures[id];
          if (!entry) {
            error = "Channel " + id + " missing";
            break;
          }
          if (i === 0) note = entry.label || entry.model || entry.profile;
          targets.push(String(id));
        }
        if (n > 1) note = "From " + start + " through " + (start + n - 1);
      } else {
        note =
          kind === "timeline"
            ? "Nested playback"
            : "One target expression per track";
        for (let i = 0; i < n; i++)
          targets.push((kind === "timeline" ? "@" : "") + value);
      }
      const status = row.querySelector("small");
      status.textContent = error || note;
      status.classList.toggle("err", !!error);
      problem ||= error;
    }
    $("batchTotal").textContent = total + " track" + (total === 1 ? "" : "s");
    $("batchAdd").disabled = !total || !!problem || busy;
    $("batchError").textContent = "";
    return { targets, obs: !!obs, playback };
  }
  rows.oninput = preview;
  $("batchMore").onclick = () => {
    addRow();
    preview();
    rows.scrollTop = rows.scrollHeight;
  };
  $("batchShared").onclick = () => {
    rows.replaceChildren();
    addRow("shared", channelExpression(selected));
    preview();
  };
  $("batchCancel").onclick = () => dialog.close();
  $("addTrack").onclick = () => openTracks();
  $("mediaOpen").onclick = () => openTracks(undefined, true);
  async function openTracks(before, playerOnly = false) {
    if (!current() || dialog.open) return;
    timeline = index();
    revision = state.rev;
    firstTrack = before ?? current().tracks.length;
    selected = playerOnly ? [] : selection.slice();
    receivers = [];
    try {
      receivers = (await api("playback/link")).filter((d) => d.claimed);
    } catch (e) {
      if (playerOnly) return tell(e.message, true);
    }
    const expression = playerOnly ? "" : val("cmd");
    if (
      expression &&
      /^(?:\d+|group\b|all\b|[+-])/i.test(expression) &&
      !/\b(at|full|out|set|color|home|record|release)\b/i.test(expression)
    ) {
      try {
        selected = (await api("resolve", { expression, selection: selected }))
          .ids;
      } catch (e) {
        tell(e.message, true);
        return;
      }
    }
    if (state.rev !== revision || index() !== timeline)
      return tell("Timeline changed. Open Tracks again.", true);
    $("tracksTimeline").textContent = current().name;
    rows.replaceChildren();
    const group = /^group\s+(\d+)$/i.exec(expression);
    if (playerOnly) addRow("playback");
    else if (group) addRow("group", String(Number(group[1])));
    else if (selected.length)
      for (const id of selected) addRow("channel", String(id));
    else addRow();
    $("batchShared").hidden = selected.length < 2;
    preview();
    dialog.showModal();
    rows.scrollTop = 0;
    if (!$("batchAdd").disabled) $("batchAdd").focus();
  }
  $("addTrack").openBelow = openTracks;
  $("tracksForm").onsubmit = async (e) => {
    e.preventDefault();
    const batch = preview();
    if ($("batchAdd").disabled) return;
    $("batchAdd").disabled = true;
    if (
      await send({
        op: "tracks",
        index: timeline,
        rev: revision,
        before: firstTrack,
        ...batch,
      })
    ) {
      dialog.close();
      if (batch.targets.length) {
        expanded = new Map(
          [...expanded].map(([i, rows]) => [
            i >= firstTrack ? i + batch.targets.length : i, rows,
          ]),
        );
        $("track").value = firstTrack;
        resetClip();
        renderTimeline(true);
      }
    } else {
      $("batchAdd").disabled = false;
      $("batchError").textContent = $("feedback").textContent;
    }
  };
}

function closeTimelineMenu(restoreFocus = false) {
  const menu = $("timelineMenu");
  if (menu.hidden) return;
  menu.hidden = true;
  if (restoreFocus) menu.trigger?.focus({ preventScroll: true });
  menu.trigger = null;
  menu.replaceChildren();
}
function openTimelineMenu(target, x, y) {
  if (!online || busy || view !== "Timeline") return;
  const menu = $("timelineMenu"),
    lane = target.closest(".lane"),
    t = current(),
    rev = state.rev,
    ti = index();
  const operator = state.user === "operator";
  const i = Number(lane?.dataset.tr),
    track = t?.tracks[i];
  const rect = lane?.getBoundingClientRect(),
    header = target.closest("b");
  const time =
    header || !rect
      ? t?.position
      : Math.max(
          0,
          Math.round(((x - rect.left - num("labels")) * 100) / num("zoom")) /
            100,
        );
  const button = target.closest("[data-clip]");
  const j = button ? +button.dataset.clip : -1,
    clip = track?.clips[j];
  closeTimelineMenu();
  menu.trigger =
    target.closest("button") || lane?.querySelector(".trackMenuButton");
  const section = (text) => {
    const heading = document.createElement("strong");
    heading.textContent = text;
    heading.title = text;
    menu.append(heading);
  };
  const item = (label, run, enabled = true, danger = false) => {
    const b = document.createElement("button");
    b.type = "button";
    b.setAttribute("role", "menuitem");
    b.textContent = label;
    b.disabled = !enabled;
    if (danger) b.className = "danger";
    b.onclick = () => {
      closeTimelineMenu();
      if (state.rev !== rev || index() !== ti || !online)
        return tell("Timeline changed. Open the menu again.", true);
      run();
    };
    menu.append(b);
  };
  async function editTrack(mode) {
    const edit = { mode },
      name = "track " + (i + 1) + " (" + track.target + ")";
    const count =
      track.clips.length + " clip" + (track.clips.length === 1 ? "" : "s");
    if (mode === "retarget") {
      const value = await ask(
        "Channel, group, or @timeline for " + name,
        track.target,
      );
      if (!value?.trim() || value.trim() === track.target) return;
      edit.target = value.trim();
    }
    const question =
      mode === "delete"
        ? "Delete " + name + " and its " + count + "?"
        : mode === "clear"
          ? "Remove " + count + " from " + name + "?"
          : "";
    if (question && !(await ask(question))) return;
    if (await send({ op: "editTrack", index: ti, track: i, edit, rev })) {
      expanded.clear();
      const next = i + ({ duplicate: 1, moveDown: 1, moveUp: -1 }[mode] || 0);
      $("track").value = Math.min(next, current().tracks.length - 1);
      resetClip();
      renderTimeline(true);
      tell(
        ({
          delete: "Track deleted",
          duplicate: "Track duplicated",
          clear: "Clips cleared",
          retarget: "Track target changed",
        }[mode] || "Track moved") + " · Undo available",
      );
    }
  }
  function selectClip() {
    loadClip(clip, i, j);
    renderTimeline(true);
  }
  async function place(c, start, remove = null) {
    const overlaps =
      c &&
      track.clips.some(
        (old) => old.start < start + c.length && old.start + old.length > start,
      );
    if (
      overlaps &&
      !(await ask("This will overwrite overlapping clips. Apply the edit?"))
    )
      return;
    if (
      await send({
        op: "clip",
        index: ti,
        track: i,
        rev,
        remove,
        clip: c ? { ...c, start } : null,
      })
    ) {
      $("track").value = i;
      resetClip();
      renderTimeline(true);
    }
  }
  if (lane?.hasAttribute("data-engine")) {
    const engine = +lane.dataset.engine,
      tr = t.playback[engine],
      clip = target.closest("[data-media]");
    section("Playback · " + tr.name);
    if (clip)
      item(
        "Edit clip…",
        () => openMedia(+clip.dataset.media, engine),
        operator,
      );
    item("Add clip here…", () => openMedia(undefined, engine, time), operator);
    item("Add tracks…", () => $("addTrack").click(), operator);
    item(
      "Remove playback track",
      async () => {
        if (
          await ask(
            "Remove " +
              tr.name +
              " and its " +
              tr.clips.length +
              " clips from this timeline?",
          )
        )
          await send({ op: "removePlayback", index: ti, rev, engine });
      },
      operator,
      true,
    );
  } else if (lane?.classList.contains("obsSource")) {
    obsEditor.menu(target, section, item);
  } else if (lane?.classList.contains("obsLane")) {
    section("OBS · Program media");
    item(
      state.obsDevices.length > 1 ? "OBS outputs…" : linkedObs(t)
        ? "Disable OBS control"
        : "Enable OBS control…",
      () => toggleObs(),
      operator,
    );
    item("Add tracks…", () => $("addTrack").click(), operator);
    const sceneButton = target.closest("[data-scene]");
    if (sceneButton) {
      const j = +sceneButton.dataset.scene,
        clip = t.obs_track.clips[j];
      item("Edit scene clip…", () => openScene(clip.start, j), operator);
      item(
        "Delete scene clip…",
        () => deleteSceneClip({ scene: j, index: ti, track: t.obs_track, rev }),
        operator,
        true,
      );
    }
    item("Add scene here…", () => openScene(time), operator);

    item("Delete OBS track…", removeObs, operator, true);
  } else if (track) {
    if (clip) {
      if (target.hasAttribute("data-key")) {
        item(
          "Edit key on Magic Sheet…",
          () => openSheetKey(i, j, lane.dataset.param, +target.dataset.key),
          operator && !!state.show.magic.length,
        );
        const param = lane.dataset.param,
          n = +target.dataset.key;
        const list = clip.keys[param];
        section(param + " · " + list[n].value + "%");
        const replaceKeys = (updated) => {
          const keys = { ...clip.keys, [param]: updated };
          if (!updated.length) delete keys[param];
          applyGesture({
            op: "clip",
            index: ti,
            rev,
            track: i,
            source: i,
            remove: j,
            clip: { ...clip, keys },
          });
        };
        for (const curve of ["Linear", "Smooth", "Hold"])
          item(
            (curve === list[n].curve ? "✓ " : "") + curve,
            () =>
              replaceKeys(list.map((k, i) => (i === n ? { ...k, curve } : k))),
            operator,
          );
        item(
          "Delete keyframe",
          () => replaceKeys(list.filter((_, i) => i !== n)),
          operator && (list.length > 1 || Object.keys(clip.keys).length > 1),
          true,
        );
      }
      section("Clip · " + clip.start.toFixed(2) + " s");
      item("Edit clip", selectClip);
      item("Copy clip", () => {
        graphKeys.forget();
        copiedSet = null;
        clipboard = { ...clip };
        tell("Clip copied");
      });
      item(
        "Duplicate clip",
        () => place(clip, clip.start + clip.length),
        operator,
      );
      item(
        "Split here",
        async () => {
          if (
            await send({
              op: "clip",
              index: ti,
              track: i,
              rev,
              clip: {
                ...clip,
                start: time,
                offset: clip.offset + (time - clip.start),
                length: clip.start + clip.length - time,
              },
            })
          ) {
            resetClip();
            renderTimeline(true);
          }
        },
        operator && time > clip.start && time < clip.start + clip.length,
      );
      item("Delete clip", () => place(null, 0, j), operator, true);
    } else if (!header) {
      section("At " + time.toFixed(2) + " s");
      item(
        "New clip here",
        () => {
          $("brushDone").click();
          $("track").value = i;
          resetClip();
          $("start").value = time;
          renderTimeline(true);
          $("length").focus();
        },
        operator,
      );
      item(
        "Paste clip here",
        () => place(clipboard, time),
        operator &&
          !!clipboard &&
          track.target.startsWith("@") ===
            (!clipboard.effects?.length &&
              Object.keys(clipboard.keys).length === 0),
      );
    }
    section("Track " + (i + 1) + " · " + track.target);
    item("Add tracks below…", () => $("addTrack").openBelow(i + 1), operator);
    item(
      expanded.has(i) ? "Collapse parameters" : "Expand parameters",
      () => {
        if (!expanded.delete(i)) expanded.set(i, new Map());
        renderTimeline(true);
      },
      !track.target.startsWith("@"),
    );
    item("Change target…", () => editTrack("retarget"), operator);
    item("Duplicate track", () => editTrack("duplicate"), operator);
    item("Move up", () => editTrack("moveUp"), operator && i > 0);
    item(
      "Move down",
      () => editTrack("moveDown"),
      operator && i + 1 < t.tracks.length,
    );
    item(
      "Clear clips…",
      () => editTrack("clear"),
      operator && !!track.clips.length,
      true,
    );
    item("Delete track…", () => editTrack("delete"), operator, true);
  } else {
    section(t?.name || "Timeline");
    if (lane?.classList.contains("ruler")) {
      const flag = target.closest("[data-cue-index]");
      if (flag) {
        const j = +flag.dataset.cueIndex;
        item("Edit cue…", () => timelineCues.edit(j), operator);
        item(
          "Go to cue " + t.markers[j].number,
          () => timelineCues.go(j),
          operator,
        );
      } else item("Add cue here…", () => timelineCues.add(time), operator);
    }
    if (lane?.classList.contains("ruler"))
      item(
        "Seek to " + time.toFixed(2) + " s",
        () => editTime("transport", { mode: "seek", position: time }),
        operator,
      );
    item("New tracks…", () => $("addTrack").click(), operator && !!t);
    item(
      "Add shared output clip…",
      () => openMedia(undefined, undefined, time),
      operator && !!t,
    );
    item("New timeline…", () => $("addTime").click(), operator);
    item(
      "Undo",
      () => $("undo").click(),
      operator && !state.playing.some(Boolean),
    );
    item(
      "Redo",
      () => $("redo").click(),
      operator && !state.playing.some(Boolean),
    );
  }
  menu.hidden = false;
  menu.style.left =
    Math.max(6, Math.min(innerWidth - menu.offsetWidth - 6, x)) + "px";
  menu.style.top =
    Math.max(6, Math.min(innerHeight - menu.offsetHeight - 6, y)) + "px";
  menu.scrollTop = 0;
  menu.querySelector("button:enabled")?.focus({ preventScroll: true });
}
$("roll").oncontextmenu = (e) => {
  e.preventDefault();
  openTimelineMenu(e.target, e.clientX, e.clientY);
};
$("timelineMenu").onkeydown = (e) => {
  const choices = Array.from(
      e.currentTarget.querySelectorAll("button:enabled"),
    ),
    i = choices.indexOf(document.activeElement);
  if (e.key === "Escape" || e.key === "Tab") {
    closeTimelineMenu(true);
    if (e.key === "Escape") e.preventDefault();
  } else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) {
    e.preventDefault();
    const pos =
      e.key === "Home"
        ? 0
        : e.key === "End"
          ? choices.length - 1
          : (i + (e.key === "ArrowDown" ? 1 : -1) + choices.length) %
            choices.length;
    choices[pos]?.focus();
  }
  e.stopPropagation();
};
document.addEventListener(
  "pointerdown",
  (e) => {
    if (!e.target.closest("#timelineMenu")) closeTimelineMenu();
  },
  true,
);
$("roll").addEventListener("scroll", () => closeTimelineMenu());
window.addEventListener("resize", () => closeTimelineMenu());
window.addEventListener("blur", () => closeTimelineMenu());

let sceneEdit = null;
function openScene(start, scene = null) {
  sceneEdit = {
    scene,
    index: index(),
    track: current().obs_track,
    rev: state.rev,
  };
  $("sceneTitle").textContent =
    scene == null ? "Add OBS scene" : "Edit OBS scene";
  $("sceneTime").value = Number(start.toFixed(3));
  $("saveScene").textContent = scene == null ? "Add scene" : "Save clip";
  $("deleteScene").hidden = scene == null;
  $("sceneLive").hidden = !linkedObs(current());
  $("sceneDeviceLabel").hidden = state.obsDevices.length < 2;
  $("sceneDevice").replaceChildren(...state.obsDevices.map((d,i) => new Option(d.name,i)));
  $("sceneDevice").value = catalogDevice();
  $("sceneDevice").disabled = !!linkedObs(current());
  $("sceneError").textContent = "";
  $("sceneChoice").replaceChildren();
  $("sceneDialog").showModal();
  refreshScenes();
}
$("sceneDevice").onchange = () => {
  catalogDevices.set(current().name, num("sceneDevice"));
  refreshScenes();
};
let sceneRequest = 0;
async function refreshScenes() {
  const request = ++sceneRequest;
  const edit = sceneEdit,
    choice = $("sceneChoice"),
    previous = choice.value || edit.track.clips?.[edit.scene]?.scene;
  $("refreshScenes").disabled =
    choice.disabled =
    $("saveScene").disabled =
      true;
  $("sceneResult").textContent = "Reading OBS scenes…";
  try {
    const { scenes, current } = await api("obs/scenes?device=" + num("sceneDevice"));
    if (request !== sceneRequest) return;
    if (sceneEdit !== edit) return;
    choice.replaceChildren(...scenes.map((name) => new Option(name, name)));
    if (previous && !scenes.includes(previous)) {
      choice.prepend(new Option("Unavailable · " + previous, ""));
      choice.value = "";
    } else if (scenes.includes(previous || current))
      choice.value = previous || current;
    choice.disabled = $("saveScene").disabled = !scenes.length;
    $("sceneResult").textContent = scenes.length
      ? "On Program · " + current
      : "No OBS scenes available";
  } catch (e) {
    if (request === sceneRequest && sceneEdit === edit)
      $("sceneResult").textContent =
        e.message + " · Check OBS WebSocket settings";
  } finally {
    if (request === sceneRequest && sceneEdit === edit) $("refreshScenes").disabled = false;
  }
}
$("refreshScenes").onclick = refreshScenes;
$("cancelScene").onclick = () => $("sceneDialog").close();
$("sceneDialog").onclose = () => {
  sceneEdit = null;
};
async function saveSceneChange(edit, clip) {
  const report = (msg) =>
    $("sceneDialog").open
      ? ($("sceneError").textContent = msg)
      : tell(msg, true);
  if (edit.rev !== state.rev || edit.index !== index())
    return report("Timeline changed. Reopen the clip.");
  const old = edit.track.clips?.[edit.scene];
  if (old?.sources?.length && clip) {
    if (clip.scene === old.scene) clip = { ...old, ...clip };
    else if (
      !confirm(
        "Changing the scene removes this clip’s source automation. Continue?",
      )
    )
      return;
  }
  const clips = (edit.track.clips || []).filter((_, i) => i !== edit.scene);
  if (clip) {
    if (clips.some((c) => c.start === clip.start))
      return report(
        "A scene already starts at this time. Edit it or choose another time.",
      );
    clips.push(clip);
    clips.sort((a, b) => a.start - b.start);
  }
  if (
    await send({
      op: "obsTrack",
      index: edit.index,
      track: { ...edit.track, clips },
      rev: edit.rev,
    })
  ) {
    if (request === sceneRequest && sceneEdit === edit) $("sceneDialog").close();
  } else report($("feedback").textContent || "Unable to update scene clip");
}
async function deleteSceneClip(edit) {
  if (
    await ask(
      "Delete the scene clip for " +
        edit.track.clips[edit.scene].scene +
        "? " +
        (edit.track.clips.length === 1
          ? "The empty lane will stop controlling media."
          : "The preceding scene will extend to the next clip."),
    )
  )
    await saveSceneChange(edit, null);
}
$("deleteScene").onclick = () => deleteSceneClip(sceneEdit);
$("sceneForm").onsubmit = (e) => {
  e.preventDefault();
  if (!$("saveScene").disabled && $("sceneChoice").value)
    saveSceneChange(sceneEdit, {
      start: num("sceneTime"),
      scene: $("sceneChoice").value,
    });
};

function trackParameters(i) {
  const names = state.trackParams[index()][i];
  const order = [
    "intensity",
    "red",
    "green",
    "blue",
    "white",
    "amber",
    "pan",
    "tilt",
  ];
  const rank = (k) => (order.includes(k) ? order.indexOf(k) : order.length);
  return [...names].sort((a, b) => rank(a) - rank(b));
}
const curveColors = {
  red: "#ff7272", green: "#6ee794", blue: "#71aaff", white: "#ffffff",
  pan: "#61d9ed", tilt: "#ffb163", zoom: "#c099ff", focus: "#6ee7cb",
};
function parameterLanes(i, tr, lane, l, z) {
  const rows = expanded.get(i);
  let html = "";
  function draw(name, members, child = false) {
    const group = members.length > 1;
    const mode = rows.get(name) ?? (
      child || (!group && tr.clips.some((c) =>
        c.keys[name]?.length || clipLayers(c).some((f) =>
          (f.length == null || (f.start < c.offset + c.length && f.start + f.length > c.offset)) &&
          name in effectValues(f, f.start)
        )
      )) ? "open" : "closed"
    );
    const open = mode === "open";
    const label = group
      ? members.map((k) => `<em style="color:${curveColors[k]}">${name === "Color" ? k[0].toUpperCase() : k}</em>`).join(name === "Color" ? "" : " / ")
      : esc(name);
    const split = group && mode !== "closed"
      ? `<button class="splitParams" title="Switch between shared and individual curves">${open ? "Split" : "Merge"}</button>` : "";
    const title = group ? members.join(" / ") : name;
    html += lane(
      `<button class="paramLabel" aria-expanded="${mode !== "closed"}" title="${esc(title)}">${mode === "closed" ? "▸" : "▾"} ${label}</button>${split}`,
      "sub" + (open ? "" : " compact") + (child ? " child" : ""),
      `data-tr="${i}" data-row="${esc(name)}" data-mode="${mode}"` +
        (group ? ` data-group="${members.join(",")}"` : open ? ` data-param="${esc(name)}"` : ""),
    );
    if (open) tr.clips.forEach((c, j) => {
      const curves = members.map((k) => graph(c, k, z, group ? curveColors[k] : null)).join("");
      html += `<svg ${group ? "" : `data-clip="${j}"`} width="${c.length * z}" style="left:${l + c.start * z}px">${curves}</svg>`;
    });
    html += "</div>";
    if (mode === "split") for (const k of members) draw(k, [k], true);
  }
  for (const [name, members] of parameterGroups(trackParameters(i))) draw(name, members);
  return html;
}
function graph(c, k, z, sharedColor = null) {
  const keys = c.keys[k];
  let overlay = "";
  for (const f of clipLayers(c)) {
    if (!(k in effectValues(f, f.start))) continue;
    const start = f.length == null ? 0 : Math.max(0, f.start - c.offset);
    const end =
      f.length == null
        ? c.length
        : Math.min(c.length, f.start + f.length - c.offset);
    if (end <= start) continue;
    const n = Math.max(12, Math.min(1600, Math.ceil((end - start) * z)));
    const pts = Array.from({ length: n + 1 }, (_, i) => {
      const time = start + ((end - start) * i) / n;
      return (
        time * z +
        "," +
        (48 - effectValues({ ...f, length: null }, c.offset + time)[k] * 0.44)
      );
    });
    overlay +=
      `<polyline fill="none" stroke="${sharedColor || "#79e5d7"}" points="${pts.join(" ")}"/>`;
  }
  if (!Array.isArray(keys)) return overlay;
  const x = (a) => (a.time - c.offset) * z,
    y = (v) => 48 - v * 0.44;
  const line = previewPoints({ [k]: keys }, c.offset, c.length, z)
    .map((point) => point.x + "," + y(point.values[k]))
    .join(" ");
  if (sharedColor)
    return overlay + `<polyline points="${line}" stroke="${sharedColor}" fill="none"><title>${esc(k)}</title></polyline>`;
  return (
    overlay +
    '<polyline points="' +
    line +
    '" stroke="#9bc6d4" fill="none"/>' +
    keys
      .map((a, n) =>
        x(a) < -1e-6 || x(a) > c.length * z + 1e-6
          ? ""
          : `<circle data-key="${n}" cx="${x(a)}" cy="${y(a.value)}" r="4"><title>${(c.start + a.time - c.offset).toFixed(3)} s · ${a.value.toFixed(1)}% · ${a.curve}</title></circle>`,
      )
      .join("")
  );
}
async function moveTrack(d, to) {
  if (d.row === to) return;
  if (
    await send({
      op: "editTrack",
      index: d.index,
      rev: d.rev,
      track: d.row,
      edit: { mode: "moveTo", to },
    })
  ) {
    const order = current().tracks.map((_, i) => i);
    order.splice(to, 0, ...order.splice(d.row, 1));
    expanded = new Map(
      order.flatMap((old, i) => (expanded.has(old) ? [[i, expanded.get(old)]] : [])),
    );
    $("track").value = to;
    resetClip();
    renderTimeline(true);
    tell("Track moved · Higher tracks take priority");
  }
}
async function applyGesture(edit) {
  if (edit.index !== index() || edit.rev !== state.rev)
    return tell("Timeline changed. Try again.", true);
  if (await send(edit)) {
    $("track").value = edit.track;
    resetClip();
    renderTimeline(true);
  }
}
function installClipMove() {
  const roll = $("roll");
  let move;
  function cancel() {
    move = null;
    showSnapLine(null);
    $("snapGuide")?.remove();
  }
  function project(e) {
    if (!move || move.id !== e.pointerId) return;
    showSnapLine(null);
    $("snapGuide")?.remove();
    if (move.rev !== state.rev || move.index !== index()) {
      cancel();
      return;
    }
    if (Math.hypot(e.clientX - move.x, e.clientY - move.y) < 3) return;
    const lane = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest("[data-tr]");
    if (!lane || !roll.contains(lane)) return;
    const track = +lane.dataset.tr,
      source = current().tracks[move.track],
      c = source.clips[move.remove];
    const dest = current().tracks[track];
    if (
      source.target.startsWith("@") !== dest.target.startsWith("@") ||
      (source.target.startsWith("@") && dest.target !== source.target)
    )
      return;
    const { edge, start } = dropStart(e, lane, move);
    showSnapLine(edge);
    const guide = document.createElement("i");
    guide.id = "snapGuide";
    guide.style.left = num("labels") + start * num("zoom") + "px";
    guide.style.width = c.length * num("zoom") + "px";
    guide.classList.toggle("snapped", edge !== null);
    lane.append(guide);
    tell(
      (e.altKey ? "Copy" : "Move") +
        " · " +
        start.toFixed(3) +
        " s" +
        (edge !== null ? " · Snapped" : ""),
    );
    return {
      op: "clip",
      index: move.index,
      track,
      rev: move.rev,
      clip: { ...c, start },
      source: move.track,
      remove: e.altKey ? null : move.remove,
    };
  }
  roll.addEventListener("pointerdown", (e) => {
    const button = e.target.closest("button[data-clip]");
    if (
      !button || e.ctrlKey || e.metaKey ||
      busy ||
      move ||
      e.defaultPrevented ||
      e.button !== 0 ||
      e.target.dataset.edge ||
      val("brushTool") !== "select" ||
      state.user !== "operator"
    )
      return;
    e.preventDefault();
    move = {
      id: e.pointerId,
      index: index(),
      rev: state.rev,
      x: e.clientX,
      y: e.clientY,
      track: +button.closest(".lane").dataset.tr,
      remove: +button.dataset.clip,
      dx: e.clientX - button.getBoundingClientRect().left,
    };
    roll.setPointerCapture(e.pointerId);
  });
  roll.addEventListener("pointermove", project);
  roll.addEventListener("pointerup", (e) => {
    if (!move || move.id !== e.pointerId) return;
    const d = move,
      edit = project(e);
    cancel();
    if (edit) applyGesture(edit);
    else if (d.rev === state.rev && d.index === index()) {
      loadClip(current().tracks[d.track].clips[d.remove], d.track, d.remove);
      renderTimeline(true);
    }
  });
  roll.addEventListener("lostpointercapture", (e) => {
    if (move?.id === e.pointerId) cancel();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") cancel();
  });
}
installClipMove();
function installLaneEditing() {
  const roll = $("roll");
  let gesture;
  const round = (x) => Math.round(x * 100) / 100;
  function finish() {
    gesture = null;
    showSnapLine(null);
    renderTimeline(true);
  }
  function update(e) {
    const g = gesture;
    if (!g || e.pointerId !== g.id) return;
    const { lane, edge, clips, j, clip, z, element, param, key, edit } = g;
    const dx = (e.clientX - g.x + roll.scrollLeft - g.scroll) / z;
    if (edge) {
      if (edit.rev !== state.rev || edit.index !== index()) {
        finish();
        return tell("Timeline changed. Try again.", true);
      }
      const at =
        Math.round(
          (clip.start + (edge === "right" ? clip.length : 0) + dx) * 1000,
        ) / 1000;
      const { clip: next, guide } = snapTrim(
        current(),
        edit.track,
        j,
        edge,
        at,
        z,
        e.ctrlKey,
      );
      showSnapLine(guide);
      element.style.left = num("labels") + next.start * z + "px";
      element.style.width = Math.max(2, next.length * z) + "px";
      element.style.background = paint(next, z);
      edit.clip = next;
      tell(
        next.start.toFixed(2) +
          " – " +
          (next.start + next.length).toFixed(2) +
          " s · " +
          next.length.toFixed(2) +
          " s" +
          (guide !== null ? " · Snapped" : ""),
      );
    } else if (g.cut) {
      const time = round(g.time + dx),
        end = clip.start + clip.length;
      edit.clip =
        time > clip.start && time < end
          ? {
              ...clip,
              start: time,
              length: end - time,
              offset: clip.offset + (time - clip.start),
            }
          : null;
      g.guide.style.left = num("labels") + time * z + "px";
      tell("Cut · " + time.toFixed(2) + " s");
    } else {
      const origin = key == null ? null : clip.keys[param][key];
      const raw = origin
        ? clip.start + origin.time - clip.offset + round(dx)
        : round(g.time + dx);
      const time = snapTimeline(current(), raw, z, {
        bypass: e.altKey || (origin && Math.abs(dx) < 0.001),
        min: clip.start, max: clip.start + clip.length,
      }).start;
      const value = Math.max(
        0,
        Math.min(
          100,
          round(
            origin
              ? origin.value + (g.y - e.clientY) / 0.44
              : (53 + lane.getBoundingClientRect().top - e.clientY) / 0.44,
          ),
        ),
      );
      edit.clip = setGraphKey(clip, param, key, time, value);
      element.innerHTML = graph(edit.clip, param, z);
      const header = roll.querySelector(
        `.trackLane[data-tr="${edit.track}"] button[data-clip="${j}"]`,
      );
      if (header) header.style.background = paint(edit.clip, z);
      const pt = key == null ? null : edit.clip.keys[param][key];
      tell(
        param +
          " · " +
          (pt ? clip.start + pt.time - clip.offset : time).toFixed(2) +
          " s · " +
          value +
          "%",
      );
    }
  }
  roll.addEventListener("pointerdown", (e) => {
    const lane = e.target.closest("[data-tr]");
    if (
      !lane ||
      lane.matches(".compact, [data-group]") ||
      e.button !== 0 ||
      e.defaultPrevented ||
      e.target.closest("b") ||
      busy ||
      gesture ||
      state.user !== "operator"
    )
      return;
    const track = +lane.dataset.tr,
      clips = current().tracks[track].clips,
      param = lane.dataset.param;
    let element = e.target.closest("[data-clip]");
    const cut = val("brushTool") === "cut",
      edge = !cut && e.target.dataset.edge;
    if (!cut && !edge && !param) return;
    const z = num("zoom"),
      time = Math.max(
        0,
        round(
          (e.clientX - lane.getBoundingClientRect().left - num("labels")) / z,
        ),
      );
    const j = element
      ? +element.dataset.clip
      : clips.findIndex((c) => time >= c.start && time < c.start + c.length);
    let clip = clips[j];
    if (!clip && cut) return;
    e.preventDefault();
    const edit = { op: "clip", index: index(), rev: state.rev, track };
    if (clip && !cut) Object.assign(edit, { source: track, remove: j });
    if (!clip) {
      const next = clips.find((c) => c.start > time);
      clip = {
        start: time,
        length: Math.min(
          num("length") > 0 ? num("length") : 5,
          next ? next.start - time : Infinity,
        ),
        offset: 0,
        keys: {},
      };
      element = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      element.style.left = num("labels") + time * z + "px";
      element.setAttribute("width", clip.length * z);
      lane.append(element);
    } else if (!element)
      element = lane.querySelector('[data-clip="' + j + '"]');
    const key = e.target.hasAttribute("data-key")
      ? +e.target.dataset.key
      : null;
    const guide = document.createElement("i");
    if (cut) {
      guide.className = "cutGuide";
      lane.append(guide);
    }
    gesture = {
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      scroll: roll.scrollLeft,
      lane,
      param,
      clips,
      clip,
      j,
      time,
      key,
      edge,
      cut,
      guide,
      z,
      element,
      edit,
    };
    roll.setPointerCapture(e.pointerId);
    update(e);
  });
  roll.addEventListener("pointermove", update);
  roll.addEventListener("pointerup", (e) => {
    if (gesture?.id !== e.pointerId) return;
    update(e);
    if (!gesture) return;
    const { edit, key, x, y, edge, clip, j, param } = gesture;
    finish();
    if (!edit.clip) return tell("Cut inside a clip", true);
    if ((key != null || edge) && e.clientX === x && e.clientY === y) {
      loadClip(clip, edit.track, j);
      if (key != null && state.show.magic.length) {
        $("onSheet").hidden = false;
        $("onSheet").onclick = () =>
          selectedClip?.rev === state.rev
            ? openSheetKey(edit.track, j, param, key)
            : tell("Reselect the key after a show change", true);
      }
      renderTimeline(true);
      return;
    }
    applyGesture(edit);
  });
  roll.addEventListener("lostpointercapture", (e) => {
    if (gesture?.id === e.pointerId) finish();
  });
  document.addEventListener("keydown", (e) => {
    if (gesture && e.key === "Escape") finish();
  });
}
installLaneEditing();
const obsEditor = createObsEditor();

function createObsEditor() {
  let owner,
    chosen = 0,
    catalog,
    request = 0,
    dragKey;
  const roll = $("roll"),
    folded = new Set();
  const identity = () => JSON.stringify([state.name, current()?.name]);
  const open = () => owner === identity();
  const track = () => current().obs_track;
  const clips = () => track()?.clips || [];
  const active = () => clips()[chosen];
  const same = (a, b) =>
    a.container === b.container && a.item === b.item && a.source === b.source;
  const names = { visible: "Visibility", volume: "Volume", mute: "Mute" };
  async function refresh() {
    const seq = ++request, device = catalogDevice(),
      scene = active()?.scene || "";
    if (!scene) {
      catalog = { device, scene, sources: [] };
      renderTimeline(true);
      return;
    }
    catalog = { device, scene, loading: true };
    renderTimeline(true);
    try {
      const data = await api("obs/sources", { scene, device });
      if (seq !== request) return;
      catalog = { ...data, scene, device };
    } catch (e) {
      if (seq !== request) return;
      catalog = { device, scene, error: e.message };
    }
    if (open()) renderTimeline(true);
  }
  function sources() {
    const list = [...(catalog?.sources || [])];
    for (const saved of active()?.sources || [])
      if (!list.some((a) => same(a, saved)))
        list.push({ ...saved, missing: true });
    return list;
  }
  function model(i) {
    const source = sources()[i],
      clip = active();
    const keys = clip.sources?.find((a) => same(a, source))?.keys || {};
    const length =
      (clips()[chosen + 1]?.start ?? (pixels - num("labels")) / num("zoom")) -
      clip.start;
    return { source, clip: { ...clip, length, keys, offset: 0 } };
  }
  let pixels;

  function rows(lane, width, l, z) {
    pixels = width;
    if (chosen >= clips().length) chosen = 0;
    const c = active();
    if (catalog?.device !== catalogDevice() || catalog?.scene !== (c?.scene || "")) {
      queueMicrotask(() => {
        if (open() && track()) refresh();
      });
      return "";
    }
    const status = catalog.loading
      ? "Reading sources…"
      : catalog.error ||
        (!c
          ? "Add a scene clip to automate sources"
          : catalog.sources.length
            ? "Click to add · Drag to edit · Right-click for options · Audio is shared"
            : "No scene items");
    let html = lane(
      '<button id="reloadSources" title="Refresh OBS source list">↻ Sources</button>',
      "obsSource sourceHead",
    );
    html +=
      '<div class="sourceChoices">' +
      (c
        ? '<select aria-label="Scene clip to edit" id="sourceClip">' +
          clips()
            .map(
              (a, n) =>
                `<option value="${n}" ${chosen === n ? "selected" : ""}>${a.start}s · ${esc(a.scene)}</option>`,
            )
            .join("") +
          "</select>"
        : '<button id="createScene">+ Scene</button>') +
      "<small>" +
      esc(status) +
      "</small></div></div>";
    if (!c) return html;
    sources().forEach((source, i) => {
      const { clip } = model(i),
        key = JSON.stringify([source.container, source.item]);
      const title =
        (source.missing ? "Offline · " : "") +
        (source.container !== c.scene ? source.container + " / " : "") +
        source.source;
      html +=
        lane(
          `<button data-fold-source="${i}" title="${esc(title)} · Item ${source.item}" aria-expanded="${!folded.has(key)}">${folded.has(key) ? "▸" : "▾"} ${esc(title)}</button>`,
          "obsSource sourceHead",
        ) + "</div>";
      if (folded.has(key)) return;
      for (const p of Object.keys(names)) {
        if (p !== "visible" && source[p] == null && !clip.keys[p]) continue;
        const value = p === "visible" ? source.enabled : source[p];
        const level =
          value == null
            ? ""
            : p === "volume"
              ? Math.round(value) + "%"
              : value
                ? "On"
                : "Off";
        html += lane(
          `<label title="Last read from OBS">${names[p]} <small>${level}</small></label>`,
          "obsSource sub",
          `data-source="${i}" data-field="${p}"`,
        );
        html += `<svg width="${clip.length * z}" style="left:${l + clip.start * z}px">${graph(clip, p, z)}</svg></div>`;
      }
    });
    return html;
  }
  function bind() {
    $("obsCaret").onclick = () => {
      if (open()) {
        owner = null;
        request++;
        renderTimeline(true);
        return;
      }
      owner = identity();
      chosen = Math.max(
        0,
        clips().findLastIndex((c) => c.start <= current().position),
      );
      refresh();
    };
    if (!open()) return;
    if ($("reloadSources")) $("reloadSources").onclick = refresh;
    if ($("createScene"))
      $("createScene").onclick = () => openScene(current().position);
    if ($("sourceClip"))
      $("sourceClip").onchange = (e) => {
        chosen = +e.target.value;
        refresh();
      };
    for (const b of all("[data-fold-source]"))
      b.onclick = () => {
        const src = sources()[+b.dataset.foldSource],
          key = JSON.stringify([src.container, src.item]);
        if (!folded.delete(key)) folded.add(key);
        renderTimeline(true);
      };
  }
  function editFor(lane) {
    const { clip, source } = model(+lane.dataset.source);
    return {
      clip,
      source,
      p: lane.dataset.field,
      rev: state.rev,
      index: index(),
      which: chosen,
      track: track(),
    };
  }
  async function commit(edit, keys) {
    if (edit.rev !== state.rev || edit.index !== index())
      return tell("Timeline changed. Try again.", true);
    const { source, which } = edit;
    const updated = edit.track.clips.slice();
    const original = updated[which];
    const sources = (original.sources || []).filter((a) => !same(a, source));
    if (Object.keys(keys).length)
      sources.push({
        item: source.item,
        container: source.container,
        source: source.source,
        keys,
      });
    updated[which] = { ...original, sources };
    if (
      linkedObs(current()) &&
      !(await ask(
        "OBS is linked. This edit may change Program visibility or shared audio immediately. Apply?",
      ))
    )
      return;
    await send({
      op: "obsTrack",
      track: { ...edit.track, clips: updated },
      index: edit.index,
      rev: edit.rev,
    });
  }
  function update(e) {
    const g = dragKey;
    if (!g || g.id !== e.pointerId) return;
    const { clip, p, which } = g.edit;
    const rect = g.svg.getBoundingClientRect(),
      point = g.n == null ? null : clip.keys[p][g.n];
    const delta = (e.clientX - g.x) / num("zoom");
    const time = point
      ? point.time + delta
      : (e.clientX - rect.left) / num("zoom");
    const max = clip.length - (clips()[which + 1] ? 0.001 : 0);
    const at = Math.max(0, Math.min(max, Math.round(time * 1000) / 1000));
    const level = point
      ? point.value + (g.y - e.clientY) / 0.44
      : (48 + rect.top - e.clientY) / 0.44;
    const v =
      p === "volume"
        ? Math.min(100, Math.max(0, Math.round(level * 10) / 10))
        : level >= 50
          ? 100
          : 0;
    let result = setGraphKey(clip, p, g.n, clip.start + at, v);
    // Keep the source's starting level until a later toggle, or fade from it.
    if (!clip.keys[p] && at > 0) {
      const source = g.edit.source;
      const initial = p === "visible" ? source.enabled : source[p];
      if (initial != null) {
        const value =
          p === "volume"
            ? Math.min(100, Math.max(0, initial))
            : initial
              ? 100
              : 0;
        result = setGraphKey(result, p, null, clip.start, value);
      }
    }
    if (p !== "volume")
      result.keys[p] = result.keys[p].map((k) => ({ ...k, curve: "Hold" }));
    g.keys = result.keys;
    g.svg.innerHTML = graph(result, p, num("zoom"));
    tell(
      names[p] +
        " · " +
        at.toFixed(3) +
        " s into scene · " +
        (p === "volume" ? v + "%" : v ? "On" : "Off"),
    );
  }
  roll.addEventListener("pointerdown", (e) => {
    const svg = e.target.closest(".obsSource svg");
    if (!svg || busy || e.button !== 0 || state.user !== "operator" || dragKey)
      return;
    e.preventDefault();
    dragKey = {
      svg,
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      n: e.target.hasAttribute("data-key") ? +e.target.dataset.key : null,
      edit: editFor(svg.closest(".lane")),
    };
    roll.setPointerCapture(e.pointerId);
    update(e);
  });
  roll.addEventListener("pointermove", update);
  roll.addEventListener("pointerup", (e) => {
    if (dragKey?.id !== e.pointerId) return;
    update(e);
    const g = dragKey;
    dragKey = null;
    renderTimeline(true);
    if (g.n != null && g.x === e.clientX && g.y === e.clientY) return;
    commit(g.edit, g.keys);
  });
  function cancel() {
    dragKey = null;
    renderTimeline(true);
  }
  roll.addEventListener("lostpointercapture", (e) => {
    if (dragKey?.id === e.pointerId) cancel();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && dragKey) cancel();
  });
  function menu(target, section, item) {
    section("OBS source automation");
    if (target.hasAttribute("data-key")) {
      const edit = editFor(target.closest(".lane")),
        { clip, p } = edit,
        n = +target.dataset.key;
      const change = (key) => {
        const keys = { ...clip.keys },
          list = [...keys[p]];
        if (key) list[n] = { ...list[n], ...key };
        else list.splice(n, 1);
        if (list.length) keys[p] = list;
        else delete keys[p];
        commit(edit, keys);
      };
      if (p === "volume")
        for (const curve of ["Linear", "Smooth", "Hold"])
          item(curve, () => change({ curve }));
      else
        item("Toggle " + names[p], () =>
          change({ value: clip.keys[p][n].value ? 0 : 100 }),
        );
      item("Delete keyframe", () => change(null), true, true);
    }
    item("Refresh sources", refresh);
  }
  return { open, rows, bind, menu };
}

function clipDecorations(c, tr, z) {
  const name = tr.target.startsWith("@")
    ? tr.target.slice(1)
    : (c.effects || [])
        .map(effectTitle)
        .join(" + ");
  let text = name ? '<strong class="clipName">' + esc(name) + "</strong>" : "";
  for (const side of ["enter", "exit"]) {
    const width = Math.min(c.length, c.transition?.[side] || 0) * z;
    if (width)
      text +=
        '<i class="fadeMark ' +
        side +
        '" style="width:' +
        width +
        'px" title="' +
        (side === "exit"
          ? "Fade out"
          : c.transition.cross
            ? "Crossfade"
            : "Fade in") +
        '"></i>';
  }
  return text;
}

function showFrame(seconds) {
  return Math.floor(seconds*timebase(state.show.frame_rate).fps + 1e-7);
}
function formatTimecode(seconds) {
  return frameLabel(showFrame(seconds),state.show.frame_rate);
}
$("clockRate").onchange = async () => {
  if (!await send({op:"clockRate",rate:val("clockRate")}))
    $("clockRate").value = state.show.frame_rate || "30";
};
for(const [id,delta] of [["prevFrame",-1],["nextFrame",1]]) {
  $(id).onclick = () => {
    if(!current() || state.playing[index()]) return;
    editTime("timecode",{frame:Math.max(0,showFrame(current().position)+delta)});
  };
}
$("clock").onclick = async () => {
  const rev=state.rev, rate=state.show.frame_rate || "30";
  const value=await ask("Main timecode · "+frameLabel(0,rate)+" · "+rate+" fps",
    formatTimecode(current().position));
  if(value==null) return;
  const frame=parseLabel(value,rate);
  if(frame==null) return tell("Invalid or skipped frame label for "+rate+" fps",true);
  editTime("timecode",{rev,frame});
};
$("master").onclick = () => editTime("mainClock");
$("embed").onclick = () => {
  const choices = state.show.timelines.flatMap((t, i) =>
    i === index() || i === state.mainIndex ? [] : [new Option(t.name, i)],
  );
  if (!choices.length)
    return tell(
      "Create a second timeline first. The main timeline cannot be embedded.",
      true,
    );
  $("childTimeline").replaceChildren(...choices);
  $("childTimeline").onchange = () => {
    const t = state.show.timelines[num("childTimeline")];
    const end = Math.max(
      0,
      ...t.tracks.map((tr) => {
        const c = tr.clips.at(-1);
        return c ? c.start + c.length : 0;
      }),
      t.markers.at(-1)?.time || 0,
    );
    const last = t.obs_track?.clips?.at(-1);
    $("childDuration").value =
      Math.max(
        end,
        last
          ? last.start +
              (linkedObs(t)?.duration || 10)
          : 0,
      ) || 5;
  };
  $("childTimeline").onchange();
  $("childStart").value = current().position.toFixed(3);
  const rev = state.rev;
  $("embedForm").onsubmit = async (e) => {
    e.preventDefault();
    $("embedDialog").close();
    if (
      await editTime("embed", {
        child: num("childTimeline"),
        start: num("childStart"),
        length: num("childDuration"),
        rev,
      })
    ) {
      const i = current().tracks.length - 1;
      loadClip(current().tracks[i].clips[0], i, 0);
      renderTimeline(true);
    }
  };
  $("embedDialog").showModal();
};
$("cancelEmbed").onclick = () => $("embedDialog").close();

function icon(name) {
  const paths = {
    plus: "M12 5v14M5 12h14",
    pause: "M8 5v14M16 5v14",
    play: "M6 4l13 8-13 8z",
    stop: "M5 5h14v14H5z",
    pop: "M10 4H4v16h16v-6M14 3h7v7M21 3L10 14",
    select: "M4 3l16 10-7 1-3 7z",
    cut: "M8 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 9l13 10M8 15l13-10",
    key: "M12 3l9 9-9 9-9-9z",
    effect: "M2 12Q7 -4 12 12T22 12",
    transition: "M3 5l18 14M3 19L21 5",
    undo: "M4 10h10a6 6 0 0 1 0 12M9 5l-5 5 5 5",
    redo: "M20 10H10a6 6 0 0 0 0 12M15 5l5 5-5 5",
    close: "M6 6l12 12M18 6L6 18",
  };
  return `<svg class="deskIcon" aria-hidden="true" viewBox="0 0 24 24" fill="${["stop", "play"].includes(name) ? "currentColor" : "none"}" stroke="currentColor" stroke-width="${name === "pause" ? 4 : 2}" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[name]}"/></svg>`;
}
function decorateButtons() {
  for (const b of all("button")) {
    const plus = b.textContent.trim().startsWith("+ ");
    const type = plus
      ? "plus"
      : b.dataset.tool ||
        b.dataset.mode ||
        { window: "pop", msPop: "pop", undo: "undo", redo: "redo" }[b.id];
    if (!type || type === "next") continue;
    const title = b.textContent.trim().replace(/^[+↗↖✂▶Ⅱ■]\s*/, "");
    b.innerHTML =
      icon(type) +
      (b.id === "selectionTrack"
        ? '<span id="selectionCount"></span>'
        : esc(title));
    if (!title) b.setAttribute("aria-label", b.title || type);
  }
}
decorateButtons();

async function openSheetKey(track, j, param, n) {
  const rev = state.rev,
    ti = index(),
    tr = current().tracks[track],
    clip = tr.clips[j],
    key = clip.keys[param][n];
  let ids;
  try {
    ids = (
      await api("resolve", { expression: tr.target, selection: [] })
    ).ids.filter((id) => param in state.values[id]);
  } catch (e) {
    return tell(e.message, true);
  }
  if (!ids.length || rev !== state.rev)
    return tell("Reselect the keyframe", true);
  const dialog = $("sheetKey"),
    canvas = $("keyCanvas"),
    stage = $("keyStage"),
    sheets = state.show.magic;
  const at = clip.start + key.time - clip.offset;
  $("keyTitle").textContent =
    tr.target + " · " + param + " · " + at.toFixed(3) + " s";
  $("keyParam").textContent = param;
  $("keyLevel").value = $("keyNumber").value = key.value;
  $("keySheet").replaceChildren(...sheets.map((s, i) => new Option(s.name, i)));
  const match = sheets.findIndex((s) =>
    s.items.some((o) => o.kind === "fixture" && ids.includes(o.id)),
  );
  $("keySheet").value = Math.max(match, 0);
  let draftKeys = clip.keys;
  function draw() {
    const sheet = sheets[num("keySheet")];
    const { x, y, scale } = sheetView(
      sheet.items,
      canvas.clientWidth,
      canvas.clientHeight,
      "fit",
    );
    stage.style.transform = `translate(${x}px,${y}px) scale(${scale})`;
    stage.replaceChildren(
      ...sheet.items.map((o) => {
        const b = document.createElement("button"),
          fixture = o.kind === "fixture",
          active = fixture && ids.includes(o.id);
        b.className =
          "msItem " + o.kind + " " + o.shape + (active ? " active" : "");
        Object.assign(b.style, {
          left: o.x + "px",
          top: o.y + "px",
          width: o.w + "px",
          height: o.h + "px",
          transform: "rotate(" + o.angle + "deg)",
          fontSize: Math.min(25, o.h * 0.25) + "px",
        });
        b.style.setProperty("--turn", -o.angle + "deg");
        b.style.setProperty("--paint", o.color);
        const label = document.createElement("span");
        label.textContent = o.label || (fixture ? o.id : "");
        b.append(label);
        b.tabIndex = -1;
        if (active) {
          const v = { ...state.values[o.id] };
          for (const [p, list] of Object.entries(draftKeys))
            v[p] = interpolate(list, key.time);
          b.style.setProperty("--light", color(v));
          b.classList.toggle("lit", v.intensity > 0);
          b.title =
            "Ch " + o.id + " · " + param + " " + v[param].toFixed(1) + "%";
          b.onclick = () => $("keyNumber").select();
        } else if (o.kind === "colorPalette") {
          b.onclick = () => {
            const list = ids.map((id) => o.levels?.[id]).filter(Boolean);
            if (
              !list.length ||
              list.some((v) => JSON.stringify(v) !== JSON.stringify(list[0]))
            )
              return ($("keyTitle").textContent =
                "Palette needs a common color for this track");
            for (const [p, value] of Object.entries(list[0]))
              if (trackParameters(track).includes(p)) {
                draftKeys = setGraphKey(
                  { ...clip, keys: draftKeys },
                  p,
                  null,
                  at,
                  value,
                ).keys;
              }
            $("keyLevel").value = $("keyNumber").value = interpolate(
              draftKeys[param],
              key.time,
            );
            draw();
          };
        } else if (o.kind === "level" && param === "intensity") {
          b.onclick = () => setValue(o.level);
        } else b.disabled = true;
        return b;
      }),
    );
  }
  function setValue(value) {
    if (!(value >= 0 && value <= 100)) return;
    draftKeys = setGraphKey(
      { ...clip, keys: draftKeys },
      param,
      n,
      at,
      value,
    ).keys;
    $("keyNumber").value = $("keyLevel").value = value;
    draw();
  }
  $("keyLevel").oninput = (e) => setValue(+e.target.value);
  $("keyNumber").oninput = (e) => {
    if (e.target.checkValidity()) {
      const val = +e.target.value;
      draftKeys = setGraphKey(
        { ...clip, keys: draftKeys },
        param,
        n,
        at,
        val,
      ).keys;
      $("keyLevel").value = val;
      draw();
    }
  };
  $("keySheet").onchange = draw;
  $("cancelKey").onclick = () => dialog.close();
  $("saveKey").onclick = () => {
    if (!$("keyNumber").reportValidity()) return;
    dialog.close();
    applyGesture({
      op: "clip",
      index: ti,
      track,
      source: track,
      remove: j,
      clip: { ...clip, keys: draftKeys },
      rev,
    });
  };
  dialog.showModal();
  draw();
  const observer = new ResizeObserver(draw);
  observer.observe(canvas);
  dialog.onclose = () => observer.disconnect();
}

let mediaEdit,
  libraryFiles = [];
const mediaMessage = (s) => ($("mediaMsg").textContent = s);
const selectedFile = () =>
  libraryFiles.find((f) => f.hash === val("mediaList"));
function listMedia(hash) {
  const found = libraryFiles.filter((f) =>
    f.name.toLowerCase().includes(val("mediaSearch").toLowerCase()),
  );
  $("mediaList").replaceChildren(
    ...found.map(
      (f) =>
        new Option(
          f.name +
            " · " +
            f.duration.toFixed(3) +
            " s · " +
            (f.size / 1048576).toFixed(1) +
            " MiB",
          f.hash,
        ),
    ),
  );
  $("mediaList").value = hash || "";
  $("mediaUsage").textContent = selectedFile()?.used?.length
    ? "Used in " + selectedFile().used.join(", ")
    : "";
}
async function loadMedia(hash) {
  const m = await api("media");
  libraryFiles = m.files.sort((a, b) => a.name.localeCompare(b.name));
  if ($("mediaDialog").open) listMedia(hash);
  updateOutputs(m.devices);
  drawLibrary();
}
function drawLibrary() {
  const files = libraryFiles.filter((f) =>
    f.name.toLowerCase().includes(val("libraryQuery").toLowerCase()),
  );
  $("mediaRows").innerHTML = files.length
    ? statusTable(
        ["File", "Duration", "Size", "Used on timelines"],
        files.map((f) => [
          f.name,
          f.duration.toFixed(3) + " s",
          (f.size / 1048576).toFixed(1) + " MiB",
          f.used.join(", ") || "Unused",
        ]),
      )
    : "<p>No matching media. Upload a file here, then add a clip on a Playback track.</p>";
}
function updateOutputs(devices) {
  const names = new Set([
    "Program",
    ...devices.map((d) => d.output),
    ...state.show.timelines.flatMap((t) =>
      (t.media || []).map((c) => c.output),
    ),
  ]);
  $("outputs").replaceChildren(...Array.from(names, (n) => new Option(n, n)));
}
function manageError(e) {
  $("receiverStatus").textContent = e.message;
}
async function setPlaybackOutput(device, run) {
  if (run && !(await ask("Start enabled video and audio outputs on " + device.name + "?")))
    return;
  await api("playback/link", { handle: device.handle, run, startTicket: device.startTicket });
}

const outputMenu = $("outputMenu");
let outputPoll, outputRequest = 0, obsChoices;
function positionOutputs() {
  const button = $("outputToggle").getBoundingClientRect();
  outputMenu.style.top = button.bottom + 6 + "px";
  outputMenu.style.right = Math.max(8, Math.min(innerWidth - button.right,
    innerWidth - outputMenu.offsetWidth - 8)) + "px";
  outputMenu.style.maxHeight = Math.max(100, innerHeight - button.bottom - 14) + "px";
}
window.addEventListener("resize", () => {
  if (outputMenu.matches(":popover-open")) positionOutputs();
});
function drawOutputChecks() {
  const light = $("lightOutput"), list = $("obsOutputs");
  const readOnly = state.user !== "operator", blocked = readOnly || state.sandbox;
  light.checked = state.armed;
  light.disabled = readOnly || (!state.armed && (blocked || !state.destination));
  $("lightDetail").textContent = state.destination
    ? state.protocol + " · " + state.destination : "No destination configured";
  const choices = state.show.timelines.flatMap((t, i) => t.obs_track ? [[t.name, i]] : []);
  const signature = JSON.stringify([choices, state.obsDevices.map(d => d.name)]);
  if (signature !== obsChoices) {
    obsChoices = signature;
    list.hidden = !choices.length;
    list.replaceChildren();
    if (!choices.length) return;
    for (const [device, link] of state.obsDevices.entries()) {
      const row = document.createElement("div");
      row.innerHTML = '<label><input type="checkbox"><span><strong></strong><small></small></span></label><select></select>';
      row.querySelector("strong").textContent = link.name;
      const select = row.querySelector("select");
      select.setAttribute("aria-label", link.name + " timeline");
      select.replaceChildren(...choices.map(([name, i]) => new Option(name, i)));
      if (choices.some(([, i]) => i === index())) select.value = index();
      row.querySelector("input").onchange = e => {
        const start = e.target.checked;
        drawOutputChecks();
        return start ? toggleObs(Number(select.value), device)
          : send({ op: "obs", device, index: null });
      };
      list.append(row);
    }
  }
  if (!choices.length) return;
  for (const [i, link] of state.obsDevices.entries()) {
    const row = list.children[i], check = row.querySelector("input"), select = row.querySelector("select");
    check.checked = link.timeline !== null;
    check.disabled = readOnly || (!check.checked && blocked);
    select.hidden = check.checked || choices.length < 2;
    select.disabled = blocked;
    if (check.checked) select.value = choices.find(([name]) => name === link.timeline)?.[1] ?? choices[0][1];
    const detail = check.checked ? link.timeline + " · " + link.status
      : choices.length === 1 ? choices[0][0] : "Choose a timeline";
    const label = row.querySelector("small");
    if (label.textContent !== detail) label.textContent = detail;
  }
}
$("lightOutput").onchange = (e) => {
  const start = e.target.checked;
  drawOutputChecks();
  return send(start ? { op: "arm", enable: true } : { op: "stopLighting" });
};
async function pollOutputDevices() {
  clearTimeout(outputPoll);
  const request = ++outputRequest, list = $("playbackOutputs");
  if (state.user !== "operator") {
    list.innerHTML = "<small>Operator access required</small>";
    return;
  }
  try {
    const devices = (await api("playback/link")).filter(d => d.claimed);
    if (request !== outputRequest || !outputMenu.matches(":popover-open")) return;
    if (!devices.length) {
      list.innerHTML = "<small>No claimed engines</small>";
      return;
    }
    const handles = new Set(devices.map(d => d.handle));
    for (const row of Array.from(list.children))
      if (!handles.has(row.device?.handle)) row.remove();
    for (const d of devices) {
      let row = Array.from(list.children).find(r => r.device.handle === d.handle);
      if (!row) {
        row = document.createElement("label");
        row.innerHTML = '<input type="checkbox"><span><strong></strong><small></small></span>';
        row.firstChild.onchange = async (e) => {
          const check = e.target, run = check.checked;
          check.checked = row.device.active;
          row.pending = check.disabled = true;
          $("outputNote").textContent = "";
          try {
            await setPlaybackOutput(row.device, run);
          } catch (err) {
            $("outputNote").textContent = err.message;
            tell(err.message, true);
          } finally {
            row.pending = false;
            if (outputMenu.matches(":popover-open")) pollOutputDevices();
          }
        };
        list.append(row);
      }
      row.device = d;
      const enabled = d.config.outputs.some(o => o.enabled);
      row.firstChild.checked = d.active;
      row.firstChild.disabled = row.pending || !d.active &&
        (state.sandbox || !d.online || !d.report?.boot || d.pendingStop || !enabled);
      row.querySelector("strong").textContent = d.name;
      row.querySelector("small").textContent = d.pendingStop ? "Stop unconfirmed"
        : !d.online || !d.report?.boot ? "Offline" : !enabled ? "No outputs enabled"
        : d.report.renderer?.running ? "Output active" : d.active ? "Starting…" : "Standby";
    }
  } catch (err) {
    if (request === outputRequest) list.innerHTML = "<small>Playback status unavailable</small>";
  } finally {
    if (request === outputRequest && outputMenu.matches(":popover-open"))
      outputPoll = setTimeout(pollOutputDevices, 1500);
  }
}
outputMenu.ontoggle = () => {
  clearTimeout(outputPoll);
  outputRequest++;
  if (!outputMenu.matches(":popover-open")) return;
  positionOutputs();
  obsChoices = null;
  drawOutputChecks();
  $("outputNote").textContent = "";
  $("playbackOutputs").innerHTML = "<small>Checking engines…</small>";
  pollOutputDevices();
};

let receiverList = [];
async function refreshReceivers() {
  const rows = await api("playback/link");
  if (view !== "Playback") return;
  receiverList = rows;
  updateOutputs(rows);

  const body = rows
    .map((d) => {
      const r = d.report || {},
        render = r.renderer || {};
      if (!d.claimed)
        return `<tr><td><strong>${esc(d.name)}</strong><br><small>${esc(d.id)}</small></td><td class="connected">Available</td><td>Program</td><td>Waiting for claim</td><td>—</td><td><button class="primary" data-claim="${d.handle}">Claim</button></td></tr>`;
      const status = d.pendingStop ? "Stop unconfirmed" : !d.report
        ? "Offline"
        : !d.online
          ? "Offline"
          : render.running
            ? "Output active"
            : d.active
              ? "Starting…"
              : "Standby";
      const frame = Number.isFinite(render.frame)
        ? render.frame.toFixed(3) + " s"
        : "";
      return `<tr><td><strong>${esc(d.name)}</strong><br><small title="${esc(r.id || "")}">${esc(r.name || "")} ${esc(r.version || "")}</small></td>
 <td class="${d.online ? "connected" : ""}">${status}</td>
 <td>${esc(d.output)}${d.config.outputs.map((out, i) => `<small>${esc(out.name)} · ${esc(out.mode)} · ${!out.enabled ? "Disabled" : esc(r.outputs?.[i]?.error || (r.outputs?.[i]?.running ? "Live" : out.width + "×" + out.height))}</small>`).join("")}</td>
 <td>${d.online ? esc(render.error || r.transfer || "") : "—"}</td><td>${d.online ? frame : ""}</td>
 <td><button data-setup="${d.handle}">Configure</button><button class="primary" data-run="${d.handle}" ${!d.active && (state.sandbox || !d.online || !r.boot) ? "disabled" : ""}>${d.active ? "Stop" : "Start"}</button><button data-remove="${d.handle}">Remove</button></td></tr>`;
    })
    .join("");
  const table = body
    ? "<table><thead><tr><th>Computer</th><th>Status</th><th>Output</th><th>Media</th><th>Frame</th><th></th></tr></thead><tbody>" +
      body +
      "</tbody></table>"
    : "<p>Waiting for Playback computers to connect…</p>";
  if ($("mediaDevices").innerHTML !== table)
    $("mediaDevices").innerHTML = table;
}
function refreshManagers() {
  const allowed = state.user === "operator";
  $("receiverPanel").hidden =
    $("libraryPanel").hidden =
    $("mediaRefresh").hidden =
      !allowed;
  $("showAddress").textContent = location.host;
  if (!allowed) return;
  if (view === "Playback") refreshReceivers().catch(manageError);
  if (view === "Media")
    loadMedia().catch((e) => ($("uploadStatus").textContent = e.message));
}
setInterval(() => {
  if (
    view === "Playback" &&
    online &&
    state?.user === "operator" &&
    !document.hidden
  )
    refreshReceivers().catch(manageError);
}, 1500);
$("libraryQuery").oninput = drawLibrary;
$("refreshPlayback").onclick = refreshManagers;
$("mediaDevices").onclick = async (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  const name = b.closest("tr").querySelector("strong").textContent;
  if (b.dataset.setup)
    return configureReceiver(
      receiverList.find((d) => d.handle === b.dataset.setup),
    );
  if (b.dataset.run) {
    const handle = b.dataset.run,
      device = receiverList.find((d) => d.handle === handle);
    if (!device) return;
    try {
      await setPlaybackOutput(device, !device.active);
      $("receiverStatus").textContent = "";
      await refreshReceivers();
    } catch (e) {
      manageError(e);
    }
    return;
  }
  const handle = b.dataset.remove || b.dataset.claim;
  const remove = !!b.dataset.remove,
    claim = !!b.dataset.claim;
  let output = "Program";
  if (remove) {
    if (
      !(await ask(
        "Remove " + name + " and allow another Show Engine to claim it?",
      ))
    )
      return;
  }
  try {
    await api("playback/link", { handle, remove, claim, output });
    $("receiverStatus").textContent = claim
      ? name + " claimed. Choose Configure to set up outputs."
      : remove
        ? name + " removed. Offline receivers unlock when they reconnect."
        : "";
    await refreshReceivers();
  } catch (e) {
    manageError(e);
  }
};
async function openMedia(slot, engine, start) {
  if (state.user !== "operator") return;
  const t = current(),
    tr = t?.playback?.[engine],
    c = (tr ? tr.clips : t?.media)?.[slot];
  mediaEdit = { slot, engine, index: index(), rev: state.rev };
  $("mediaOutput").closest("label").hidden = !!tr;

  $("mediaTitle").textContent =
    (c ? "Edit clip" : "Add clip") + " · " + (tr?.name || "Shared output");
  $("mediaSearch").value = "";
  $("mediaFile").value = "";
  $("mediaDelete").hidden = !c;
  $("mediaSave").disabled = !t;
  $("mediaSave").textContent = c ? "Apply" : "Add clip";
  for (const [k, v] of Object.entries({
    Output: c?.output ?? "Program",
    Start: c?.start ?? start ?? t?.position ?? 0,
    Offset: c?.offset ?? 0,
    Length: c?.length ?? 0,
    In: c?.fade_in ?? 0,
    Out: c?.fade_out ?? 0,
    Volume: (c?.volume ?? 1) * 100,
    Opacity: (c?.opacity ?? 1) * 100,
  }))
    $("media" + k).value = v;
  $("mediaAudio").checked = !!c?.audio_only;
  mediaMessage(t ? "" : "Create a timeline to add clips.");
  $("mediaList").replaceChildren();
  $("mediaDialog").showModal();
  try {
    await loadMedia(c?.hash);
    if (c && !selectedFile()) mediaMessage("Missing file · upload " + c.name);
    else if (!libraryFiles.length)
      mediaMessage("Upload a file in Media first.");
    else if (!c && libraryFiles.length === 1) {
      $("mediaList").value = libraryFiles[0].hash;
      $("mediaList").onchange();
    }
  } catch (e) {
    mediaMessage(e.message);
  }
}

$("mediaClose").onclick = () => $("mediaDialog").close();
$("mediaDialog").onclose = () => {
  mediaEdit = null;
};
$("mediaRefresh").onclick = refreshManagers;
$("mediaSearch").oninput = () => listMedia(val("mediaList"));
$("mediaList").onchange = () => {
  const f = selectedFile();
  if (!f) return;
  $("mediaOffset").value = 0;
  $("mediaLength").value = f.duration;
  $("mediaUsage").textContent = f.used.length
    ? "Used in " + f.used.join(", ")
    : "";
};
$("mediaOffset").onchange = () => {
  const f = selectedFile();
  if (f)
    $("mediaLength").value = Math.min(
      num("mediaLength"),
      Math.max(0, f.duration - num("mediaOffset")),
    );
};
$("mediaFile").onchange = async () => {
  const file = $("mediaFile").files[0];
  if (!file) return;
  const url = URL.createObjectURL(file),
    probe = document.createElement("video"),
    uploadMessage = (s) => ($("uploadStatus").textContent = s);
  $("mediaFile").disabled = true;
  try {
    const duration = await new Promise((resolve, reject) => {
      probe.onloadedmetadata = () => resolve(probe.duration);
      probe.onerror = () => reject(Error("Unsupported media"));
      probe.preload = "metadata";
      probe.src = url;
    });
    const hash = await new Promise((resolve, reject) => {
      const r = new XMLHttpRequest();
      r.open(
        "POST",
        "/media?" + new URLSearchParams({ name: file.name, duration }),
      );
      r.setRequestHeader("Authorization", token);
      r.upload.onprogress = (e) =>
        uploadMessage(
          "Upload " + Math.round((100 * e.loaded) / file.size) + "%",
        );
      r.onload = () =>
        r.status === 200
          ? resolve(JSON.parse(r.responseText).hash)
          : reject(Error(r.responseText));
      r.onerror = () => reject(Error("Upload interrupted"));
      r.send(file);
    });
    $("libraryQuery").value = "";
    await loadMedia(hash);

    uploadMessage("Uploaded · " + file.name);
  } catch (e) {
    uploadMessage(e.message);
  } finally {
    URL.revokeObjectURL(url);
    $("mediaFile").disabled = false;
    $("mediaFile").value = "";
  }
};
async function saveMedia(clip) {
  if (
    clip &&
    mediaEdit.engine != null &&
    current()?.playback?.[mediaEdit.engine]?.clips.some(
      (c, i) =>
        i !== mediaEdit.slot &&
        clip.start + clip.length > c.start + 1e-8 &&
        c.start + c.length > clip.start + 1e-8,
    )
  )
    return mediaMessage(
      "Clips overlap. Choose an empty time or shorten this clip.",
    );
  if (await send({ op: "media", ...mediaEdit, clip })) $("mediaDialog").close();
  else
    mediaMessage("Could not save. Check timing or reopen after other edits.");
}
$("mediaDelete").onclick = () => saveMedia(null);
$("mediaForm").onsubmit = (e) => {
  e.preventDefault();
  const f = selectedFile();
  if (!f) return;
  const offset = num("mediaOffset"),
    length = num("mediaLength");
  if (
    length + offset > f.duration + 0.001 ||
    num("mediaIn") + num("mediaOut") > length + 1e-8
  )
    return mediaMessage("Check the source length and fades.");
  saveMedia({
    hash: f.hash,
    name: f.name,
    output: val("mediaOutput").trim(),
    start: num("mediaStart"),
    offset,
    length,
    fade_in: num("mediaIn"),
    fade_out: num("mediaOut"),
    volume: num("mediaVolume") / 100,
    opacity: num("mediaOpacity") / 100,
    audio_only: $("mediaAudio").checked,
  });
};

$("invitePlayback").onsubmit = async (e) => {
  e.preventDefault();
  try {
    await api("playback/link", { invite: val("receiverIP") });
    $("receiverStatus").textContent =
      "Invitation sent. If no computer appears, check that Playback is running and UDP 8734 is reachable.";
  } catch (err) {
    manageError(err);
  }
};
let editingDevice;
function configureReceiver(device) {
  if (!device) return;
  editingDevice = device;
  $("setupTitle").textContent = "Outputs · " + device.name;
  $("deviceLabel").value = device.name;
  $("sharedFeed").value = device.output;
  $("outputGrace").value = device.config.grace;
  $("outputCards").replaceChildren();
  for (const o of device.config.outputs) addDestination(o);
  $("outputError").textContent = device.active
    ? "Stop outputs before editing settings."
    : "";
  for (const field of all(
    "#outputForm input,#outputForm select,#outputForm button:not(#cancelOutputs)",
  ))
    field.disabled = device.active;
  $("playbackSetup").showModal();
}
function addDestination(out) {
  const card = document.createElement("div");
  card.className = "destinationCard";
  card.innerHTML = `<div class="row"><label><input type="checkbox" name="enabled"> Enabled</label><button type="button">Remove output</button></div>
 <div class="outputFields">
 <label>Name<input name="name" maxlength="64" required></label>
 <label>Video destination<select name="mode"><option value="none">Off · audio only</option><option value="window">Windowed</option><option value="fullscreen">Fullscreen</option><option value="camera">Virtual camera</option><option value="omt">OMT</option><option value="srt">SRT caller</option></select></label>
 <label class="target"></label>
 <label>Source<input name="source" list="outputs" maxlength="64" placeholder="Engine track + shared feed"></label>
 <label>Resolution<select name="resolution"><option>854×480</option><option>1280×720</option><option>1920×1080</option></select></label>
 <label>Frame rate<select name="fps">${[24, 25, 30, 50, 60].map((n) => "<option>" + n + "</option>").join("")}</select></label>
 <label>Audio destination<select name="audio"><option value="off">Off</option><option value="default">Default speakers</option></select></label>
 <label>Volume % · 0 mutes<input name="volume" type="number" min="0" max="100" required></label>
 </div><small></small>`;
  const field = (n) => card.querySelector('[name="' + n + '"]');
  for (const k of ["name", "mode", "source", "volume", "fps"])
    field(k).value = out[k];
  field("enabled").checked = out.enabled;
  field("resolution").value = out.width + "×" + out.height;
  const audio = field("audio");
  if (editingDevice.report?.native_audio) {
    audio.add(new Option("PilotAV virtual microphone", "mic"));
    for (const d of editingDevice.report.audio_devices || [])
      audio.add(new Option(d.name, d.id));
  }
  const initialSound = out.audio || (["window", "fullscreen"].includes(out.mode) ? "default" : "off");
  if (![...audio.options].some((o) => o.value === initialSound))
    audio.add(new Option("Unavailable · " + initialSound, initialSound));
  audio.value = initialSound;
  function soundHint() {
    const muted = audio.value === "off",
      mode = field("mode").value,
      name = field("name").value.trim();
    field("volume").parentElement.hidden = muted;
    audio.setCustomValidity(mode === "none" && muted ? "Choose an audio destination for audio-only output." : "");
    const notes = [];
    if (mode === "camera") notes.push("OBS Video Capture Device · PilotAV " + name);
    if (mode === "omt") notes.push("Requires libomt and libvmx.");
    if (mode === "srt") notes.push("Requires FFmpeg with SRT and H.264.");
    if (audio.value === "mic")
      notes.push("OBS → Use custom audio device → PilotAV " + name + " Mic");
    if (!muted && +field("volume").value === 0) notes.push("Muted at 0%.");
    card.querySelector("small").textContent = notes.join(" · ");
  }
  audio.onchange = field("name").oninput = field("volume").oninput = soundHint;
  function target(value) {
    const mode = field("mode").value,
      display = ["window", "fullscreen"].includes(mode),
      label = card.querySelector(".target");
    const input = document.createElement(display ? "select" : "input");
    input.name = "destination";
    label.hidden = ["camera", "none"].includes(mode);
    field("resolution").parentElement.hidden = field("fps").parentElement.hidden = mode === "none";
    if (display) {
      input.add(new Option("Primary display", ""));
      for (const [i, s] of (editingDevice.report?.screens || []).entries())
        input.add(
          new Option(
            "Display " + (i + 1) + " · " + s.w + "×" + s.h + " · " + s.id,
            s.id,
          ),
        );
      if (value && ![...input.options].some((o) => o.value === value))
        input.add(new Option("Unavailable · " + value, value));
    } else {
      input.placeholder = mode === "srt" ? "IP:port" : "Source name";
      input.required = !label.hidden;
      input.maxLength = 128;
    }
    input.value = value;
    label.replaceChildren(
      display ? "Display" : mode === "srt" ? "Listener address" : "OMT name",
      input,
    );
    soundHint();
  }
  target(out.destination);
  field("mode").onchange = () => target("");
  card.querySelector("button").onclick = () => card.remove();
  $("outputCards").append(card);
}
$("addOutput").onclick = () => {
  const n = $("outputCards").children.length;
  if (n >= 8)
    return ($("outputError").textContent =
      "Up to eight destinations per computer.");
  addDestination({
    name: "Output " + (n + 1),
    audio: "off",
    mode: "window",
    width: 1280,
    height: 720,
    fps: 30,
    destination: "",
    source: "",
    volume: 100,
    enabled: true,
  });
};
$("cancelOutputs").onclick = () => $("playbackSetup").close();
$("outputForm").onsubmit = async (e) => {
  e.preventDefault();
  const outputs = all(".destinationCard").map((card) => {
    const field = (n) => card.querySelector('[name="' + n + '"]'),
      v = (n) => field(n).value.trim();
    const [width, height] = v("resolution").split("×").map(Number);
    return {
      name: v("name"),
      mode: v("mode"),
      destination: v("destination"),
      audio: v("audio"),
      source: v("source"),
      width,
      height,
      fps: +v("fps"),
      volume: +v("volume"),
      enabled: field("enabled").checked,
    };
  });
  try {
    await api("playback/link", {
      handle: editingDevice.handle,
      name: val("deviceLabel"),
      output: val("sharedFeed"),
      config: { grace: num("outputGrace"), outputs },
    });
    $("playbackSetup").close();
    $("receiverStatus").textContent =
      "Settings saved. Choose Start to send output.";
    await refreshReceivers();
  } catch (err) {
    $("outputError").textContent = err.message;
  }
};
