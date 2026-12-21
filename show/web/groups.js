"use strict";
function groupDisplayName(show, id) {
  return (
    show.patch.group_names?.[id] ||
    show.magic
      ?.flatMap((s) => s.items)
      .find((o) => o.kind === "group" && o.id === Number(id) && o.label)
      ?.label ||
    ""
  );
}
function groupTrackLabel(target) {
  const match = /^group\s+(\d+)$/i.exec(target.trim());
  const name = match && groupDisplayName(state.show, Number(match[1]));
  return name ? target + " · " + name : target;
}
function createGroupEditor() {
  let draft,
    showName,
    saving = false;
  const number = $("groupNumber"),
    name = $("groupName"),
    message = $("groupMessage");
  const patch = () => state.show.patch;
  const operator = () => state.user === "operator";
  const signature = (id) =>
    JSON.stringify([patch().groups[id], patch().group_names?.[id]]);
  const changed = () => draft.dirty;
  function load(id, seed = []) {
    showName = state.name;
    const adding = id == null;
    let next = 1;
    while (patch().groups[next]) next++;
    draft = {
      id: adding ? null : Number(id),
      members: adding ? seed.slice() : patch().groups[id].slice(),
      base: adding ? null : signature(id),
      dirty: adding && seed.length > 0,
    };
    number.value = adding ? next : id;
    name.value = adding ? "" : groupDisplayName(state.show, id);
    $("groupSearch").value = "";
    $("groupMembers").scrollTop = 0;
    message.textContent = "";
    render();
  }
  function occupied() {
    return (
      number.valueAsNumber !== draft.id &&
      !!patch().groups[number.valueAsNumber]
    );
  }
  function conflict() {
    return (
      occupied() || (draft.id != null && draft.base !== signature(draft.id))
    );
  }
  function controls() {
    const edit = operator() && !saving;
    const invalid =
      !number.value ||
      !number.validity.valid ||
      conflict() ||
      draft.members.some((id) => !patch().fixtures[id]);
    number.disabled = !edit;
    name.disabled = !edit;
    $("groupSave").disabled =
      !edit ||
      invalid ||
      !draft.members.length ||
      (!changed() && draft.id != null);
    $("groupNew").disabled = !edit;
    $("groupReset").disabled =
      saving || (!changed() && !conflict() && draft.id != null);
    $("groupSelect").disabled =
      !draft.members.length ||
      draft.members.some((id) => !patch().fixtures[id]);
    $("groupAddSelection").disabled =
      !edit || !selection.some((id) => !draft.members.includes(id));
    $("groupAddSelection").textContent = selection.length
      ? "Add selection (" + selection.length + ")"
      : "Add selection";
    message.className = invalid ? "err" : "";
    message.textContent = conflict()
      ? occupied()
        ? "Group number already in use"
        : "Group changed elsewhere. Revert to reload."
      : invalid
        ? "Check the group number and fixture list."
        : saving
          ? "Saving…"
          : changed()
            ? draft.id != null && draft.id !== number.valueAsNumber
              ? "Renumber G" +
                draft.id +
                " → G" +
                number.value +
                " and update links"
              : "Unsaved changes"
            : draft.id == null
              ? "Choose fixtures to create a group"
              : "";
  }
  function library() {
    const q = val("groupFilter").toLowerCase(),
      entries = Object.entries(patch().groups);
    $("groupCount").textContent = "Groups · " + entries.length;
    $("groupList").innerHTML =
      entries
        .map(([id, m]) => {
          const text = groupDisplayName(state.show, id) || "Group " + id;
          if (!("group " + id + " " + text).toLowerCase().includes(q))
            return "";
          return (
            '<button data-gid="' +
            id +
            '" aria-pressed="' +
            (draft.id === Number(id)) +
            '"><b>G' +
            id +
            "</b><span>" +
            esc(text) +
            "</span><small>" +
            m.length +
            "</small></button>"
          );
        })
        .join("") || "<small>No groups found</small>";
  }
  function fixture(id) {
    const f = patch().fixtures[id];
    if (!f) return "<span>Missing channel " + id + "</span>";
    const model = f.model || f.profile;
    return (
      "<b>" +
      id +
      "</b><span>" +
      esc(f.label || model) +
      "<small>" +
      esc(
        (f.label ? model + " · " : "") +
          (f.universe ? f.universe + " / " + f.address : "Unpatched"),
      ) +
      "</small></span>"
    );
  }
  function matches() {
    const q = val("groupSearch").toLowerCase();
    return Object.entries(patch().fixtures)
      .filter(([id, f]) =>
        [id, f.label, f.model, f.profile, f.universe + "/" + f.address]
          .join(" ")
          .toLowerCase()
          .includes(q),
      )
      .map(([id]) => Number(id));
  }
  function pool() {
    const ids = matches(),
      inGroup = new Set(draft.members);
    $("groupMatches").textContent = ids.length + " fixtures";
    $("groupAddAll").disabled =
      !operator() || saving || ids.every((id) => inGroup.has(id));
    $("groupPool").innerHTML =
      ids
        .map(
          (id) =>
            '<button data-channel="' +
            id +
            '" aria-pressed="' +
            inGroup.has(id) +
            '" ' +
            (!operator() || saving ? "disabled" : "") +
            ">" +
            fixture(id) +
            (inGroup.has(id) ? "✓" : icon("plus")) +
            "</button>",
        )
        .join("") || "<small>No matches</small>";
  }
  function render() {
    controls();
    library();
    pool();
    $("memberCount").textContent = "Members · " + draft.members.length;
    $("groupMembers").innerHTML =
      draft.members
        .map((id, i) => {
          const action = (op, title, mark, disabled = false) =>
            '<button data-op="' +
            op +
            '" title="' +
            title +
            " channel " +
            id +
            '" ' +
            (!operator() || saving || disabled ? "disabled" : "") +
            ">" +
            mark +
            "</button>";
          return (
            '<div data-member="' +
            id +
            '"><small>' +
            (i + 1) +
            "</small>" +
            fixture(id) +
            action("up", "Move up", "↑", i === 0) +
            action("down", "Move down", "↓", i === draft.members.length - 1) +
            action("remove", "Remove", icon("close")) +
            "</div>"
          );
        })
        .join("") ||
      "<p>Click fixtures to add them in order, or add your current selection.</p>";
  }
  function modify(members) {
    if (!operator() || saving) return;
    draft.members = [...new Set(members)];
    draft.dirty = true;
    render();
  }
  async function choose(id) {
    if (saving || (id != null && draft.id === id)) return;
    if (changed() && !(await ask("Discard unsaved group edits?"))) return;
    load(id, id == null ? selection : []);
  }
  $("groupList").onclick = (e) => {
    const item = e.target.closest("[data-gid]");
    if (item) choose(+item.dataset.gid);
  };
  $("groupNew").onclick = () => choose(null);
  $("groupReset").onclick = () =>
    load(
      draft.id != null && patch().groups[draft.id]
        ? draft.id
        : Object.keys(patch().groups)[0],
    );
  $("groupFilter").oninput = library;
  $("groupSearch").oninput = pool;
  name.oninput = number.oninput = () => {
    draft.dirty = true;
    controls();
  };
  $("groupAddAll").onclick = () => modify([...draft.members, ...matches()]);
  $("groupAddSelection").onclick = () =>
    modify([...draft.members, ...selection]);
  $("groupPool").onclick = (e) => {
    const button = e.target.closest("[data-channel]");
    if (!button) return;
    const id = +button.dataset.channel;
    modify(
      draft.members.includes(id)
        ? draft.members.filter((n) => n !== id)
        : [...draft.members, id],
    );
  };
  $("groupMembers").onclick = (e) => {
    const b = e.target.closest("[data-op]");
    if (!b) return;
    const id = +b.closest("[data-member]").dataset.member,
      list = draft.members.slice(),
      i = list.indexOf(id);
    list.splice(i, 1);
    if (b.dataset.op !== "remove")
      list.splice(i + (b.dataset.op === "up" ? -1 : 1), 0, id);
    modify(list);
    $("groupMembers")
      .querySelector('[data-member="' + id + '"]')
      ?.scrollIntoView({ block: "nearest" });
  };
  $("groupSelect").onclick = () => {
    selection = draft.members.slice();
    populateCommand(selection);
    pickedFixtures();
  };
  $("groupSave").onclick = async () => {
    const id = number.valueAsNumber,
      create = draft.id == null;
    if (saving || conflict() || !draft.members.length) return;
    const rev = state.rev;
    if (
      !create &&
      state.playing.some(Boolean) &&
      !(await ask(
        "Updating group membership can change active timeline output. Save Group " +
          id +
          "?",
      ))
    )
      return;
    saving = true;
    render();
    const ok = await send({
      op: "group",
      id,
      create,
      previous: create ? undefined : draft.id,
      name: name.value.trim(),
      members: draft.members.join(" + "),
      rev,
    });
    saving = false;
    if (ok && patch().groups[id]) {
      $("groupFilter").value = "";
      load(id);
      $("groupList")
        .querySelector('[data-gid="' + id + '"]')
        ?.scrollIntoView({ block: "nearest" });
      message.textContent = "Group " + id + " saved";
    } else {
      render();
      message.textContent = $("feedback").textContent || "Could not save group";
    }
  };
  return {
    draw(refresh) {
      if (!draft || showName !== state.name)
        load(Object.keys(patch().groups)[0]);
      else if (refresh && !saving) {
        if (!draft.dirty && draft.id != null && conflict())
          load(
            patch().groups[draft.id]
              ? draft.id
              : Object.keys(patch().groups)[0],
          );
        else render();
      }
    },
  };
}
