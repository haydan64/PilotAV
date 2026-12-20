//! One worker follows the latest transport snapshot. Socket I/O never holds the desk lock.
use super::Shared;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env,
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

#[derive(Default, serde::Serialize)]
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
    fn program(&mut self) -> Result<String> {
        let d = self.request("GetCurrentProgramScene", json!({}))?;
        d["currentProgramSceneName"]
            .as_str()
            .or_else(|| d["sceneName"].as_str())
            .map(String::from)
            .ok_or("No program scene".into())
    }
    fn sources(&mut self, scene: &str) -> Result<Vec<String>> {
        let mut pending = vec![(scene.to_owned(), false)];
        let mut seen = HashSet::new();
        let mut inputs = Vec::new();
        while let Some((name, group)) = pending.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let kind = if group {
                "GetGroupSceneItemList"
            } else {
                "GetSceneItemList"
            };
            let d = self.request(kind, json!({"sceneName":name}))?;
            for item in d["sceneItems"].as_array().ok_or("Missing scene items")? {
                if item["sceneItemEnabled"] != true {
                    continue;
                }
                let name = item["sourceName"]
                    .as_str()
                    .ok_or("Missing source name")?
                    .to_owned();
                let group = item["isGroup"] == true;
                if group || item["sourceType"] == "OBS_SOURCE_TYPE_SCENE" {
                    pending.push((name, group))
                } else if matches!(
                    item["inputKind"].as_str(),
                    Some("ffmpeg_source" | "vlc_source")
                ) && seen.insert(name.clone())
                {
                    inputs.push(name)
                }
            }
        }
        Ok(inputs)
    }
}

#[derive(Clone, Copy)]
struct Target {
    session: u64,
    sequence: u64,
    ms: i64,
    playing: bool,
}
fn target(app: &Shared) -> Option<Target> {
    let d = app.desk.lock().unwrap();
    let name = d.obs.timeline.as_ref()?;
    let t = d.show.timelines.iter().find(|t| &t.name == name)?;
    let elapsed = t.position - t.obs_track.as_ref()?.start;
    Some(Target {
        session: d.obs.session,
        sequence: d.obs.sequence,
        ms: (elapsed.max(0.) * 1000.).round() as i64,
        playing: t.playing && elapsed >= 0.,
    })
}
fn commands(status: &Value, t: Target, force: bool) -> Vec<(&'static str, Value)> {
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
    if !playing && !paused {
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
    let drift = status["mediaCursor"]
        .as_i64()
        .is_none_or(|p| p.abs_diff(seek) > if play { 100 } else { 45 });
    if force || drift || !out.is_empty() || play != playing {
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
}
impl Follow {
    fn update(
        &mut self,
        t: Target,
        force: bool,
        current: impl Fn() -> bool,
    ) -> Result<(String, f64)> {
        let c = &mut self.client;
        let scene = c.program()?;
        let inputs = c.sources(&scene)?;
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
            let force = force || scene != self.scene || !self.inputs.contains(name);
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
        }
        let label = format!(
            "{scene} · {count} synced · {} unavailable",
            inputs.len() - count
        );
        self.scene = scene;
        self.inputs = inputs;
        Ok((label, end as f64 / 1000.))
    }
}
pub fn start(app: Shared) {
    let addr = env::var("PILOTAV_OBS_ADDR").unwrap_or_else(|_| "127.0.0.1:4455".into());
    let password = env::var("PILOTAV_OBS_PASSWORD").unwrap_or_default();
    thread::spawn(move || {
        let mut link = None;
        let mut last: Option<Target> = None;
        let mut due = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(20));
            let Some(t) = target(&app) else {
                link = None;
                last = None;
                continue;
            };
            let fresh = last.is_none_or(|p| p.session != t.session);
            let force = fresh
                || last.is_some_and(|p| {
                    p.sequence != t.sequence || p.playing != t.playing || p.ms > t.ms
                });
            if !fresh && Instant::now() < due && (!force || link.is_none()) {
                continue;
            }
            if fresh {
                link = None
            }
            last = Some(t);
            let current = || {
                target(&app).is_some_and(|p| {
                    p.session == t.session
                        && p.sequence == t.sequence
                        && p.playing == t.playing
                        && p.ms >= t.ms
                })
            };
            let result = (|| {
                let reconnect = link.is_none();
                if reconnect {
                    link = Some(Follow {
                        client: Client::connect(&addr, &password)?,
                        scene: String::new(),
                        inputs: vec![],
                    });
                }
                link.as_mut()
                    .unwrap()
                    .update(t, force || reconnect, current)
            })();
            let mut d = app.desk.lock().unwrap();
            if d.obs.session != t.session {
                continue;
            }
            match result {
                Ok((label, duration)) => {
                    d.obs.status = label;
                    d.obs.duration = duration;
                    due = Instant::now() + Duration::from_millis(200);
                }
                Err(e) => {
                    link = None;
                    d.obs.status = format!("{e} · retrying");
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
        }
    }
    #[test]
    fn transport_and_drift() {
        let mut status =
            json!({"mediaDuration":5000,"mediaCursor":990,"mediaState":"OBS_MEDIA_STATE_PLAYING"});
        assert!(commands(&status, position(1000, true), false).is_empty());
        assert_eq!(
            commands(&status, position(1000, true), true)[0].1["mediaCursor"],
            1000
        );
        assert_eq!(
            commands(&status, position(1500, true), false)[0].1["mediaCursor"],
            1500
        );
        let end = commands(&status, position(8000, true), false);
        assert_eq!(
            end[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PAUSE"
        );
        assert_eq!(end[1].1["mediaCursor"], 4999);
        status["mediaState"] = json!("OBS_MEDIA_STATE_PAUSED");
        let play = commands(&status, position(1200, true), true);
        assert_eq!(play[0].1["mediaCursor"], 1200);
        assert_eq!(
            play[1].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_PLAY"
        );
        status["mediaState"] = json!("OBS_MEDIA_STATE_ENDED");
        assert_eq!(
            commands(&status, position(0, false), true)[0].1["mediaAction"],
            "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_RESTART"
        );
        status["mediaDuration"] = json!(0);
        assert!(commands(&status, position(0, false), true).is_empty());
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
            while writes.len() < 4 {
                let msg = read(&mut ws);
                let d = &msg["d"];
                let data = &d["requestData"];
                let result = match d["requestType"].as_str().unwrap() {
                    "GetCurrentProgramScene" => json!({"currentProgramSceneName":scene}),
                    "GetSceneItemList" if data["sceneName"] == "A" => json!({"sceneItems":[
                        {"sourceName":"hidden","inputKind":"ffmpeg_source","sceneItemEnabled":false},
                        {"sourceName":"group","isGroup":true,"sceneItemEnabled":true},
                        {"sourceName":"camera","inputKind":"window_capture","sceneItemEnabled":true}]}),
                    "GetGroupSceneItemList" => {
                        json!({"sceneItems":[{"sourceName":"nested","sourceType":"OBS_SOURCE_TYPE_SCENE","sceneItemEnabled":true}]})
                    }
                    "GetSceneItemList" => json!({"sceneItems":[
                        {"sourceName":format!("video{scene}"),"inputKind":"ffmpeg_source","sceneItemEnabled":true},
                        {"sourceName":"shared","inputKind":"vlc_source","sceneItemEnabled":true},
                        {"sourceName":"shared","inputKind":"vlc_source","sceneItemEnabled":true}]}),
                    "GetMediaInputStatus" => {
                        json!({"mediaDuration":3000,"mediaCursor":1234,"mediaState":"OBS_MEDIA_STATE_PAUSED"})
                    }
                    "SetMediaInputCursor" => {
                        writes.push(data.clone());
                        if writes.len() == 2 {
                            scene = "B"
                        }
                        json!({})
                    }
                    other => panic!("{other}"),
                };
                ws.send(Message::text(json!({"op":7,"d":{"requestId":d["requestId"],"requestStatus":{"result":true},"responseData":result}}).to_string())).unwrap();
            }
            writes
        });
        let client = Client::connect(&addr.to_string(), "").unwrap();
        let mut follow = Follow {
            client,
            scene: String::new(),
            inputs: vec![],
        };
        assert_eq!(
            follow
                .update(position(1234, false), true, || true)
                .unwrap()
                .1,
            3.
        );
        follow
            .update(position(1234, false), false, || true)
            .unwrap();
        let writes = mock.join().unwrap();
        assert_eq!(
            writes,
            ["videoA", "shared", "videoB", "shared"]
                .map(|name| json!({"inputName":name,"mediaCursor":1234}))
        );
    }
}
