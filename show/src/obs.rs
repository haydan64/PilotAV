//! One worker per device follows the latest transport snapshot. Socket I/O never holds the desk lock.
use super::Shared;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    env,
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

#[derive(Default, Clone, serde::Serialize)]
pub struct SyncState {
    pub timeline: Option<String>,
    pub duration: f64,
    pub status: String,
    #[serde(skip)]
    pub sequence: u64,
    #[serde(skip)]
    session: u64,
}
impl SyncState {
    pub fn select(&mut self, timeline: Option<String>) {
        *self = Self {
            session: self.session + 1,
            status: if timeline.is_some() {
                "Connecting…".into()
            } else {
                String::new()
            },
            timeline,
            ..Default::default()
        };
    }
}

// Local session state only. Never import OBS consent from a show archive.
#[derive(serde::Deserialize, serde::Serialize)]
struct Resume {
    show: String,
    timeline: String,
    track: pilotav_lighting::automation::ObsTrack,
    position: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<Resume>,
}
#[derive(Default)]
pub(super) struct Checkpoint {
    last: Option<(u64, Vec<f64>)>,
}
const RESUME: &str = "obs-resume.json";
pub(super) fn restore(
    dir: &std::path::Path,
    name: &str,
    show: &mut pilotav_lighting::automation::Show,
) {
    let path = dir.join(RESUME);
    if !path.exists() {
        return;
    }
    let saved = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Resume>(&bytes).ok());
    if let Some(saved) = saved
        && saved.show == name
        && let Some(i) = show.timelines.iter().position(|t| t.name == saved.timeline)
    {
        let mut candidate = show.clone();
        for other in saved.others {
            if other.show == name
                && let Some(t) = candidate
                    .timelines
                    .iter_mut()
                    .find(|t| t.name == other.timeline)
            {
                t.position = other.position;
                t.obs_track = Some(other.track);
                t.playing = false;
            }
        }
        let t = &mut candidate.timelines[i];
        t.position = saved.position;
        t.obs_track = Some(saved.track);
        t.playing = false;
        if candidate.validate().is_ok() {
            *show = candidate;
            return;
        }
    }
    eprintln!("Ignoring invalid or unmatched OBS session");
    let _ = std::fs::remove_file(path);
}
pub(super) fn checkpoint(app: &super::App) -> std::io::Result<()> {
    // Serialize publishers, then re-read the latest desk state. A concurrent
    // disarm must never be undone by a late timer write.
    let mut cache = app.checkpoint.lock().unwrap();
    let path = app.directory.join(RESUME);
    let mut d = app.desk.lock().unwrap();
    d.sync_live(&app.live);
    let linked: Vec<_> = d
        .show
        .timelines
        .iter()
        .filter(|t| {
            d.obs
                .iter()
                .any(|link| link.timeline.as_ref() == Some(&t.name))
        })
        .collect();
    let Some((t, rest)) = linked.split_first() else {
        drop(d);
        if cache.last.is_some() || path.exists() {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => cache.last = None,
            }
        }
        return Ok(());
    };
    let key = (d.rev, linked.iter().map(|t| t.position).collect());
    if cache.last.as_ref() == Some(&key) {
        return Ok(());
    }
    let snapshot = |t: &pilotav_lighting::automation::Timeline| Resume {
        show: d.name.clone(),
        timeline: t.name.clone(),
        track: t.obs_track.clone().expect("linked track"),
        position: t.position,
        others: Vec::new(),
    };
    let mut resume = snapshot(t);
    resume.others = rest.iter().map(|t| snapshot(t)).collect();
    drop(d);
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&resume)?)?;
    std::fs::rename(tmp, path)?;
    cache.last = Some(key);
    Ok(())
}
pub(super) fn start_checkpoints(app: Shared) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(250));
            if let Err(e) = checkpoint(&app) {
                eprintln!("OBS session: {e}")
            }
        }
    });
}

type Result<T> = std::result::Result<T, String>;
struct Client {
    ws: WebSocket<TcpStream>,
    id: u64,
}
impl Client {
    fn connect(addr: &str, password: &str) -> Result<Self> {
        let addr: SocketAddr = addr.parse().map_err(|_| "Invalid PILOTAV_OBS_ADDR")?;
        let timeout = Duration::from_secs(2);
        let tcp = TcpStream::connect_timeout(&addr, timeout)
            .map_err(|_| format!("Cannot reach {addr}"))?;
        tcp.set_read_timeout(Some(timeout))
            .and_then(|_| tcp.set_write_timeout(Some(timeout)))
            .and_then(|_| tcp.set_nodelay(true))
            .map_err(|_| "Socket setup failed")?;
        let (ws, _) = tungstenite::client(format!("ws://{addr}/"), tcp)
            .map_err(|_| "OBS WebSocket handshake failed")?;
        let mut c = Self { ws, id: 0 };
        let hello = c.receive(0)?;
        let mut data = json!({"rpcVersion":1,"eventSubscriptions":0});
        if let Some(auth) = hello.get("authentication").filter(|v| !v.is_null()) {
            if password.is_empty() {
                return Err("Set PILOTAV_OBS_PASSWORD".into());
            }
            let salt = auth["salt"].as_str().ok_or("Invalid OBS salt")?;
            let challenge = auth["challenge"].as_str().ok_or("Invalid OBS challenge")?;
            let secret = STANDARD.encode(Sha256::digest(format!("{password}{salt}")));
            data["authentication"] =
                json!(STANDARD.encode(Sha256::digest(format!("{secret}{challenge}"))));
        }
        c.send(json!({"op":1,"d":data}))?;
        c.receive(2)
            .map_err(|_| "OBS identification failed. Check password")?;
        Ok(c)
    }
    fn send(&mut self, v: Value) -> Result<()> {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .map_err(|_| "OBS disconnected".into())
    }
    fn receive(&mut self, op: u64) -> Result<Value> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            match self.ws.read().map_err(|_| "OBS connection lost")? {
                Message::Text(s) => {
                    let mut v: Value =
                        serde_json::from_str(&s).map_err(|_| "Invalid OBS response")?;
                    if v["op"] == op {
                        return Ok(v["d"].take());
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        Err("No OBS response".into())
    }
    fn request(&mut self, kind: &str, data: Value) -> Result<Value> {
        self.id += 1;
        let id = self.id.to_string();
        self.send(json!({"op":6,"d":{"requestType":kind,"requestId":id,"requestData":data}}))?;
        let mut d = self.receive(7)?;
        if d["requestId"] != id || d["requestStatus"]["result"] != true {
            return Err(format!("{kind} failed ({})", d["requestStatus"]["code"]));
        }
        Ok(d["responseData"].take())
    }
    fn scene_list(&mut self) -> Result<Value> {
        let d = self.request("GetSceneList", json!({}))?;
        let names: Vec<_> = d["scenes"]
            .as_array()
            .ok_or("Invalid OBS scene list")?
            .iter()
            .filter_map(|scene| scene["sceneName"].as_str())
            .collect();
        Ok(json!({"scenes":names,"current":d["currentProgramSceneName"]}))
    }
    fn program(&mut self) -> Result<String> {
        let d = self.request("GetCurrentProgramScene", json!({}))?;
        d["currentProgramSceneName"]
            .as_str()
            .or_else(|| d["sceneName"].as_str())
            .map(String::from)
            .ok_or("No program scene".into())
    }
    fn items(&mut self, scene: &str, inventory: bool) -> Result<Vec<Item>> {
        let mut pending = vec![(scene.to_owned(), false, true)];
        let mut seen = HashSet::new();
        let mut items = vec![];
        while let Some((container, group, visible)) = pending.pop() {
            if !seen.insert(container.clone()) {
                continue;
            }
            let kind = if group {
                "GetGroupSceneItemList"
            } else {
                "GetSceneItemList"
            };
            let d = self.request(kind, json!({"sceneName":container}))?;
            for item in d["sceneItems"].as_array().ok_or("Missing scene items")? {
                let source = item["sourceName"]
                    .as_str()
                    .ok_or("Missing source name")?
                    .to_string();
                let enabled = item["sceneItemEnabled"] == true;
                let group = item["isGroup"] == true;
                let nested = group || item["sourceType"] == "OBS_SOURCE_TYPE_SCENE";
                if nested && (inventory || enabled) {
                    pending.push((source.clone(), group, visible && enabled));
                }
                let media = matches!(
                    item["inputKind"].as_str(),
                    Some("ffmpeg_source" | "vlc_source")
                );
                items.push(Item {
                    source,
                    container: container.clone(),
                    item: item["sceneItemId"].as_i64().unwrap_or(-1),
                    enabled,
                    media: media && enabled && visible,
                    nested,
                });
            }
        }
        Ok(items)
    }
}
#[derive(serde::Serialize)]
struct Item {
    container: String,
    item: i64,
    source: String,
    enabled: bool,
    media: bool,
    nested: bool,
}
pub fn inventory(device: Device, scene: &str) -> Result<Value> {
    let mut client = device.connect()?;
    let scene = if scene.is_empty() {
        client.program()?
    } else {
        scene.to_owned()
    };
    let mut sources = vec![];
    let mut audio = HashSet::new();
    for item in client.items(&scene, true)? {
        if item.item < 0 {
            continue;
        }
        let mut data = json!(item);
        if !item.nested && audio.insert(item.source.clone()) {
            let args = json!({"inputName":item.source});
            if let Ok(vol) = client.request("GetInputVolume", args.clone())
                && let Some(level) = vol["inputVolumeMul"].as_f64()
            {
                data["volume"] = json!(level * 100.);
            }
            if let Ok(mute) = client.request("GetInputMute", args) {
                data["mute"] = mute["inputMuted"].clone();
            }
        }
        sources.push(data)
    }
    Ok(json!({"scene":scene,"sources":sources}))
}

#[derive(Clone)]
struct Control {
    container: String,
    item: i64,
    source: String,
    param: String,
    value: i64,
}
impl Control {
    fn request(&self) -> (&'static str, Value) {
        match self.param.as_str() {
            "visible" => (
                "SetSceneItemEnabled",
                json!({"sceneName":self.container,"sceneItemId":self.item,"sceneItemEnabled":self.value!=0}),
            ),
            "mute" => (
                "SetInputMute",
                json!({"inputName":self.source,"inputMuted":self.value!=0}),
            ),
            _ => (
                "SetInputVolume",
                json!({"inputName":self.source,"inputVolumeMul":self.value as f64/1000.}),
            ),
        }
    }
    fn matches(&self, item: &Item) -> bool {
        self.container == item.container && self.source == item.source && self.item == item.item
    }
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub name: String,
    address: SocketAddr,
    #[serde(default)]
    password_id: Option<String>,
}
impl Device {
    fn connect(&self) -> Result<Client> {
        let key = self.password_id.as_ref().map_or_else(
            || "PILOTAV_OBS_PASSWORD".to_string(),
            |id| format!("PILOTAV_OBS_PASSWORD_{id}"),
        );
        Client::connect(
            &self.address.to_string(),
            &env::var(&key).unwrap_or_default(),
        )
        .map_err(|e| {
            if e == "Set PILOTAV_OBS_PASSWORD" {
                format!("Set {key}")
            } else {
                e
            }
        })
    }
}

pub fn devices(dir: &std::path::Path) -> Result<Vec<Device>> {
    let devices: Vec<Device> = match std::fs::read(dir.join("obs-devices.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![Device {
            name: "OBS control".into(),
            address: env::var("PILOTAV_OBS_ADDR")
                .unwrap_or_else(|_| "127.0.0.1:4455".into())
                .parse()
                .map_err(|_| "Invalid PILOTAV_OBS_ADDR")?,
            password_id: None,
        }],
        Err(e) => return Err(e.to_string()),
    };
    let mut names = HashSet::new();
    let mut addresses = HashSet::new();
    if !(1..=16).contains(&devices.len())
        || devices.iter().any(|d| {
            d.name.trim().is_empty()
                || d.name.len() > 80
                || !names.insert(d.name.trim().to_lowercase())
                || !addresses.insert(d.address)
                || d.password_id.as_ref().is_some_and(|id| {
                    id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
        })
    {
        return Err(
            "Expected 1–16 distinct OBS names and addresses with valid password IDs".into(),
        );
    }
    Ok(devices)
}
pub fn scenes(device: Device) -> Result<Value> {
    let mut client = device.connect()?;
    client.scene_list()
}
#[derive(Clone)]
struct Target {
    session: u64,
    sequence: u64,
    ms: i64,
    playing: bool,
    scene: Option<String>,
    origin: f64,
    waiting: bool,
    controls: Vec<Control>,
}
fn target(app: &Shared, device: usize) -> Option<Target> {
    let mut d = app.desk.lock().unwrap();
    d.obs[device].timeline.as_ref()?;
    d.sync_live(&app.live);
    let name = d.obs[device].timeline.as_ref()?;
    let t = d.show.timelines.iter().find(|t| &t.name == name)?;
    Some(scene_target(
        d.show.scene_at(t, t.position),
        t.position,
        t.playing,
        d.obs[device].session,
        d.obs[device].sequence,
    ))
}
#[cfg(test)]
fn timeline_target(
    t: &pilotav_lighting::automation::Timeline,
    session: u64,
    sequence: u64,
) -> Target {
    let scene = t
        .obs_track
        .as_ref()
        .and_then(|tr| tr.active(t.position))
        .map(|c| (c, c.start));
    scene_target(scene, t.position, t.playing, session, sequence)
}
fn scene_target(
    resolved: Option<(&pilotav_lighting::automation::SceneClip, f64)>,
    position: f64,
    playing: bool,
    session: u64,
    sequence: u64,
) -> Target {
    let active = resolved.map(|(clip, _)| clip);
    let origin = resolved.map_or(0., |(_, start)| start);
    let waiting = active.is_none();
    let elapsed = position - origin;
    let mut controls = Vec::new();
    if let Some(clip) = active {
        for source in &clip.sources {
            for (param, keys) in &source.keys {
                if let Some(v) = pilotav_lighting::automation::sample(keys, elapsed) {
                    controls.push(Control {
                        container: source.container.clone(),
                        source: source.source.clone(),
                        item: source.item,
                        param: param.clone(),
                        value: (v * 10.).round() as i64,
                    });
                }
            }
        }
    }
    Target {
        controls,
        session,
        sequence,
        origin,
        waiting,
        scene: active.map(|clip| clip.scene.clone()),
        ms: if waiting {
            0
        } else {
            (elapsed.max(0.) * 1000.).round() as i64
        },
        playing: !waiting && playing && elapsed >= 0.,
    }
}
// Let OBS decode continuously between explicit transport changes. Its
// reported cursor can lag the presented frame by a decoder-dependent delay.
fn commands(status: &Value, t: &Target, force: bool) -> Vec<(&'static str, Value)> {
    let duration = status["mediaDuration"].as_i64().unwrap_or(0);
    if duration <= 0 {
        return vec![];
    }
    let seek = t.ms.clamp(0, duration - 1);
    let play = t.playing && t.ms < duration;
    let state = status["mediaState"].as_str().unwrap_or("");
    let playing = state == "OBS_MEDIA_STATE_PLAYING";
    let paused = state == "OBS_MEDIA_STATE_PAUSED";
    let mut out = Vec::new();
    let action = |mode: &str| {
        (
            "TriggerMediaInputAction",
            json!({"mediaAction":format!("OBS_WEBSOCKET_MEDIA_INPUT_ACTION_{mode}")}),
        )
    };
    let restart = !playing && !paused;
    if restart {
        if !matches!(state, "OBS_MEDIA_STATE_STOPPED" | "OBS_MEDIA_STATE_ENDED")
            || (!force && t.ms >= duration)
        {
            return out;
        }
        out.push(action("RESTART"));
    }
    if !play && !paused {
        out.push(action("PAUSE"))
    }
    if force || restart || (playing && t.ms >= duration) {
        out.push(("SetMediaInputCursor", json!({"mediaCursor":seek})));
    }
    if play && paused {
        out.push(action("PLAY"))
    }
    out
}
struct Follow {
    client: Client,
    scene: String,
    inputs: Vec<String>,
    audio: HashMap<(String, String), i64>,
    media_poll: Option<(Instant, bool, f64)>,
    // The last transport intent acknowledged per input. Slow decoders can
    // report PAUSED or ENDED for multiple polls after accepting PLAY.
    intent: HashMap<String, bool>,
}
impl Follow {
    fn update(
        &mut self,
        t: &Target,
        force: bool,
        current: impl Fn() -> bool,
    ) -> Result<(String, f64)> {
        let c = &mut self.client;
        if t.waiting && self.scene.is_empty() {
            return Ok(("Waiting for first scene".into(), 0.));
        }
        let mut scene = c.program()?;
        if t.waiting && scene != self.scene {
            self.scene.clear();
            return Ok(("Waiting for first scene".into(), 0.));
        }
        if let Some(desired) = &t.scene
            && desired != &scene
        {
            if !current() {
                return Ok(("Playhead moved".into(), 0.));
            }
            c.request("SetCurrentProgramScene", json!({"sceneName":desired}))
                .map_err(|e| format!("Cannot select {desired} · {e}"))?;
            scene = c.program()?;
            if &scene != desired {
                return Ok((format!("Switching to {desired}…"), 0.));
            }
        }
        let mut items = c.items(&scene, false)?;
        if !t.controls.is_empty() && c.program()? != scene {
            return Ok(("Scene changing…".into(), 0.));
        }
        let mut unavailable = 0;
        let mut changed = false;
        if force || scene != self.scene {
            self.audio.clear();
        }
        let mut audio = HashMap::new();
        for op in &t.controls {
            let Some(item) = items.iter().find(|item| op.matches(item)) else {
                unavailable += 1;
                continue;
            };
            let key = (op.source.clone(), op.param.clone());
            let visibility = op.param == "visible";
            if visibility {
                if item.enabled == (op.value != 0) {
                    continue;
                }
            } else {
                if item.nested {
                    unavailable += 1;
                    continue;
                }
                audio.insert(key.clone(), op.value);
                if self.audio.get(&key) == Some(&op.value) {
                    continue;
                }
            }
            if !current() {
                return Ok(("Playhead moved".into(), 0.));
            }
            let (kind, data) = op.request();
            if c.request(kind, data).is_err() {
                audio.remove(&key);
                unavailable += 1;
                continue;
            }
            changed |= visibility;
        }
        self.audio = audio;
        if changed {
            items = c.items(&scene, false)?;
        }
        let mut inputs = Vec::new();
        for item in items {
            if item.media && !inputs.contains(&item.source) {
                inputs.push(item.source)
            }
        }
        // Audio ramps run more frequently than media status checks.
        // Reuse media status while the scene, inputs and transport are stable.
        if !force
            && !t.waiting
            && scene == self.scene
            && inputs == self.inputs
            && let Some((due, playing, duration)) = self.media_poll
            && playing == t.playing
            && Instant::now() < due
        {
            return Ok((
                format!(
                    "{scene} · {} synced · {unavailable} unavailable",
                    inputs.len()
                ),
                duration,
            ));
        }

        self.intent.retain(|name, _| inputs.contains(name));
        if force || scene != self.scene {
            self.intent.clear();
        }
        let mut count = 0;
        let mut end = 0;
        for name in &inputs {
            if !current() {
                break;
            }
            let status = c.request("GetMediaInputStatus", json!({"inputName":name}))?;
            let duration = status["mediaDuration"].as_i64().unwrap_or(0);
            if duration <= 0 {
                continue;
            }
            count += 1;
            end = end.max(duration);
            let play = t.playing && t.ms < duration;
            if self.intent.get(name) == Some(&play) {
                continue;
            }
            if !matches!(
                status["mediaState"].as_str(),
                Some(
                    "OBS_MEDIA_STATE_PLAYING"
                        | "OBS_MEDIA_STATE_PAUSED"
                        | "OBS_MEDIA_STATE_ENDED"
                        | "OBS_MEDIA_STATE_STOPPED"
                )
            ) {
                continue;
            }
            let force = force || scene != self.scene || !self.intent.contains_key(name);
            let edits = commands(&status, t, force);
            if !edits.is_empty() && c.program()? != scene {
                return Ok(("Scene changing…".into(), 0.));
            }

            for (kind, mut data) in edits {
                if !current() {
                    break;
                }
                data["inputName"] = json!(name);
                c.request(kind, data)?;
            }
            if current() {
                self.intent.insert(name.clone(), play);
            }
        }
        let label = format!(
            "{scene} · {count} synced · {} unavailable",
            inputs.len() - count + unavailable
        );
        if t.waiting {
            self.scene.clear();
            self.inputs.clear();
            return Ok(("Waiting for first scene".into(), 0.));
        }
        self.scene = scene;
        self.inputs = inputs;
        let duration = end as f64 / 1000.;
        self.media_poll = Some((
            Instant::now() + Duration::from_millis(200),
            t.playing,
            duration,
        ));
        Ok((label, duration))
    }
}
pub fn start(app: Shared, device: usize) {
    thread::spawn(move || {
        let mut link = None;
        let mut last: Option<Target> = None;
        let mut due = Instant::now();
        let mut pending = None;
        loop {
            thread::sleep(Duration::from_millis(20));
            let Some(t) = target(&app, device) else {
                link = None;
                last = None;
                continue;
            };
            let fresh = last.as_ref().is_none_or(|p| p.session != t.session);
            let force = fresh
                || last.as_ref().is_some_and(|p| {
                    p.sequence != t.sequence
                        || p.origin != t.origin
                        || p.waiting != t.waiting
                        || p.scene != t.scene
                        || p.ms > t.ms
                });
            let transport = last.as_ref().is_some_and(|p| p.playing != t.playing);
            let now = Instant::now();
            // Wait for a short quiet gap after an explicit seek. This avoids
            // repeatedly flushing the decoder while the operator scrubs.
            if !fresh && last.as_ref().is_some_and(|p| p.sequence != t.sequence) {
                let (sequence, deadline) =
                    pending.get_or_insert((t.sequence, now + Duration::from_millis(110)));
                if *sequence != t.sequence {
                    *sequence = t.sequence;
                    *deadline = now + Duration::from_millis(110);
                }
                if now < *deadline {
                    continue;
                }
            }
            pending = None;
            if !fresh && now < due && ((!force && !transport) || link.is_none()) {
                continue;
            }
            if fresh {
                link = None
            }

            last = Some(t.clone());
            let current = || {
                target(&app, device).is_some_and(|p| {
                    p.session == t.session
                        && p.sequence == t.sequence
                        && p.origin == t.origin
                        && p.waiting == t.waiting
                        && p.scene == t.scene
                        && p.playing == t.playing
                        && p.ms >= t.ms
                })
            };
            let result = (|| {
                let reconnect = link.is_none();
                if reconnect {
                    link = Some(Follow {
                        client: app.devices[device].connect()?,
                        scene: String::new(),
                        inputs: vec![],
                        audio: HashMap::new(),
                        media_poll: None,
                        intent: HashMap::new(),
                    });
                }
                link.as_mut()
                    .unwrap()
                    .update(&t, force || reconnect, current)
            })();
            let mut d = app.desk.lock().unwrap();
            if d.obs[device].session != t.session || d.obs[device].sequence != t.sequence {
                continue;
            }
            match result {
                Ok((label, duration)) => {
                    d.obs[device].status = label;
                    d.obs[device].duration = duration;
                    app.live.duration(device, duration);
                    due = Instant::now()
                        + Duration::from_millis(if t.playing && !t.controls.is_empty() {
                            40
                        } else {
                            200
                        });
                }
                Err(e) => {
                    link = None;
                    d.obs[device].status = format!("{e} · retrying");
                    due = Instant::now() + Duration::from_secs(2);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn position(ms: i64, playing: bool) -> Target {
        Target {
            ms,
            playing,
            session: 1,
            sequence: 0,
            origin: 0.,
            scene: None,
            waiting: false,
            controls: vec![],
        }
    }
    #[test]
    fn independent_device_scene_lists() {
        let servers = ["Stage", "Lobby"].map(|name| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let device = Device {
                name: name.into(),
                address: server.local_addr().unwrap(),
                password_id: None,
            };
            let worker = thread::spawn(move || {
                let (tcp, _) = server.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut ws = tungstenite::accept(tcp).unwrap();
                ws.send(Message::text(
                    json!({"op":0,"d":{"rpcVersion":1}}).to_string(),
                ))
                .unwrap();
                ws.read().unwrap();
                ws.send(Message::text(
                    json!({"op":2,"d":{"negotiatedRpcVersion":1}}).to_string(),
                ))
                .unwrap();
                let req: Value =
                    serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                assert_eq!(req["d"]["requestType"], "GetSceneList");
                ws.send(Message::text(json!({"op":7,"d":{
                    "requestId":req["d"]["requestId"],"requestStatus":{"result":true},
                    "responseData":{"scenes":[{"sceneName":name}],"currentProgramSceneName":name}
                }}).to_string())).unwrap();
            });
            (device, worker)
        });
        for (device, worker) in servers.into_iter().rev() {
            let name = device.name.clone();
            assert_eq!(
                scenes(device).unwrap(),
                json!({"scenes":[name],"current":name})
            );
            worker.join().unwrap();
        }
    }
    #[test]
    fn clip_clock_resets_on_seek_and_repeated_scenes() {
        use pilotav_lighting::automation::{ObsTrack, SceneClip, Timeline};
        let mut t = Timeline {
            playing: true,
            obs_track: Some(ObsTrack {
                start: 3.,
                clips: vec![
                    SceneClip {
                        sources: vec![],
                        start: 8.,
                        scene: "Intro".into(),
                    },
                    SceneClip {
                        sources: vec![],
                        start: 12.,
                        scene: "Intro".into(),
                    },
                    SceneClip {
                        sources: vec![],
                        start: 15.,
                        scene: "Outro".into(),
                    },
                ],
            }),
            ..Default::default()
        };
        assert!(timeline_target(&t, 1, 0).waiting);
        for (at, scene, ms) in [
            (8., "Intro", 0),
            (10.5, "Intro", 2500),
            (12., "Intro", 0),
            (16., "Outro", 1000),
            (8.125, "Intro", 125),
        ] {
            t.position = at;
            let target = timeline_target(&t, 1, 0);
            assert_eq!(target.scene.as_deref(), Some(scene));
            assert_eq!(target.ms, ms);
            assert!(target.playing);
        }
    }
    #[test]
    fn transport_and_drift() {
        let mut status =
            json!({"mediaDuration":5000,"mediaCursor":990,"mediaState":"OBS_MEDIA_STATE_PLAYING"});
        assert!(commands(&status, &position(1000, true), false).is_empty());
        assert_eq!(
            commands(&status, &position(1000, true), true)[0].1["mediaCursor"],
            1000
        );
        for _ in 0..30 {
            assert!(commands(&status, &position(1700, true), false).is_empty());
        }
        let pause = commands(&status, &position(1000, false), false);
        assert_eq!(pause.len(), 1);
        assert_eq!(
            pause[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PAUSE"
        );
        let end = commands(&status, &position(8000, true), false);
        assert_eq!(
            end[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PAUSE"
        );
        assert_eq!(end[1].1["mediaCursor"], 4999);
        status["mediaState"] = json!("OBS_MEDIA_STATE_PAUSED");
        let resume = commands(&status, &position(1000, true), false);
        assert_eq!(resume.len(), 1);
        assert_eq!(
            resume[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PLAY"
        );
        let play = commands(&status, &position(1200, true), true);
        assert_eq!(play[0].1["mediaCursor"], 1200);
        assert_eq!(
            play[1].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PLAY"
        );
        status["mediaState"] = json!("OBS_MEDIA_STATE_ENDED");
        assert_eq!(
            commands(&status, &position(0, false), true)[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_RESTART"
        );
        status["mediaDuration"] = json!(0);
        assert!(commands(&status, &position(0, false), true).is_empty());
    }
    #[test]
    fn program_changes_and_visible_nested_media() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (tcp, _) = server.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut ws = tungstenite::accept(tcp).unwrap();
            ws.send(Message::text(r#"{"op":0,"d":{"rpcVersion":1}}"#))
                .unwrap();
            let read = |ws: &mut WebSocket<TcpStream>| -> Value {
                serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
            };
            assert_eq!(read(&mut ws)["op"], 1);
            ws.send(Message::text(r#"{"op":2,"d":{"negotiatedRpcVersion":1}}"#))
                .unwrap();
            let mut writes = vec![];
            let mut scene = "A";
            let mut switches = 0;
            let mut controls = vec![];
            while writes.len() < 4 {
                let msg = read(&mut ws);
                let d = &msg["d"];
                let data = &d["requestData"];
                let result = match d["requestType"].as_str().unwrap() {
                    "GetSceneList" => {
                        json!({"currentProgramSceneName":"A","scenes":[{"sceneName":"A"},{"sceneName":"B"}]})
                    }
                    "SetCurrentProgramScene" => {
                        assert_eq!(data["sceneName"], "B");
                        switches += 1;
                        scene = "B";
                        json!({})
                    }
                    "GetCurrentProgramScene" => json!({"currentProgramSceneName":scene}),
                    "GetSceneItemList" if data["sceneName"] == "A" => json!({"sceneItems":[
                        {"sourceName":"hidden","inputKind":"ffmpeg_source","sceneItemEnabled":false},
                        {"sourceName":"group","isGroup":true,"sceneItemEnabled":true},
                        {"sourceName":"camera","inputKind":"window_capture","sceneItemEnabled":true}]}),
                    "GetGroupSceneItemList" => {
                        json!({"sceneItems":[{"sourceName":"nested","sourceType":"OBS_SOURCE_TYPE_SCENE","sceneItemEnabled":true}]})
                    }
                    "GetSceneItemList" => json!({"sceneItems":[
                        {"sceneItemId":4,"sourceName":"title","inputKind":"image_source","sceneItemEnabled":true},
                        {"sceneItemId":5,"sourceName":format!("video{scene}"),"inputKind":"ffmpeg_source","sceneItemEnabled":true},
                        {"sourceName":"shared","inputKind":"vlc_source","sceneItemEnabled":true},
                        {"sourceName":"shared","inputKind":"vlc_source","sceneItemEnabled":true}]}),
                    "GetMediaInputStatus" => {
                        json!({"mediaDuration":3000,"mediaCursor":1234,"mediaState":"OBS_MEDIA_STATE_PAUSED"})
                    }
                    "SetSceneItemEnabled" | "SetInputMute" | "SetInputVolume" => {
                        controls.push(data.clone());
                        json!({})
                    }
                    "SetMediaInputCursor" => {
                        writes.push(data.clone());
                        json!({})
                    }
                    other => panic!("{other}"),
                };
                ws.send(Message::text(json!({"op":7,"d":{"requestId":d["requestId"],"requestStatus":{"result":true},"responseData":result}}).to_string())).unwrap();
            }
            assert_eq!(switches, 1);
            assert_eq!(
                controls,
                vec![
                    json!({"sceneName":"B","sceneItemId":4,"sceneItemEnabled":false}),
                    json!({"inputName":"videoB","inputMuted":true}),
                    json!({"inputName":"videoB","inputVolumeMul":0.5}),
                ]
            );
            writes
        });
        let mut client = Client::connect(&addr.to_string(), "").unwrap();
        assert_eq!(client.scene_list().unwrap()["scenes"], json!(["A", "B"]));
        let mut follow = Follow {
            client,
            scene: String::new(),
            inputs: vec![],
            audio: HashMap::new(),
            media_poll: None,
            intent: HashMap::new(),
        };
        assert_eq!(
            follow
                .update(&position(1234, false), true, || true)
                .unwrap()
                .1,
            3.
        );
        let timeline=serde_json::from_value(json!({
            "name":"Main","position":10.0,"tracks":[],"markers":[],
            "obs_track":{"start":0,"clips":[{"scene":"B","start":8,"sources":[
                {"source":"title","container":"B","item":4,"keys":{"visible":[{"time":0,"curve":"Hold","value":0}]}},
                {"source":"videoB","container":"B","item":5,"keys":{
                    "mute":[{"time":0,"curve":"Hold","value":100}],
                    "volume":[{"time":0,"curve":"Linear","value":0},{"time":4,"curve":"Linear","value":100}]
                }},
                {"source":"renamed","container":"B","item":4,"keys":{"visible":[{"time":0,"curve":"Hold","value":0}]}}
            ]}]}
        })).unwrap();
        let clip = timeline_target(&timeline, 1, 1);
        follow.update(&clip, true, || true).unwrap();
        let writes = mock.join().unwrap();
        assert_eq!(
            writes,
            ["videoA", "shared", "videoB", "shared"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| json!({"inputName":name,"mediaCursor":if i<2{1234}else{2000}}))
                .collect::<Vec<_>>()
        );
    }
}
