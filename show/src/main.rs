mod media;
mod network;
mod obs;
mod storage;
use axum::{
    Json, Router,
    extract::State,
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
#[derive(Default, serde::Serialize)]
struct Timing {
    ticks: u64,
    late: u64,
    longest_ms: f64,
    interval_ms: f64,
}
impl Desk {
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
    fn tick(&mut self, dt: Duration) {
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
            self.show.tick_with_media(
                dt.as_secs_f64(),
                self.obs
                    .timeline
                    .as_deref()
                    .map(|name| (name, self.obs.duration)),
            );
            self.cache = None;
        }
    }
}
struct Desk {
    generation: u64,
    cache: Option<Arc<Frame>>,
    locate: Option<ActiveLocate>,
    preview: Option<String>,
    timing: Timing,
    show: Show,
    name: String,
    rev: u64,
    armed: bool,
    obs: obs::SyncState,
    status: String,
    frames: u64,
    last: String,
    undo: Vec<Vec<Timeline>>,
    redo: Vec<Vec<Timeline>>,
}
struct App {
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
async fn state(State(a): State<Shared>, h: HeaderMap) -> Api {
    let user = authorize(&a, &h)?;
    let known = |name: &str| {
        h.get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
    };
    let mut d = a.desk.lock().unwrap();
    let frame = d.frame();
    let full = known("x-show-revision") != Some(d.rev);
    let include_frame = full || known("x-frame-generation") != Some(d.generation);
    let show = full.then(|| d.show.clone());
    let playing: Vec<_> = d.show.timelines.iter().map(|t| t.playing).collect();
    let positions: Vec<_> = d.show.timelines.iter().map(|t| t.position).collect();
    let calls: Vec<_> = d.show.calls.iter().map(|c| (&c.sheet, c.number)).collect();
    let targets: std::collections::BTreeMap<_, _> = frame
        .dmx
        .keys()
        .map(|&u| (u, a.network.dest.address(u)))
        .collect();
    let mut data = json!({
        "obs":d.obs,"user":user, "name":d.name, "rev":d.rev, "armed":d.armed, "status":d.status,
        "locating":d.locate.as_ref().map(|f|f.id),
        "preview":d.preview,
        "frames":d.frames, "last":d.last, "generation":d.generation, "timing":d.timing,
        "playing":playing, "positions":positions, "calls":calls,
        "destination":a.network.dest.label(), "interface":a.network.interface,
        "subnet":a.network.subnet, "webBind":a.network.bind, "targets":targets,
        "protocol":if a.network.art{"Art-Net"}else{"sACN"}, "priority":a.network.priority
    });
    // Serialize the large payloads outside the playback lock.
    drop(d);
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
        data["show"] = json!(show);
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
    },
    Group {
        id: u32,
        members: String,
        name: Option<String>,
        create: Option<bool>,
        previous: Option<u32>,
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
        index: Option<usize>,
    },
    Transport {
        index: usize,
        mode: String,
        #[serde(alias = "cue")]
        position: Option<f64>,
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
        } => {
            s.patch.add(*first, *count, fixture.clone())?;
            for i in 0..*count {
                s.base.insert(first + u32::from(i), fixture.home()?);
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
        Timecode { index, frame } => {
            if Some(*index) != s.main_index() {
                return Err("Only the main timeline accepts show timecode".into());
            }
            s.timelines[*index].position = *frame as f64 / 30.;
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
                "pause" => t.playing = false,
                "stop" => {
                    t.playing = false;
                    t.position = 0.
                }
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
    let _files = (!matches!(r.action, Arm { enable: false })).then(|| a.files.lock().unwrap());
    let mut d = a.desk.lock().unwrap();
    if matches!(r.action, Arm { enable: false }) {
        a.media.stop_outputs();
        d.obs.select(None);
        d.armed = false
    } else if r.rev != d.rev {
        return Err((
            StatusCode::CONFLICT,
            "Show changed. Review and retry".into(),
        ));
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
        Obs { index } => {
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
            d.obs.select(name);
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
        Arm { enable } => {
            if *enable
                && (a.network.dest == Destination::Disabled
                    || d.show.patch.fixtures.values().all(Fixture::unassigned)
                    || (a.network.art
                        && d.show
                            .patch
                            .fixtures
                            .values()
                            .any(|f| !f.unassigned() && d.show.patch.output(f.universe) > 32767)))
            {
                return Err(bad("Check destination, patch and universe limits".into()));
            }
            d.armed = *enable;
            d.status = if *enable { "Starting" } else { "Sandbox" }.into();
        }
        Save { name } => {
            let p = storage::path(&a.directory, name).map_err(bad)?;
            let show = d.show.clone();
            drop(d);
            storage::write(&p, &a.backup, &storage::snapshot(show), true).map_err(bad)?;
            d = a.desk.lock().unwrap();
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
                _ => Show::default(),
            };
            d = a.desk.lock().unwrap();
            d.obs.select(None);
            d.armed = false;
            a.media.stop_outputs();
            d.status = "Sandbox".into();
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
                t.playing = false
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
            if d.armed && matches!(r.action, Map { .. } | Patch { .. } | EditPatch { .. }) {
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
        Arm { .. } | New { .. } | Open { .. } | Patch { .. } | EditPatch { .. } | Map { .. }
    ) {
        d.locate = None;
    }
    if matches!(r.action, Arm { .. } | New { .. } | Open { .. })
        || matches!(&r.action,Transport{mode,index,..} if mode=="stop" && d.preview.as_ref()==Some(&d.show.timelines[*index].name))
        || d.preview
            .as_ref()
            .is_some_and(|name| !d.show.timelines.iter().any(|t| &t.name == name))
    {
        d.preview = None;
    }
    if let Some(name) = &d.obs.timeline {
        match d
            .show
            .timelines
            .iter()
            .position(|t| &t.name == name && t.obs_track.is_some())
        {
            None => d.obs.select(None),
            Some(i)
                if matches!(r.action, Undo | Redo)
                    || matches!(r.action,Transport{index,..}|Timecode{index,..}|ObsTrack{index,..} if index==i) =>
            {
                if !controls_only && !matches!(r.action, Transport { .. } | Timecode { .. }) {
                    d.obs.duration = 0.;
                }
                if !controls_only
                    && !matches!(&r.action,Transport{mode,..} if mode=="play"||mode=="pause")
                {
                    d.obs.sequence += 1
                }
            }
            _ => {}
        }
    }
    d.cache = None;
    d.rev += 1;
    d.last = format!("{user} · edit {}", d.rev);
    let rev = d.rev;
    let name = d.name.clone();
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
    scene: String,
}
async fn obs_sources(State(a): State<Shared>, h: HeaderMap, Json(q): Json<SceneQuery>) -> Api {
    if authorize(&a, &h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operator required".into()));
    }
    let result = tokio::task::spawn_blocking(move || obs::inventory(&q.scene))
        .await
        .map_err(|e| bad(e.to_string()))?;
    result.map(Json).map_err(|e| (StatusCode::BAD_GATEWAY, e))
}
async fn obs_scenes(State(a): State<Shared>, h: HeaderMap) -> Api {
    if authorize(&a, &h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operator required".into()));
    }
    let result = tokio::task::spawn_blocking(obs::scenes)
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
fn engine(a: Shared, socket: UdpSocket) {
    let cid = random_bytes();
    let mut seq = 0u8;
    let mut last = Instant::now();
    loop {
        let mut d = a.desk.lock().unwrap();
        let now = Instant::now();
        d.tick(now.duration_since(last));
        last = now;
        if d.armed {
            let frame = d.frame();

            seq = seq.wrapping_add(1);
            if a.network.art && seq == 0 {
                seq = 1
            }
            for (&u, slots) in &frame.dmx {
                let Some(addr) = a.network.dest.address(u) else {
                    d.armed = false;
                    break;
                };
                let sent = if a.network.art {
                    socket.send_to(&artnet(u, seq, slots), (addr, 6454))
                } else {
                    socket.send_to(&sacn(cid, u, seq, a.network.priority, slots), (addr, 5568))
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
        }
        drop(d);
        thread::sleep(PERIOD.saturating_sub(now.elapsed()));
    }
}
#[tokio::main]
async fn main() {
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
    let mut show = if p.exists() {
        storage::read(&p).unwrap_or_else(|e| {
            eprintln!("Could not load {name}: {e}. Open backup manually.");
            Show::default()
        })
    } else {
        Show::default()
    };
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
    let obs = obs::restore(&directory, &name, &mut show);
    let a = Arc::new(App {
        media: media::Library::new(&directory),
        checkpoint: Mutex::default(),
        files: Mutex::new(()),
        desk: Mutex::new(Desk {
            show,
            name,
            rev: 1,
            generation: 0,
            cache: None,
            locate: None,
            preview: None,
            timing: Timing::default(),
            armed: false,
            obs,
            status: "Sandbox".into(),
            frames: 0,
            last: String::new(),
            undo: vec![],
            redo: vec![],
        }),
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
    thread::spawn(move || engine(run, socket));
    obs::start_checkpoints(a.clone());
    obs::start(a.clone());
    let auto = a.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(60));
            let _files = auto.files.lock().unwrap();
            let d = auto.desk.lock().unwrap();
            if d.rev == 1 {
                continue;
            }
            let show = d.show.clone();
            let name = d.name.clone();
            drop(d);
            let dir = auto.directory.join("autosave");
            if let Err(e) = fs::create_dir_all(&dir)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    storage::write(
                        &storage::path(&dir, &name)?,
                        &dir.join("previous"),
                        &storage::snapshot(show),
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
        .route("/action", post(action))
        .with_state(a);
    axum::serve(listener, app).await.unwrap();
}
