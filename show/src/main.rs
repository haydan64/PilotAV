mod gdtf;
mod ion;
mod live;
mod media;
mod network;
mod obs;
mod storage;
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Html,
    routing::{get, post},
};
use network::{Destination, Network};
use pilotav_lighting::{automation::*, output::*, *};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    net::UdpSocket,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

fn new_show() -> Show {
    Show {
        lighting: LightingSettings {
            priority: Some(100),
            ..Default::default()
        },
        ..Default::default()
    }
}
fn setting(k: &str, d: &str) -> String {
    env::var(format!("PILOTAV_{k}")).unwrap_or_else(|_| d.into())
}
fn random_bytes() -> [u8; 16] {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("OS randomness");
    bytes
}
fn token() -> String {
    format!("{:032x}", u128::from_be_bytes(random_bytes()))
}
const PERIOD: Duration = Duration::from_millis(25);
#[derive(Clone)]
struct ActiveLocate {
    started: Instant,
    id: u32,
    levels: Values,
}
struct Frame {
    values: Look,
    owners: Owners,
    dmx: Frames,
}
#[derive(Default, Clone, serde::Serialize)]
struct Timing {
    ticks: u64,
    late: u64,
    longest_ms: f64,
    max_lateness_ms: f64,
    missed_periods: u64,
    missed_in_work: u64,
    max_wake_ms: f64,
    max_work_ms: f64,
    output_ticks: u64,
    eval_ms: f64,
    send_ms: f64,
    max_eval_ms: f64,
    max_send_ms: f64,
    slow_eval: u64,
    slow_send: u64,
    interval_ms: f64,
}
impl Timing {
    fn arrival(&mut self, late: Duration, overrun: Duration) -> u64 {
        let missed = (late.as_nanos() / PERIOD.as_nanos()) as u64;
        self.missed_periods += missed;
        self.missed_in_work += (overrun.as_nanos() / PERIOD.as_nanos()) as u64;
        self.max_lateness_ms = self.max_lateness_ms.max(late.as_secs_f64() * 1000.);
        self.max_wake_ms = self
            .max_wake_ms
            .max(late.saturating_sub(overrun).as_secs_f64() * 1000.);
        missed
    }
    fn output(&mut self, eval: Duration, send: Duration) {
        self.output_ticks += 1;
        self.slow_eval += u64::from(eval >= PERIOD);
        self.slow_send += u64::from(send >= PERIOD);
        let (eval, send) = (eval.as_secs_f64() * 1000., send.as_secs_f64() * 1000.);
        self.eval_ms += eval;
        self.send_ms += send;
        self.max_eval_ms = self.max_eval_ms.max(eval);
        self.max_send_ms = self.max_send_ms.max(send);
    }
}
#[test]
fn overrun_does_not_double_count_late_wake() {
    let mut timing = Timing::default();
    assert_eq!(timing.arrival(PERIOD * 3, PERIOD * 2), 3);
    assert_eq!(timing.arrival(PERIOD, Duration::ZERO), 1);
    assert_eq!((timing.missed_periods, timing.missed_in_work), (4, 2));
    assert_eq!(timing.max_wake_ms, 25.);
    timing.output(PERIOD, Duration::from_millis(1));
    assert_eq!((timing.slow_eval, timing.slow_send), (1, 0));
}
impl Desk {
    // Programming is immutable between revisions. Position and cue elapsed
    // times advance independently and must be sampled under the same lock.
    fn programming(&mut self) -> Arc<Show> {
        if let Some((rev, show)) = &self.revision_snapshot
            && *rev == self.rev
        {
            return show.clone();
        }
        let show = Arc::new(self.show.clone());
        self.revision_snapshot = Some((self.rev, show.clone()));
        show
    }
    fn save_snapshot(&mut self) -> impl FnOnce() -> Show + use<> {
        let show = self.programming();
        let times: Vec<_> = self
            .show
            .timelines
            .iter()
            .map(|t| (t.position, t.playing, t.resting))
            .collect();
        let elapsed: Vec<_> = self.show.calls.iter().map(|c| c.elapsed).collect();
        move || {
            let mut copy = (*show).clone();
            for (t, (position, playing, resting)) in copy.timelines.iter_mut().zip(times) {
                t.position = position;
                t.playing = playing;
                t.resting = resting;
            }
            for (c, time) in copy.calls.iter_mut().zip(elapsed) {
                c.elapsed = time
            }
            storage::snapshot(copy)
        }
    }
    fn frame(&mut self) -> Arc<Frame> {
        self.cache
            .get_or_insert_with(|| {
                self.generation += 1;
                let (mut values, mut owners) =
                    self.show.evaluate_with_preview(self.preview.as_deref());
                // Overlay only the output frame. Recording and saving still use the show.
                if let Some(locate) = &self.locate {
                    let v = values.get_mut(&locate.id).expect("patched fixture");
                    let labels = owners.entry(locate.id).or_default();
                    for (name, level) in &locate.levels {
                        v.insert(name.clone(), *level);
                        labels.insert(name.clone(), "Locate".into());
                    }
                }
                let dmx = self.show.patch.render(&values);
                Arc::new(Frame {
                    values,
                    owners,
                    dmx,
                })
            })
            .clone()
    }
    fn tick(&mut self, elapsed: Duration, dt: Duration) {
        self.timing.ticks += 1;
        self.timing.interval_ms = dt.as_secs_f64() * 1000.;
        self.timing.longest_ms = self.timing.longest_ms.max(self.timing.interval_ms);
        if dt >= PERIOD * 2 {
            self.timing.late += 1;
        }
        // Pulse only intensity. Keep mechanical shutters open throughout Locate.
        if let Some(locate) = &mut self.locate {
            let bright = locate.started.elapsed().as_millis() % 1000 < 500;
            let intensity = locate
                .levels
                .get_mut("intensity")
                .expect("Locate intensity");
            if (*intensity > 0.) != bright {
                *intensity = if bright { 100. } else { 0. };
                self.cache = None;
            }
        }
        if self.show.advancing() {
            self.show.tick_with_outputs(
                elapsed.as_secs_f64(),
                self.obs
                    .iter()
                    .filter_map(|link| link.timeline.as_deref().map(|name| (name, link.duration))),
            );
            self.cache = None;
        }
    }
}
struct Desk {
    at: Instant,
    epoch: u64,
    jump: u64,
    generation: u64,
    cache: Option<Arc<Frame>>,
    revision_snapshot: Option<(u64, Arc<Show>)>,
    locate: Option<ActiveLocate>,
    preview: Option<String>,
    timing: Timing,
    show: Show,
    name: String,
    rev: u64,
    recovery: bool,
    shutting_down: bool,
    sandbox: bool,
    armed: bool,
    release_id: u64,
    obs: Vec<obs::SyncState>,
    status: String,
    frames: u64,
    last: String,
    undo: Vec<Vec<Timeline>>,
    redo: Vec<Vec<Timeline>>,
}
struct App {
    devices: Vec<obs::Device>,
    live: live::Bus,
    media: media::Library,
    desk: Mutex<Desk>,
    sessions: Mutex<HashMap<String, (String, Instant)>>,
    users: HashMap<String, String>,
    directory: PathBuf,
    backup: PathBuf,
    files: Mutex<()>,
    checkpoint: Mutex<obs::Checkpoint>,
    network: Network,
}
type Shared = Arc<App>;
type Api = std::result::Result<Json<Value>, (StatusCode, String)>;
fn bad(e: String) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e)
}
fn denied() -> (StatusCode, String) {
    (StatusCode::UNAUTHORIZED, "Sign in required".into())
}
fn authorize(a: &App, h: &HeaderMap) -> std::result::Result<String, (StatusCode, String)> {
    let key = h
        .get("authorization")
        .and_then(|x| x.to_str().ok())
        .ok_or_else(denied)?;
    let mut sessions = a.sessions.lock().unwrap();
    let (user, at) = sessions.get_mut(key).ok_or_else(denied)?;
    if at.elapsed() > Duration::from_secs(8 * 3600) {
        return Err(denied());
    }
    *at = Instant::now();
    Ok(user.clone())
}
async fn login(State(a): State<Shared>, Json(v): Json<Value>) -> Api {
    let name = v["user"].as_str().unwrap_or("");
    let Some(pass) = a.users.get(name) else {
        return Err(denied());
    };
    if v["password"].as_str() != Some(pass) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        return Err(denied());
    }
    let k = token();
    let mut sessions = a.sessions.lock().unwrap();
    sessions.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(28800));
    sessions.insert(k.clone(), (name.into(), Instant::now()));
    Ok(Json(json!({"token":k})))
}
async fn files(State(a): State<Shared>, h: HeaderMap) -> Api {
    if authorize(&a, &h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operators only".into()));
    }
    tokio::task::spawn_blocking(move || {
        let _lock = a.files.lock().unwrap();
        let mut library = vec![];
        for (source, dir) in [
            ("show", a.directory.clone()),
            ("autosave", a.directory.join("autosave")),
            ("backup", a.backup.clone()),
        ] {
            for (name, modified) in storage::list(&dir).map_err(bad)? {
                let versions = if source == "show" {
                    storage::versions(&storage::path(&dir, &name).map_err(bad)?).ok()
                } else {
                    Some(vec![])
                };
                library.push(
                    json!({"name":name,"source":source,"modified":modified,"versions":versions}),
                );
            }
        }
        Ok(Json(json!(library)))
    })
    .await
    .unwrap()
}
async fn state(State(a): State<Shared>, h: HeaderMap) -> axum::response::Response {
    use axum::response::IntoResponse;
    static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let Ok(permit) = READERS.try_acquire() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Too many concurrent state reads",
        )
            .into_response();
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_state(a, h).into_response()
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
fn read_state(a: Shared, h: HeaderMap) -> Api {
    let user = authorize(&a, &h)?;
    let known = |name: &str| {
        h.get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
    };
    let mut d = a.desk.lock().unwrap();
    d.sync_live(&a.live);
    let frame = d.frame();
    let full = known("x-show-revision") != Some(d.rev);
    let include_frame = full || known("x-frame-generation") != Some(d.generation);
    let show = full.then(|| d.programming());
    let playing: Vec<_> = d.show.timelines.iter().map(|t| t.playing).collect();
    let positions: Vec<_> = d.show.timelines.iter().map(|t| t.position).collect();
    let calls: Vec<_> = d.show.calls.iter().map(|c| (&c.sheet, c.number)).collect();
    let targets: std::collections::BTreeMap<_, _> = frame
        .dmx
        .keys()
        .map(|&u| (u, a.network.dest.address(u)))
        .collect();

    let mut data = json!({
        "obs":d.obs[0],"obsDevices":d.obs.iter().zip(&a.devices).map(|(link, device)| json!({
            "name":device.name,"timeline":link.timeline,"duration":link.duration,"status":link.status
        })).collect::<Vec<_>>(),"user":user, "name":d.name, "rev":d.rev, "recovery":d.recovery,"sandbox":d.sandbox,"armed":d.armed, "status":d.status,
        "locating":d.locate.as_ref().map(|f|f.id),
        "undoCount":d.undo.len(),"redoCount":d.redo.len(),
        "preview":d.preview,
        "frames":d.frames, "last":d.last, "generation":d.generation, "timing":d.timing,
        "transport":d.show.timelines.iter().map(Timeline::state).collect::<Vec<_>>(),"playing":playing, "positions":positions, "calls":calls,
        "destination":a.network.dest.label(), "interface":a.network.interface,
        "subnet":a.network.subnet, "webBind":a.network.bind, "targets":targets,
        "protocol":if a.network.art{"Art-Net"}else{"sACN"}, "priority":d.show.lighting.priority.unwrap_or(a.network.priority), "lighting":d.show.lighting
    });
    // Serialize the large payloads outside the playback lock.
    drop(d);
    let (active, pending) = a.media.output_counts();
    data["playbackActive"] = json!(active);
    data["pendingStops"] = json!(pending);
    if let Some(show) = show {
        // Resolve group and range targets once per revision, including empty tracks.
        let params: Vec<Vec<_>> = show
            .timelines
            .iter()
            .map(|timeline| {
                timeline
                    .tracks
                    .iter()
                    .map(|track| {
                        show.patch
                            .select(&track.target, &[])
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|id| show.base.get(&id))
                            .flat_map(|values| values.keys())
                            .collect::<std::collections::BTreeSet<_>>()
                    })
                    .collect()
            })
            .collect();
        data["locateProfiles"] = json!(
            show.patch
                .fixtures
                .iter()
                .filter_map(|(id, f)| f.locate().map(|profile| (id, profile)))
                .collect::<std::collections::BTreeMap<_, _>>()
        );
        data["trackParams"] = json!(params);
        data["mainIndex"] = json!(show.main_index());
        data["show"] = json!(&*show);
        for (index, position) in positions.into_iter().enumerate() {
            data["show"]["timelines"][index]["position"] = json!(position);
        }
    }
    if include_frame {
        data["values"] = json!(frame.values);
        data["owners"] = json!(frame.owners);
        data["dmx"] = json!(frame.dmx);
    }
    Ok(Json(data))
}
#[derive(Deserialize)]
struct Request {
    rev: u64,
    #[serde(default)]
    selection: Vec<u32>,
    #[serde(default)]
    sheet: String,
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
enum TrackEdit {
    Delete,
    Duplicate,
    Clear,
    MoveUp,
    MoveDown,
    MoveTo { to: usize },
    Retarget { target: String },
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Action {
    Sandbox {
        enable: bool,
    },
    EffectLibrary {
        id: u32,
        preset: Option<EffectPreset>,
        create: bool,
    },
    MagicColor {
        index: usize,
        item: usize,
    },
    Magic {
        index: Option<usize>,
        layout: Option<magic::Sheet>,
    },
    LabelFixtures {
        ids: Vec<u32>,
        label: String,
    },
    EditPatch {
        edit: patch_edit::PatchEdit,
    },
    Patch {
        first: u32,
        count: u16,
        fixture: Fixture,
        definition: Option<definition::Definition>,
        mode: Option<String>,
    },
    Group {
        id: u32,
        members: String,
        name: Option<String>,
        create: Option<bool>,
        previous: Option<u32>,
    },
    Lighting {
        #[serde(deserialize_with = "parse_lighting")]
        settings: LightingSettings,
    },
    Map {
        logical: u16,
        output: u16,
    },
    Parameter {
        name: String,
        value: f64,
    },
    Command {
        line: String,
    },
    Record {
        number: u32,
        name: String,
        delay: f64,
        fade: f64,
    },
    Blind {
        number: u32,
        id: u32,
        values: Values,
    },
    Exclude {
        number: u32,
        id: u32,
    },
    RemovePlayback {
        index: usize,
        engine: usize,
    },
    Media {
        engine: Option<usize>,
        index: usize,
        slot: Option<usize>,
        clip: Option<MediaClip>,
    },
    Timeline {
        name: String,
    },
    EditTrack {
        index: usize,
        track: usize,
        edit: TrackEdit,
    },
    Tracks {
        index: usize,
        #[serde(default)]
        playback: Vec<PlaybackTrack>,
        targets: Vec<String>,
        before: Option<usize>,
        obs: bool,
    },
    Track {
        index: usize,
        target: String,
    },
    BlindKeys {
        index: usize,
        track: usize,
        clip: usize,
        keys: std::collections::BTreeMap<String, Vec<Key>>,
    },
    ClipBatch {
        index: usize,
        remove: Vec<(usize, usize)>,
        insert: Vec<(usize, Clip)>,
    },
    Clip {
        index: usize,
        track: usize,
        remove: Option<usize>,
        source: Option<usize>,
        clip: Option<Clip>,
    },
    Preview {
        index: Option<usize>,
    },
    Markers {
        index: usize,
        markers: Vec<Marker>,
    },
    Brush {
        index: usize,
        track: usize,
        clip: automation::Clip,
        spread: f64,
        reverse: bool,
    },
    ObsTrack {
        index: usize,
        track: Option<automation::ObsTrack>,
    },
    Obs {
        #[serde(default)]
        device: usize,
        index: Option<usize>,
    },
    Transport {
        index: usize,
        mode: String,
        #[serde(alias = "cue")]
        position: Option<f64>,
    },
    ClockRate {
        rate: FrameRate,
    },
    Timecode {
        index: usize,
        frame: u64,
    },
    MainClock {
        index: usize,
    },
    Embed {
        index: usize,
        child: usize,
        start: f64,
        length: f64,
    },
    Raise {
        index: usize,
    },
    Undo,
    Redo,
    Locate {
        id: u32,
        enable: bool,
        open: Option<u8>,
    },
    StopLighting,
    Arm {
        enable: bool,
    },
    Save {
        name: String,
    },
    Open {
        name: String,
        backup: bool,
        #[serde(default)]
        autosave: bool,
        version: Option<u64>,
    },
    New {
        name: String,
    },
    Logout,
}
// Internally tagged enums buffer map keys as strings. Let JSON decode numeric universes.
fn parse_lighting<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<LightingSettings, D::Error> {
    serde_json::from_value(Value::deserialize(d)?).map_err(serde::de::Error::custom)
}
fn edit(s: &mut Show, r: &Request) -> Result<Vec<u32>> {
    use Action::*;
    let ids = &r.selection;
    if ids.iter().any(|id| !s.patch.fixtures.contains_key(id)) {
        return Err("Selection changed".into());
    }
    match &r.action {
        EffectLibrary { id, preset, create } => {
            if s.effect_presets.contains_key(id) == *create {
                return Err("Effect number changed or already in use".into());
            }
            if let Some(effect) = preset {
                s.effect_presets.insert(*id, effect.clone());
            } else {
                s.effect_presets.remove(id);
            }
        }
        MagicColor { index, item } => {
            let Some(magic::Control::ColorPalette { levels, .. }) = s
                .magic
                .get(*index)
                .and_then(|sheet| sheet.items.get(*item))
                .map(|i| &i.control)
            else {
                return Err("Palette missing".into());
            };
            let changes: Look = ids
                .iter()
                .filter_map(|id| levels.get(id).map(|p| (*id, p.clone())))
                .collect();
            if changes.is_empty() {
                return Err("Select channels covered by this color palette".into());
            }
            s.apply_manual(changes)?;
        }
        Magic { index, layout } => match (index, layout) {
            (None, Some(sheet)) => s.magic.push(sheet.clone()),
            (Some(i), Some(sheet)) if *i < s.magic.len() => s.magic[*i] = sheet.clone(),
            (Some(i), None) if *i < s.magic.len() => {
                s.magic.remove(*i);
            }
            _ => return Err("Magic sheet missing".into()),
        },
        EditPatch { edit } => return s.edit_patch(ids, edit),
        Patch {
            first,
            count,
            fixture,
            definition,
            mode,
        } => {
            let (fixture, initial) = match (definition, mode) {
                (Some(profile), Some(name)) => profile.compile(name, fixture.clone())?,
                (None, None) => (fixture.clone(), fixture.home()?),
                _ => return Err("Choose a fixture definition and mode together".into()),
            };
            if let (Some(profile), Some(mode)) = (definition, mode) {
                let entry = definition::Imported {
                    mode: mode.clone(),
                    definition: profile.clone(),
                };
                if s.patch
                    .definitions
                    .get(&fixture.model)
                    .is_some_and(|old| old != &entry)
                {
                    return Err("Definition changed. Use a distinct model or mode name".into());
                }
                s.patch.definitions.insert(fixture.model.clone(), entry);
            }
            s.patch.add(*first, *count, fixture)?;
            for i in 0..*count {
                s.base.insert(first + u32::from(i), initial.clone());
            }
        }
        Group {
            id,
            members,
            name,
            create,
            previous,
        } => {
            if *id == 0 {
                return Err("Group numbers start at 1".into());
            }
            if previous.is_some() && *create != Some(false) {
                return Err("Only existing groups can be renumbered".into());
            }
            if let Some(new) = create
                && *new == s.patch.groups.contains_key(previous.as_ref().unwrap_or(id))
            {
                return Err(if *new {
                    "Group number already in use"
                } else {
                    "Group no longer exists"
                }
                .into());
            }
            let ordered = s.patch.select(members, ids)?;
            if let Some(old) = previous
                && old != id
            {
                s.renumber_group(*old, *id)?;
            }
            s.patch.groups.insert(*id, ordered);
            if let Some(name) = name {
                if name.trim().is_empty() {
                    s.patch.group_names.remove(id);
                } else {
                    s.patch.group_names.insert(*id, name.trim().to_owned());
                }
            }
        }
        Lighting { settings } => s.lighting = settings.clone(),
        Map { logical, output } => {
            if !(1..=63999).contains(logical) || !(1..=63999).contains(output) {
                return Err("Invalid universe".into());
            }
            s.patch.routes.insert(*logical, *output);
        }
        Parameter { name, value } => {
            if !(0.0..=100.).contains(value) {
                return Err("Use a percentage from 0 to 100".into());
            }
            let changes: Look = ids
                .iter()
                .filter(|id| s.base[id].contains_key(name))
                .map(|id| (*id, Values::from([(name.clone(), *value)])))
                .collect();
            if changes.is_empty() {
                return Err("Choose fixtures that support this parameter".into());
            }
            s.apply_manual(changes)?;
        }
        Command { line } => return s.command(line, ids, &r.sheet),
        Record {
            number,
            name,
            delay,
            fade,
        } => s.record(&r.sheet, *number, ids, name.clone(), *delay, *fade)?,
        Blind { number, id, values } => {
            let cue = s
                .sheets
                .get_mut(&r.sheet)
                .and_then(|v| v.get_mut(number))
                .ok_or("Cue missing")?;
            let params = cue.look.get_mut(id).ok_or("Fixture missing from cue")?;
            if params.keys().ne(values.keys()) {
                return Err("Check parameters".into());
            }
            *params = values.clone();
        }
        Exclude { number, id } => {
            s.sheets
                .get_mut(&r.sheet)
                .and_then(|v| v.get_mut(number))
                .ok_or("Cue missing")?
                .look
                .remove(id);
        }
        ClockRate { rate } => {
            if s.timelines.iter().any(|t| t.playing) {
                return Err("Pause all timelines before changing timecode rate".into());
            }
            s.frame_rate = *rate;
        }
        Timecode { index, frame } => {
            if Some(*index) != s.main_index() {
                return Err("Only the main timeline accepts show timecode".into());
            }
            s.timelines[*index].position = s.frame_rate.seconds(*frame);
        }
        MainClock { index } => {
            if *index >= s.timelines.len() {
                return Err("Missing timeline".into());
            }
            for (i, t) in s.timelines.iter_mut().enumerate() {
                t.master = i == *index
            }
        }
        Embed {
            index,
            child,
            start,
            length,
        } => {
            let nested = s.timelines.get(*child).ok_or("Missing child")?;
            let target = format!("@{}", nested.name);
            let with_obs = nested.obs_track.is_some();
            let t = s.timelines.get_mut(*index).ok_or("Missing parent")?;
            if with_obs && t.obs_track.is_none() {
                t.obs_track = Some(automation::ObsTrack {
                    start: 0.,
                    clips: vec![],
                })
            }
            t.tracks.push(automation::Track {
                target,
                clips: vec![automation::Clip {
                    start: *start,
                    length: *length,
                    ..Default::default()
                }],
            });
        }
        RemovePlayback { index, engine } => {
            let tracks = &mut s
                .timelines
                .get_mut(*index)
                .ok_or("Timeline missing")?
                .playback;
            if *engine >= tracks.len() {
                return Err("Playback track missing".into());
            }
            tracks.remove(*engine);
        }
        Media {
            index,
            slot,
            clip,
            engine,
        } => {
            let t = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            let clips = if let Some(i) = engine {
                &mut t
                    .playback
                    .get_mut(*i)
                    .ok_or("Playback track missing")?
                    .clips
            } else {
                &mut t.media
            };
            match (slot, clip) {
                (Some(i), _) if *i >= clips.len() => return Err("Media clip missing".into()),
                (Some(i), Some(c)) => clips[*i] = c.clone(),
                (Some(i), None) => {
                    clips.remove(*i);
                }
                (None, Some(c)) => clips.push(c.clone()),
                _ => return Err("Select media".into()),
            }
            if engine.is_some() {
                clips.sort_by(|a, b| a.start.total_cmp(&b.start));
            }
        }
        Timeline { name } => s.timelines.push(automation::Timeline {
            master: s.timelines.is_empty(),
            name: name.clone(),
            ..Default::default()
        }),
        Raise { index } => {
            if *index >= s.timelines.len() {
                return Err("Unknown timeline".into());
            }
            if let Some(main) = s.main_index() {
                s.timelines[main].master = true;
            }
            let t = s.timelines.remove(*index);
            s.timelines.insert(0, t);
        }
        Brush {
            index,
            track,
            clip,
            spread,
            reverse,
        } => {
            let t = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            let tr = t.tracks.get_mut(*track).ok_or("Track missing")?;
            if tr.target.starts_with('@')
                || clip.length <= 0.
                || clip.start < 0.
                || clip.offset != 0.
                || (clip.keys.is_empty() && clip.effects.is_empty())
                || !(0.0..=1000.).contains(spread)
            {
                return Err("Choose a valid lighting brush range".into());
            }
            let mut part = clip.clone();
            // Older consoles send spread as seconds per cycle.
            if *spread > 0. {
                for fx in &mut part.effects {
                    fx.spread = (spread * fx.frequency * 360.).min(360.);
                    fx.order = if *reverse {
                        EffectOrder::Reverse
                    } else {
                        EffectOrder::Forward
                    };
                }
            }
            tr.paint(part);
        }
        ObsTrack { index, track } => {
            let t = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            t.obs_track = track.clone();
        }
        EditTrack { index, track, edit } => {
            let tracks = &mut s
                .timelines
                .get_mut(*index)
                .ok_or("Timeline missing")?
                .tracks;
            let i = *track;
            if i >= tracks.len() {
                return Err("Track missing".into());
            }
            match edit {
                TrackEdit::Delete => {
                    tracks.remove(i);
                }
                TrackEdit::Duplicate => tracks.insert(i + 1, tracks[i].clone()),
                TrackEdit::Clear => tracks[i].clips.clear(),
                TrackEdit::MoveUp if i > 0 => tracks.swap(i, i - 1),
                TrackEdit::MoveDown if i + 1 < tracks.len() => tracks.swap(i, i + 1),
                TrackEdit::MoveTo { to } if *to < tracks.len() => {
                    let track = tracks.remove(i);
                    tracks.insert(*to, track);
                }
                TrackEdit::Retarget { target } => {
                    if target.trim().is_empty()
                        || (!target.starts_with('@') && s.patch.select(target, &[])?.is_empty())
                    {
                        return Err("Choose a track target".into());
                    }
                    tracks[i].target.clone_from(target);
                }
                _ => return Err("Cannot move past the end of the track list".into()),
            }
        }
        Tracks {
            index,
            targets,
            playback,
            before,
            obs,
        } => {
            let t = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            if !(1..=1024).contains(&(targets.len() + playback.len() + usize::from(*obs)))
                || playback.iter().any(|p| !p.clips.is_empty())
            {
                return Err("Choose 1–1024 tracks".into());
            }
            if *obs {
                if t.obs_track.is_some() {
                    return Err("This timeline already has an OBS track".into());
                }
                t.obs_track = Some(automation::ObsTrack {
                    start: 0.,
                    clips: vec![],
                });
            }
            let position = before.unwrap_or(t.tracks.len());
            if position > t.tracks.len() {
                return Err("Track position missing".into());
            }
            let mut additions = Vec::new();
            for target in targets {
                if target.trim().is_empty()
                    || (!target.starts_with('@') && s.patch.select(target, &[])?.is_empty())
                {
                    return Err("Choose a track target".into());
                }
                additions.push(automation::Track {
                    target: target.clone(),
                    clips: vec![],
                });
            }
            t.playback.extend_from_slice(playback);
            t.tracks.splice(position..position, additions);
        }
        Track { index, target } => s
            .timelines
            .get_mut(*index)
            .ok_or("Timeline missing")?
            .tracks
            .push(automation::Track {
                target: target.clone(),
                clips: vec![],
            }),
        BlindKeys {
            index,
            track,
            clip,
            keys,
        } => {
            let tr = s
                .timelines
                .get_mut(*index)
                .and_then(|t| t.tracks.get_mut(*track))
                .ok_or("Missing lighting track")?;
            if tr.target.starts_with('@') {
                return Err("Choose a lighting track".into());
            }
            tr.clips.get_mut(*clip).ok_or("Missing lighting clip")?.keys = keys.clone();
        }
        ClipBatch {
            index,
            remove,
            insert,
        } => {
            let tracks = &mut s
                .timelines
                .get_mut(*index)
                .ok_or("Timeline missing")?
                .tracks;
            let mut order = remove.clone();
            order.sort_unstable();
            order.dedup();
            if order.len() != remove.len() || order.len() + insert.len() == 0 {
                return Err("Empty or repeated selection".into());
            }
            // All indices refer to the incoming revision. Validate the resulting
            // show as a unit so a collision never erases a neighbouring clip.
            for (i, j) in order.into_iter().rev() {
                let tr = tracks.get_mut(i).ok_or("Missing track")?;
                if j >= tr.clips.len() {
                    return Err("Missing clip".into());
                }
                tr.clips.remove(j);
            }
            let mut changed = std::collections::BTreeSet::new();
            for (i, c) in insert {
                tracks
                    .get_mut(*i)
                    .ok_or("Missing track")?
                    .clips
                    .push(c.clone());
                changed.insert(*i);
            }
            for i in changed {
                tracks[i].clips.sort_by(|a, b| a.start.total_cmp(&b.start));
                if tracks[i]
                    .clips
                    .windows(2)
                    .any(|p| p[0].start + p[0].length > p[1].start + 1e-8)
                {
                    return Err("Selection overlaps another clip".into());
                }
            }
        }
        Clip {
            index,
            track,
            remove,
            source,
            clip,
        } => {
            let timeline = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            if let Some(i) = remove {
                let tr = timeline
                    .tracks
                    .get_mut(source.unwrap_or(*track))
                    .ok_or("Source missing")?;
                if *i >= tr.clips.len() {
                    return Err("Clip missing".into());
                }
                tr.clips.remove(*i);
            }
            if let Some(c) = clip {
                timeline
                    .tracks
                    .get_mut(*track)
                    .ok_or("Track missing")?
                    .overwrite(c.clone())
            }
        }
        Markers { index, markers } => {
            let mut numbers = std::collections::BTreeSet::new();
            for m in markers {
                if !m.number.is_finite()
                    || m.number < 0.
                    || m.name.chars().count() > 120
                    || !numbers.insert(if m.number == 0. {
                        0
                    } else {
                        m.number.to_bits()
                    })
                {
                    return Err(
                        "Use unique nonnegative cue numbers and names up to 120 characters".into(),
                    );
                }
            }
            if markers.windows(2).any(|w| w[0].time >= w[1].time) {
                return Err("Each timeline cue needs a distinct time in order".into());
            }
            s.timelines
                .get_mut(*index)
                .ok_or("Timeline missing")?
                .markers = markers.clone()
        }
        Transport {
            index,
            mode,
            position,
        } => {
            let t = s.timelines.get_mut(*index).ok_or("Timeline missing")?;
            match mode.as_str() {
                "play" => t.playing = true,
                "pause" => t.pause(),
                "release" => t.release(false),
                "stop" => t.release(true),
                "seek" => t.position = position.ok_or("Missing time")?,
                "next" => t.advance(0., true),
                "goto" => {
                    let number = position.ok_or("Choose a cue")?;
                    t.position = t
                        .markers
                        .iter()
                        .find(|m| m.number == number)
                        .ok_or("Cue not found")?
                        .time;
                    t.playing = true;
                }
                _ => return Err("Unknown transport".into()),
            }
        }
        _ => return Err("Unsupported edit".into()),
    }
    Ok(ids.clone())
}
fn apply(a: &App, r: Request, user: String) -> Api {
    use Action::*;
    // Cut the wire permit before waiting on a stalled editor or file lock.
    let stop_all = matches!(r.action, Arm { enable: false } | Sandbox { enable: true });
    let stop_lighting = stop_all || matches!(r.action, StopLighting);
    if stop_lighting {
        a.live.stop();
    }
    let _files = (!stop_lighting).then(|| a.files.lock().unwrap());
    let mut d = a.desk.lock().unwrap();
    d.sync_live(&a.live);
    if d.shutting_down {
        return Err(bad("Engine shutting down".into()));
    }
    if stop_lighting {
        a.live.stop();
        if stop_all {
            a.media.stop_outputs();
            for link in &mut d.obs {
                link.select(None);
            }
        }
        d.release_id += 1;
        d.armed = false
    } else if r.rev != d.rev {
        return Err((
            StatusCode::CONFLICT,
            "Show changed. Review and retry".into(),
        ));
    }
    if d.sandbox && matches!(r.action, Arm { enable: true } | Obs { index: Some(_), .. }) {
        return Err(bad("Leave rehearsal lock before enabling output".into()));
    }
    if let BlindKeys { index, .. } = &r.action
        && d.show.on_stage(*index, d.preview.as_deref())
    {
        return Err(bad("Release this timeline and its parents and end lighting preview before storing blind keys".into()));
    }
    // Editing only source automation doesn't change the scene's media clock.
    let controls_only = if let ObsTrack {
        index,
        track: Some(next),
    } = &r.action
    {
        d.show
            .timelines
            .get(*index)
            .and_then(|t| t.obs_track.as_ref())
            .is_some_and(|prev| {
                prev.start == next.start
                    && prev.clips.len() == next.clips.len()
                    && prev
                        .clips
                        .iter()
                        .zip(&next.clips)
                        .all(|(a, b)| a.start == b.start && a.scene == b.scene)
            })
    } else {
        false
    };
    let mut selection = r.selection.clone();
    let mut remember = false;
    // Older clients send relabel through EditPatch. Both paths change metadata only.
    let label_edit = match &r.action {
        LabelFixtures { ids, label } => Some((ids, label)),
        EditPatch {
            edit: patch_edit::PatchEdit::Label { label },
        } => Some((&r.selection, label)),
        _ => None,
    };
    if let Some((ids, label)) = label_edit {
        d.show.label_fixtures(ids, label).map_err(bad)?;
        d.rev += 1;
        a.live.publish(&mut d);
        d.last = format!("{user} · edited fixture labels");
        return Ok(Json(json!({"selection":selection,"rev":d.rev})));
    }
    match &r.action {
        Preview { index } => {
            d.preview = index
                .map(|i| {
                    d.show
                        .timelines
                        .get(i)
                        .map(|t| t.name.clone())
                        .ok_or_else(|| bad("Timeline missing".into()))
                })
                .transpose()?;
        }
        // Transport changes only the clock. Avoid cloning and validating
        // the whole rig under the playback lock on every pointer movement.
        Transport { mode, position, .. } => {
            if mode == "seek" && !position.is_some_and(|p| p.is_finite() && p >= 0.) {
                return Err(bad("Invalid seek time".into()));
            }
            selection = edit(&mut d.show, &r).map_err(bad)?;
        }
        Sandbox { enable } => {
            d.sandbox = *enable;
            d.status = "DMX off".into();
        }
        Obs { device, index } => {
            let name = index
                .map(|i| {
                    d.show
                        .timelines
                        .get(i)
                        .filter(|t| t.obs_track.is_some())
                        .map(|t| t.name.clone())
                        .ok_or_else(|| bad("Add an OBS track first".into()))
                })
                .transpose()?;
            d.obs
                .get_mut(*device)
                .ok_or_else(|| bad("Unknown OBS device".into()))?
                .select(name);
        }
        Locate {
            id, enable: false, ..
        } => {
            if d.locate.as_ref().is_some_and(|active| active.id == *id) {
                d.locate = None;
            }
        }
        Locate {
            id,
            open,
            enable: true,
        } => {
            let f = d
                .show
                .patch
                .fixtures
                .get(id)
                .ok_or_else(|| bad("Unknown fixture".into()))?;
            let profile = f
                .locate()
                .ok_or_else(|| bad("Locate requires a patched light".into()))?;
            let mut levels = profile.levels(*open).map_err(bad)?;
            for param in f.slots().map_err(bad)? {
                match param {
                    "red" | "green" | "blue" | "white" | "amber" => {
                        levels.insert(param.into(), 100.);
                    }
                    "strobe" => {
                        levels.insert(param.into(), 0.);
                    }
                    _ => {}
                }
            }
            d.locate = Some(ActiveLocate {
                started: Instant::now(),
                id: *id,
                levels,
            });
        }
        StopLighting => d.status = "DMX off".into(),
        Arm { enable } => {
            if *enable
                && (a.network.dest == Destination::Disabled
                    || d.show.patch.fixtures.values().all(|f| {
                        f.unassigned()
                            || d.show
                                .lighting
                                .disabled
                                .contains(&d.show.patch.output(f.universe))
                    })
                    || (a.network.art
                        && d.show
                            .patch
                            .fixtures
                            .values()
                            .any(|f| !f.unassigned() && d.show.patch.output(f.universe) > 32767)))
            {
                return Err(bad("Check destination, patch and universe limits".into()));
            }
            if *enable && !d.armed {
                d.epoch = d.rev + 1;
                a.live.authorize(d.epoch);
            }
            d.armed = *enable;
            d.status = if *enable { "Starting" } else { "DMX off" }.into();
        }
        Save { name } => {
            let p = storage::path(&a.directory, name).map_err(bad)?;
            let recovery = d.recovery;
            let show = d.save_snapshot();
            drop(d);
            if recovery && p.try_exists().map_err(|e| bad(e.to_string()))? {
                return Err(bad("Recovery mode requires a new filename".into()));
            }
            storage::write(&p, &a.backup, &show(), true).map_err(bad)?;
            d = a.desk.lock().unwrap();
            d.recovery = false;
            d.name = name.clone();
            remember = true;
        }
        Open { name, .. } | New { name } => {
            storage::path(&a.directory, name).map_err(bad)?;
            drop(d);
            let s = match r.action {
                Open {
                    version: Some(id),
                    backup: false,
                    autosave: false,
                    ..
                } => storage::read_version(
                    &storage::path(&a.directory, name).map_err(bad)?,
                    Some(id),
                )
                .map_err(bad)?,
                Open {
                    version: Some(_), ..
                } => return Err(bad("Select a primary show for version history".into())),
                Open { autosave: true, .. } => {
                    storage::read(&storage::path(&a.directory.join("autosave"), name).map_err(bad)?)
                        .map_err(bad)?
                }
                Open { backup, .. } => storage::read(
                    &storage::path(if backup { &a.backup } else { &a.directory }, name)
                        .map_err(bad)?,
                )
                .map_err(bad)?,
                _ => new_show(),
            };
            d = a.desk.lock().unwrap();
            for link in &mut d.obs {
                link.select(None);
            }
            a.live.stop();
            d.release_id += 1;
            d.armed = false;
            a.media.stop_outputs();
            d.status = "DMX off".into();
            d.recovery = false;
            d.name = name.clone();
            d.show = s;
            selection.clear();
            d.undo.clear();
            d.redo.clear();
            remember = matches!(
                r.action,
                Open {
                    backup: false,
                    autosave: false,
                    version: None,
                    ..
                }
            );
        }
        Undo | Redo => {
            if d.show.timelines.iter().any(|t| t.playing) {
                return Err(bad("Stop timelines before undo".into()));
            }
            let undo = matches!(r.action, Undo);
            let mut tracks = if undo { d.undo.last() } else { d.redo.last() }
                .ok_or_else(|| bad("No more edits".into()))?
                .clone();
            for t in &mut tracks {
                t.release(false)
            }
            let mut candidate = d.show.clone();
            candidate.timelines = tracks;
            candidate.validate().map_err(bad)?;
            let old = std::mem::replace(&mut d.show, candidate);
            if undo {
                d.undo.pop();
                d.redo.push(old.timelines)
            } else {
                d.redo.pop();
                d.undo.push(old.timelines)
            }
        }
        _ => {
            if d.armed
                && matches!(
                    r.action,
                    Lighting { .. } | Map { .. } | Patch { .. } | EditPatch { .. }
                )
            {
                return Err(bad("Disarm before changing patch".into()));
            }
            let mut next = d.show.clone();
            selection = edit(&mut next, &r).map_err(bad)?;
            next.validate().map_err(bad)?;
            if let EffectLibrary {
                id, preset: None, ..
            } = r.action
            {
                // Never let undo attach a deleted effect to a reused number.
                let Desk { undo, redo, .. } = &mut *d;
                for history in [undo, redo] {
                    history.retain(|timelines| {
                        !timelines
                            .iter()
                            .flat_map(|t| &t.tracks)
                            .flat_map(|t| &t.clips)
                            .flat_map(|c| &c.effects)
                            .any(|e| e.linked == Some(id))
                    });
                }
            }
            if let Group {
                id,
                previous: Some(old),
                ..
            } = r.action
                && old != id
            {
                // Timeline undo/redo must not restore a stale or reused group number.
                let Desk { undo, redo, .. } = &mut *d;
                for history in undo.iter_mut().chain(redo) {
                    patch_edit::retarget_group(history, old, id);
                }
            }
            if matches!(
                r.action,
                Track { .. }
                    | Tracks { .. }
                    | EditTrack { .. }
                    | Brush { .. }
                    | ObsTrack { .. }
                    | BlindKeys { .. }
                    | ClipBatch { .. }
                    | Clip { .. }
                    | Media { .. }
                    | RemovePlayback { .. }
                    | Timeline { .. }
                    | Markers { .. }
                    | MainClock { .. }
                    | Embed { .. }
                    | Raise { .. }
            ) {
                let old = d.show.timelines.clone();
                if d.undo.len() >= 40 {
                    d.undo.remove(0);
                }
                d.undo.push(old);
                d.redo.clear();
            }
            if matches!(
                r.action,
                EditPatch {
                    edit: patch_edit::PatchEdit::Remove
                }
            ) {
                // Older track snapshots could silently target a reused channel.
                d.undo.clear();
                d.redo.clear();
            }
            d.show = next;
        }
    }
    if matches!(
        r.action,
        Sandbox { .. }
            | StopLighting
            | Arm { .. }
            | New { .. }
            | Open { .. }
            | Patch { .. }
            | EditPatch { .. }
            | Map { .. }
    ) {
        d.locate = None;
    }
    if matches!(
        r.action,
        Sandbox { .. } | StopLighting | Arm { .. } | New { .. } | Open { .. }
    ) || matches!(&r.action,Transport{mode,index,..} if (mode=="stop" || mode=="release") && d.preview.as_ref()==Some(&d.show.timelines[*index].name))
        || d.preview
            .as_ref()
            .is_some_and(|name| !d.show.timelines.iter().any(|t| &t.name == name))
    {
        d.preview = None;
    }
    let Desk { obs, show, .. } = &mut *d;
    for link in obs {
        if let Some(name) = &link.timeline {
            match show
                .timelines
                .iter()
                .position(|t| &t.name == name && t.obs_track.is_some())
            {
                None => link.select(None),
                Some(i)
                    if matches!(r.action, Undo | Redo)
                        || matches!(r.action,Transport{index,..}|Timecode{index,..}|ObsTrack{index,..} if index==i) =>
                {
                    if !controls_only && !matches!(r.action, Transport { .. } | Timecode { .. }) {
                        link.duration = 0.;
                    }
                    if !controls_only
                        && !matches!(&r.action,Transport{mode,..} if mode=="play"||mode=="pause")
                    {
                        link.sequence += 1
                    }
                }
                _ => {}
            }
        }
    }
    // Explicit discontinuities must reach video even when the jump is
    // smaller than the renderer's normal drift-correction threshold.
    let jump = match &r.action {
        Transport { index, mode, .. } => {
            Some(*index) == d.show.main_index()
                && matches!(mode.as_str(), "seek" | "goto" | "stop" | "next")
        }
        Timecode { .. } | MainClock { .. } | Open { .. } | New { .. } | Undo | Redo => true,
        _ => false,
    };
    d.cache = None;
    d.rev += 1;
    if jump {
        d.jump = d.rev;
    }
    d.last = format!("{user} · edit {}", d.rev);
    let rev = d.rev;
    let name = d.name.clone();
    a.live.publish(&mut d);
    drop(d);
    if remember {
        fs::write(a.directory.join("last"), name).map_err(|e| bad(e.to_string()))?
    }
    if let Err(e) = obs::checkpoint(a) {
        eprintln!("OBS session: {e}");
    }
    Ok(Json(json!({"selection":selection,"rev":rev})))
}
#[derive(Deserialize)]
struct SelectionQuery {
    expression: String,
    selection: Vec<u32>,
}
#[derive(Deserialize)]
struct SceneQuery {
    #[serde(default)]
    device: usize,
    scene: String,
}
async fn obs_sources(State(a): State<Shared>, h: HeaderMap, Json(q): Json<SceneQuery>) -> Api {
    if authorize(&a, &h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operator required".into()));
    }
    let device = a
        .devices
        .get(q.device)
        .cloned()
        .ok_or_else(|| bad("Unknown OBS device".into()))?;
    let result = tokio::task::spawn_blocking(move || obs::inventory(device, &q.scene))
        .await
        .map_err(|e| bad(e.to_string()))?;
    result.map(Json).map_err(|e| (StatusCode::BAD_GATEWAY, e))
}
#[derive(Deserialize)]
struct ObsQuery {
    #[serde(default)]
    device: usize,
}
async fn obs_scenes(State(a): State<Shared>, h: HeaderMap, Query(q): Query<ObsQuery>) -> Api {
    if authorize(&a, &h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operator required".into()));
    }
    let device = a
        .devices
        .get(q.device)
        .cloned()
        .ok_or_else(|| bad("Unknown OBS device".into()))?;
    let result = tokio::task::spawn_blocking(move || obs::scenes(device))
        .await
        .map_err(|_| bad("OBS query failed".into()))?;
    result
        .map(Json)
        .map_err(|err| (StatusCode::BAD_GATEWAY, err))
}
async fn resolve_selection(
    State(a): State<Shared>,
    h: HeaderMap,
    Json(query): Json<SelectionQuery>,
) -> Api {
    authorize(&a, &h)?;
    let d = a.desk.lock().unwrap();
    let ids = d
        .show
        .patch
        .select(&query.expression, &query.selection)
        .map_err(bad)?;
    Ok(Json(json!({"ids":ids})))
}
async fn action(State(a): State<Shared>, h: HeaderMap, Json(r): Json<Request>) -> Api {
    let user = authorize(&a, &h)?;
    if matches!(r.action, Action::Logout) {
        a.sessions
            .lock()
            .unwrap()
            .remove(h["authorization"].to_str().unwrap());
        return Ok(Json(json!({})));
    }
    if user != "operator" {
        return Err((StatusCode::FORBIDDEN, "Viewer is read only".into()));
    }
    tokio::task::spawn_blocking(move || apply(&a, r, user))
        .await
        .unwrap()
}
fn source_id(dir: &std::path::Path) -> std::io::Result<[u8; 16]> {
    use std::io::Write;
    let path = dir.join("controller.cid");
    if !path.try_exists()? {
        let mut id = random_bytes();
        id[6] = id[6] & 15 | 64;
        id[8] = id[8] & 63 | 128;
        let mut file = fs::File::create_new(&path)?;
        file.write_all(&id)?;
        file.sync_all()?;
    }
    fs::read(path)?
        .try_into()
        .map_err(|_| std::io::Error::other("Invalid controller.cid"))
}
#[derive(Default)]
struct Streams {
    sequence: HashMap<u16, u8>,
    active: HashMap<u16, [u8; 638]>,
}
impl Streams {
    fn next(&mut self, u: u16) -> u8 {
        let seq = self.sequence.entry(u).or_default();
        *seq = seq.wrapping_add(1);
        *seq
    }
    fn terminate(&mut self, mut send: impl FnMut(u16, &[u8; 638])) {
        for (u, mut packet) in std::mem::take(&mut self.active) {
            packet[112] = 0x40;
            for _ in 0..3 {
                packet[111] = self.next(u);
                send(u, &packet);
            }
        }
    }
}
fn engine(a: Shared, socket: UdpSocket, cid: [u8; 16], mut current: live::Program) {
    let mut streams = Streams::default();
    let mut last_pap = None::<Instant>;
    let mut release_id = 0;
    let mut seq = 0u8;
    let mut last = Instant::now();
    let mut deadline = last;
    let mut finished = last;
    loop {
        let now = Instant::now();
        a.live.receive(&mut current);
        let d = &mut current.desk;
        let late = now.saturating_duration_since(deadline);
        // Split elapsed deadlines at the previous end of work. These are
        // wall times, including any preemption within a phase.
        let missed = d
            .timing
            .arrival(late, finished.saturating_duration_since(deadline));
        let interval = now.duration_since(last);
        let elapsed = now.saturating_duration_since(d.at);
        d.tick(elapsed, interval);
        d.at = now;
        last = now;
        let exiting = a.live.exiting.load(std::sync::atomic::Ordering::Acquire);
        if exiting || !a.live.permitted(d.epoch) {
            d.armed = false
        }
        if release_id != d.release_id || !d.armed && !streams.active.is_empty() {
            release_id = d.release_id;
            last_pap = None;
            streams.terminate(|u, p| {
                let addr = a.network.dest.address(u).expect("active destination");
                match socket.send_to(p, (addr, 5568)) {
                    Ok(_) => d.frames += 1,
                    Err(e) => d.status = format!("Termination universe {u}: {e}"),
                }
            });
        }
        if exiting {
            return;
        }
        if d.armed {
            let begin = Instant::now();
            let frame = d.frame();
            let encoded = Instant::now();

            seq = seq.wrapping_add(1);
            if a.network.art && seq == 0 {
                seq = 1
            }
            let refresh =
                last_pap.is_none_or(|at| now.duration_since(at) >= Duration::from_millis(800));
            if refresh {
                last_pap = Some(now)
            }
            for (&u, slots) in &frame.dmx {
                if !a.live.permitted(d.epoch) {
                    d.armed = false;
                    break;
                }
                if d.show.lighting.disabled.contains(&u) {
                    continue;
                }
                let Some(addr) = a.network.dest.address(u) else {
                    d.armed = false;
                    break;
                };
                let sent = if a.network.art {
                    socket.send_to(&artnet(u, seq, slots), (addr, 6454))
                } else {
                    let priority = d.show.lighting.effective(u, a.network.priority);
                    if refresh && let Some(pap) = d.show.lighting.pap.get(&u) {
                        let mut packet = sacn(cid, u, streams.next(u), priority, pap);
                        packet[125] = 0xdd;
                        if let Err(err) = socket.send_to(&packet, (addr, 5568)) {
                            d.status = format!("Priority universe {u}: {err}");
                            d.armed = false;
                            break;
                        }
                        d.frames += 1;
                    }
                    let packet = sacn(cid, u, streams.next(u), priority, slots);
                    streams.active.insert(u, packet);
                    socket.send_to(&packet, (addr, 5568))
                };
                if let Err(e) = sent {
                    d.status = e.to_string();
                    d.armed = false;
                    break;
                }
                d.frames += 1;
                if d.status != "UDP sent" {
                    d.status = "UDP sent".into();
                }
            }
            d.timing
                .output(encoded.duration_since(begin), encoded.elapsed());
        }
        if !d.armed {
            a.live.fault(d.epoch)
        }
        a.live.report(&current);
        // Keep an absolute cadence. Skip elapsed deadlines instead of bursting.
        deadline += PERIOD.mul_f64((missed + 1) as f64);
        finished = Instant::now();
        let timing = &mut current.desk.timing;
        timing.max_work_ms = timing
            .max_work_ms
            .max(finished.duration_since(now).as_secs_f64() * 1000.);
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
}
async fn shutdown_request(_app: Shared) {
    #[cfg(unix)]
    let other = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM")
            .recv()
            .await;
    };
    #[cfg(windows)]
    let other = async {
        tokio::signal::windows::ctrl_break()
            .expect("Ctrl+Break")
            .recv()
            .await;
    };
    #[cfg(not(any(windows, unix)))]
    let other = std::future::pending::<()>();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if std::env::args().any(|s| s == "--stdin-shutdown") {
        thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
                #[cfg(debug_assertions)]
                if line.trim() == "test-stall"
                    && _app.network.dest == Destination::Unicast(std::net::Ipv4Addr::LOCALHOST)
                    && _app.network.interface.is_loopback()
                    && _app.network.bind.starts_with("127.0.0.1:")
                {
                    let _guard = _app.desk.lock().unwrap();
                    println!("desk locked");
                    thread::sleep(Duration::from_millis(1200));
                    println!("desk unlocked");
                }
                if line.trim() == "shutdown" {
                    let _ = tx.send(());
                    break;
                }
            }
        });
    }
    tokio::select! {
        _=tokio::signal::ctrl_c()=>{},
        _=other=>{},
        Ok(())=rx=>{},
    }
}
#[tokio::main]
async fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(
        args.first().and_then(|s| s.to_str()),
        Some("--ion-patch" | "--ion-magic")
    ) {
        if let Err(e) = ion::run(&args) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--create-from-patch")) {
        let result = std::env::args_os()
            .nth(2)
            .ok_or_else(|| "Supply an output .pilotav path".to_owned())
            .and_then(|p| {
                let patch: Patch =
                    serde_json::from_reader(std::io::stdin().lock()).map_err(|e| e.to_string())?;
                let original = std::env::args_os().nth(3).map(PathBuf::from);
                storage::create_from_patch(std::path::Path::new(&p), patch, original.as_deref())
            });
        if let Err(e) = result {
            eprintln!("Cannot create show: {e}");
            std::process::exit(1)
        }
        return;
    }
    let directory = PathBuf::from(setting("DATA", "pilotav-data"));
    fs::create_dir_all(&directory).unwrap();
    let backup = env::var_os("PILOTAV_BACKUP")
        .map(PathBuf::from)
        .unwrap_or_else(|| directory.join("backup"));
    let name = setting(
        "START",
        &fs::read_to_string(directory.join("last")).unwrap_or_else(|_| "Untitled".into()),
    );
    let p = storage::path(&directory, &name).unwrap();
    let autosave = storage::path(&directory.join("autosave"), &name).unwrap();
    let loaded = match p.try_exists() {
        Ok(true) => storage::read(&p),
        Ok(false) if autosave.try_exists().unwrap_or(true) => {
            Err("Missing primary with existing autosave".into())
        }
        Ok(false) => Ok(new_show()),
        Err(e) => Err(e.to_string()),
    };
    let recovery = loaded.is_err();
    let mut show = loaded.unwrap_or_else(|e| {
        eprintln!("Could not load {name}: {e}. Autosave suspended. Open backup manually.");
        new_show()
    });
    let mut users = HashMap::new();
    for user in ["operator", "viewer"] {
        let pass = setting(&user.to_uppercase(), "");
        if pass.is_empty() && user == "viewer" {
            continue;
        }
        let pass = if pass.is_empty() {
            let k = token();
            println!("One-run operator password: {k}");
            k
        } else {
            pass
        };
        assert!(pass.len() >= 12, "Use at least 12 characters");
        users.insert(user.into(), pass);
    }
    let mut network =
        Network::load(&directory).unwrap_or_else(|e| panic!("Network configuration: {e}"));
    let socket = network.socket().unwrap_or_else(|e| {
        panic!(
            "Cannot configure lighting interface {}: {e}",
            network.interface
        )
    });
    let listener = tokio::net::TcpListener::bind(&network.bind)
        .await
        .unwrap_or_else(|e| panic!("Cannot listen on {}: {e}", network.bind));
    network.bind = listener.local_addr().unwrap().to_string();
    let devices = obs::devices(&directory).expect("Read obs-devices.json");
    obs::restore(&directory, &name, &mut show);
    let obs = vec![obs::SyncState::default(); devices.len()];
    let mut desk = Desk {
        at: Instant::now(),
        epoch: 0,
        jump: 0,
        show,
        name,
        rev: 1,
        generation: 0,
        cache: None,
        revision_snapshot: None,
        locate: None,
        preview: None,
        timing: Timing::default(),
        recovery,
        shutting_down: false,
        sandbox: false,
        armed: false,
        release_id: 0,
        obs,
        status: "DMX off".into(),
        frames: 0,
        last: String::new(),
        undo: vec![],
        redo: vec![],
    };
    let initial = desk.program();
    let a = Arc::new(App {
        media: media::Library::new(&directory),
        checkpoint: Mutex::default(),
        files: Mutex::new(()),
        desk: Mutex::new(desk),
        devices,
        live: live::Bus::new(&initial),
        sessions: Mutex::new(HashMap::new()),
        users,
        directory,
        backup,
        network,
    });
    println!(
        "PilotAV http://{} · sandbox",
        listener.local_addr().unwrap()
    );
    let run = a.clone();
    let cid = source_id(&a.directory).expect("Read or create controller identity");
    let output = thread::Builder::new()
        .name("lighting".into())
        .spawn(move || engine(run, socket, cid, initial))
        .expect("lighting thread");
    obs::start_checkpoints(a.clone());
    for i in 0..a.devices.len() {
        obs::start(a.clone(), i);
    }
    let auto = a.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(60));
            let _files = auto.files.lock().unwrap();
            let mut d = auto.desk.lock().unwrap();
            d.sync_live(&auto.live);
            if d.rev == 1 || d.recovery {
                continue;
            }
            let show = d.save_snapshot();
            let name = d.name.clone();
            drop(d);
            let dir = auto.directory.join("autosave");
            if let Err(e) = fs::create_dir_all(&dir)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    storage::write(
                        &storage::path(&dir, &name)?,
                        &dir.join("previous"),
                        &show(),
                        false,
                    )
                })
            {
                eprintln!("Autosave: {e}")
            }
        }
    });
    let app = Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/waveforms.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/waveforms.js"),
                )
            }),
        )
        .route(
            "/effects.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/effects.js"),
                )
            }),
        )
        .route(
            "/brush.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/brush.js"),
                )
            }),
        )
        .route(
            "/keys.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/keys.js"),
                )
            }),
        )
        .route(
            "/magic.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/magic.js"),
                )
            }),
        )
        .route(
            "/timeline-cues.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/timeline-cues.js"),
                )
            }),
        )
        .route(
            "/groups.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/groups.js"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/style.css"),
                )
            }),
        )
        .merge(media::routes())
        .route("/login", post(login))
        .route("/state", get(state))
        .route("/files", get(files))
        .route("/obs/scenes", get(obs_scenes))
        .route("/obs/sources", post(obs_sources))
        .route("/resolve", post(resolve_selection))
        .route("/fixtures", get(gdtf::library).post(gdtf::upload))
        .route("/action", post(action))
        .with_state(a.clone());
    let run_on_exit = a.clone();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        shutdown_request(a.clone()).await;
        a.live.shutdown();
        {
            let mut desk = a.desk.lock().unwrap();
            desk.shutting_down = true;
            desk.sandbox = true;
            desk.armed = false;
            desk.release_id += 1;
            for link in &mut desk.obs {
                link.select(None);
            }
            a.media.stop_outputs();
        }
        // Keep serving signed stop responses during the final receiver polls.
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    let result = server.await;
    run_on_exit.live.shutdown();
    // Also release on a listener error.
    {
        let mut desk = run_on_exit.desk.lock().unwrap();
        desk.shutting_down = true;
        desk.armed = false;
    }
    output.join().expect("Lighting worker failed");
    result.unwrap();
}
#[test]
fn stream_release_restores_lower_source() {
    let mut streams = Streams::default();
    streams.sequence.insert(1, 254);
    let packet = sacn([1; 16], 1, streams.next(1), 105, &[99; 512]);
    assert_eq!(streams.next(2), 1);
    streams.active.insert(1, packet);
    let mut sequences = vec![];
    let mut winner = packet[108].max(100);
    assert_eq!(winner, 105);
    streams.terminate(|u, p| {
        assert_eq!(u, 1);
        assert_eq!(p[112], 0x40);
        assert_eq!(&p[126..], &[99; 512]);
        sequences.push(p[111]);
        if p[112] & 0x40 != 0 && p[22..38] == packet[22..38] {
            winner = 100
        }
    });
    assert_eq!(sequences, [0, 1, 2]);
    assert_eq!(winner, 100);
    streams.terminate(|_, _| panic!("duplicate release"));
}
#[test]
fn lighting_action_json() {
    let action: Action = serde_json::from_value(
        json!({"op":"lighting","settings":{"priority":105,"overrides":{"2":0},"disabled":[3]}}),
    )
    .unwrap();
    assert!(
        matches!(action,Action::Lighting{settings} if settings.effective(2,100)==0 && settings.disabled.contains(&3))
    );
}
