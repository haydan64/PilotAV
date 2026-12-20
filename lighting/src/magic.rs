//! Show-owned operator layouts. Only typed controls can be stored in a sheet.
use super::{Look, Patch, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    #[serde(default)]
    pub width: u16,
    #[serde(default)]
    pub height: u16,
    #[serde(default)]
    pub responsive: bool,
    pub items: Vec<Item>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub angle: i16,
    #[serde(default)]
    pub shape: Shape,
    pub x: f64,
    pub y: f64,
    pub w: u16,
    pub h: u16,
    pub label: String,
    pub color: String,
    #[serde(flatten)]
    pub control: Control,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    #[default]
    Tile,
    Spot,
    Wash,
    Cyc,
    Mover,
    Oval,
    Button,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Control {
    ColorPalette {
        id: u32,
        #[serde(deserialize_with = "palette_levels")]
        levels: Look,
    },
    FocusPalette {
        id: u32,
    },
    Effect {
        id: u32,
    },
    Fixture {
        id: u32,
    },
    Group {
        id: u32,
    },
    Fader {
        id: u32,
    },
    GroupFader {
        id: u32,
    },
    Cue {
        sheet: String,
        number: u32,
    },
    Timeline {
        name: String,
        mode: Mode,
    },
    Level {
        level: u8,
    },
    Release,
    Status,
    Disarm,
    Label,
    Box,
    Circle,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Play,
    Pause,
    Stop,
    Next,
}

// Flattened enum fields go through serde's generic map, which loses JSON numeric key coercion.
fn palette_levels<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Look, D::Error> {
    serde_json::from_value(serde_json::Value::deserialize(deserializer)?)
        .map_err(serde::de::Error::custom)
}
pub fn validate(sheets: &[Sheet], patch: &Patch) -> Result<()> {
    let mut names = BTreeSet::new();
    if sheets.len() > 128 {
        return Err("Maximum 128 magic sheets".into());
    }
    for s in sheets {
        if s.name.trim().is_empty()
            || s.name.len() > 128
            || !names.insert(s.name.trim().to_lowercase())
        {
            return Err("Choose a unique magic sheet name up to 128 bytes".into());
        }
        if s.width > 4096 || s.height > 8192 || s.items.len() > 1024 {
            return Err("Maximum 1024 objects per magic sheet".into());
        }
        for i in &s.items {
            if i.w < 32
                || i.h < 24
                || i.x < 0.
                || i.y < 0.
                || i.x + f64::from(i.w) > 4096.
                || i.y + f64::from(i.h) > 8192.
                || i.label.len() > 256
                || i.color.len() != 7
                || !i.color.starts_with('#')
                || !i.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err("Check magic sheet object bounds, label and color".into());
            }
            use Control::*;
            match &i.control {
                ColorPalette { levels, .. } => {
                    for (id, params) in levels {
                        let home = patch
                            .fixtures
                            .get(id)
                            .ok_or_else(|| format!("Missing palette channel {id}"))?
                            .home()?;
                        if params.is_empty()
                            || params.iter().any(|(k, v)| {
                                !matches!(k.as_str(), "red" | "green" | "blue" | "white")
                                    || !home.contains_key(k)
                                    || !(0.0..=100.0).contains(v)
                            })
                        {
                            return Err(format!("Invalid color levels for channel {id}"));
                        }
                    }
                }
                Fixture { id } | Fader { id } if !patch.fixtures.contains_key(id) => {
                    return Err(format!(
                        "Magic sheet {} references missing channel {id}",
                        s.name
                    ));
                }
                Group { id } | GroupFader { id } if !patch.groups.contains_key(id) => {
                    return Err(format!(
                        "Magic sheet {} references missing group {id}",
                        s.name
                    ));
                }
                Level { level } if *level > 100 => return Err("Level must be 0–100".into()),
                Timeline { name, .. } | Cue { sheet: name, .. }
                    if name.trim().is_empty() || name.len() > 256 =>
                {
                    return Err("Choose a timeline or cue sheet".into());
                }
                _ => {}
            }
        }
    }
    Ok(())
}
