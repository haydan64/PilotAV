use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub name: String,
    pub mode: String,
    pub destination: String,
    pub source: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub volume: u8,
    pub enabled: bool,
}
impl Output {
    pub fn display(&self) -> bool {
        matches!(self.mode.as_str(), "window" | "fullscreen")
    }
    pub fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
    pub fn valid(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.name.chars().any(char::is_control)
            && self.name.len() <= 64
            && self.source.len() <= 64
            && self.destination.len() <= 128
            && !self.destination.contains(char::is_control)
            && matches!(
                (self.width, self.height),
                (1280, 720) | (1920, 1080) | (854, 480)
            )
            && matches!(self.fps, 24 | 25 | 30 | 50 | 60)
            && self.volume <= 100
            && match self.mode.as_str() {
                "window" | "fullscreen" | "camera" => true,
                "omt" => !self.destination.trim().is_empty(),
                "srt" => self.destination.parse::<SocketAddr>().is_ok_and(|s| {
                    s.port() != 0 && !s.ip().is_unspecified() && !s.ip().is_multicast()
                }),
                _ => false,
            }
    }
}
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub grace: f64,
    pub outputs: Vec<Output>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            grace: 3.,
            outputs: vec![Output {
                name: "Main".into(),
                mode: "window".into(),
                source: String::new(),
                destination: String::new(),
                width: 1280,
                height: 720,
                fps: 30,
                volume: 100,
                enabled: true,
            }],
        }
    }
}
impl Config {
    pub fn valid(&self) -> bool {
        (0.25..=300.).contains(&self.grace)
            && self.outputs.len() <= 8
            && self.outputs.iter().all(Output::valid)
            && self.outputs.iter().enumerate().all(|(i, o)| {
                self.outputs[..i].iter().all(|p| {
                    !(p.name.trim().eq_ignore_ascii_case(o.name.trim())
                        || p.enabled
                            && o.enabled
                            && p.mode == o.mode
                            && !matches!(o.mode.as_str(), "window" | "camera")
                            && o.destination == p.destination)
                })
            })
    }
}
#[test]
fn reject_bad_destinations() {
    let mut c = Config::default();
    assert!(c.valid());
    c.outputs[0].mode = "srt".into();
    c.outputs[0].destination = "--help".into();
    assert!(!c.valid());
    c.outputs[0].destination = "127.0.0.1:9000".into();
    assert!(c.valid());
    c.outputs.push(c.outputs[0].clone());
    assert!(!c.valid());
}

#[test]
fn independent_cameras_require_distinct_names() {
    let mut config = Config::default();
    config.outputs[0].mode = "camera".into();
    config.outputs.push(config.outputs[0].clone());
    config.outputs[1].name = " main ".into();
    assert!(!config.valid());
    config.outputs[1].name = "Graphics".into();
    assert!(config.valid());
}
