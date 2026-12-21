use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap as Map, BTreeSet};
pub mod definition;
pub mod magic;
pub mod output;
pub mod patch_edit;
pub type Result<T> = std::result::Result<T, String>;
pub type Values = Map<String, f64>;
pub type Look = Map<u32, Values>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fixture {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub label: String,
    pub universe: u16,
    pub address: u16,
    pub profile: String,
}
impl Fixture {
    /// A logical channel may exist before a physical address is assigned.
    pub fn unassigned(&self) -> bool {
        self.universe == 0 && self.address == 0
    }
    pub fn slots(&self) -> Result<Vec<&str>> {
        let slots = match self.profile.as_str() {
            "Dimmer" => vec!["intensity"],
            "RGB" => vec!["red", "green", "blue"],
            "RGBW" => vec!["red", "green", "blue", "white"],
            "IRGB" => vec!["intensity", "red", "green", "blue"],
            "Mover" => vec![
                "intensity",
                "red",
                "green",
                "blue",
                "pan",
                "pan.fine",
                "tilt",
                "tilt.fine",
                "zoom",
                "focus",
                "shutter",
                "strobe",
            ],
            s => s.split(',').collect(),
        };
        let mut seen = BTreeSet::new();
        for p in &slots {
            if p.is_empty()
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
                || !seen.insert(p)
                || p.strip_suffix(".fine").is_some_and(|base| {
                    base.is_empty() || base.ends_with(".fine") || !slots.contains(&base)
                })
            {
                return Err(
                    "Invalid profile. Use unique lowercase parameter names and matching coarse slots"
                        .into(),
                );
            }
        }
        Ok(slots)
    }
    /// None means the device has no light output. Custom multifunction
    /// shutter channels need a verified open byte before they can be used.
    pub fn locate(&self) -> Option<Locate> {
        let slots = self.slots().ok()?;
        if self.unassigned()
            || !slots.iter().any(|s| {
                matches!(
                    *s,
                    "intensity" | "red" | "green" | "blue" | "white" | "amber"
                )
            })
        {
            return None;
        }
        let shutter = slots.contains(&"shutter");
        let open = match (self.model.as_str(), self.profile.as_str()) {
            // Martin MAC 250 Krypton manual p.32: open 20–49. 255 is lamp off!
            ("Mac 250 Krypton 16B", _) => Some(32),
            // Ion Xe's Betopper profile uses the same full-open shutter as
            // the operator's working 100% setting. Match its exact slot map.
            (
                "Betopper 5ch moving",
                "pan,pan.fine,tilt,tilt.fine,positionspeed,intensity,shutter,colorwheel,gobowheel,beamfx,reserved,control",
            ) => Some(255),
            (_, "Mover") => Some(255),
            _ => None,
        };
        Some(Locate { shutter, open })
    }
    pub fn home(&self) -> Result<Values> {
        let mut v = Values::from([("intensity".into(), 0.)]);
        for p in self.slots()? {
            if !p.ends_with(".fine") {
                v.insert(
                    p.into(),
                    match p {
                        "red" | "green" | "blue" => 100.,
                        "pan" | "tilt" => 50.,
                        _ => 0.,
                    },
                );
            }
        }
        Ok(v)
    }
}
#[derive(Clone, Copy, Serialize)]
pub struct Locate {
    pub shutter: bool,
    pub open: Option<u8>,
}
impl Locate {
    pub fn levels(self, custom: Option<u8>) -> Result<Values> {
        let mut v = Values::from([("intensity".into(), 100.)]);
        if self.shutter {
            let byte = self
                .open
                .or(custom)
                .ok_or("Enter the shutter-open DMX value for this fixture")?;
            v.insert("shutter".into(), f64::from(byte) * 100. / 255.);
        }
        Ok(v)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Patch {
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub definitions: Map<String, definition::Imported>,
    pub fixtures: Map<u32, Fixture>,
    pub groups: Map<u32, Vec<u32>>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub group_names: Map<u32, String>,
    pub routes: Map<u16, u16>,
}
impl Patch {
    pub fn validate(&self) -> Result<()> {
        for (model, imported) in &self.definitions {
            let placeholder = Fixture {
                model: String::new(),
                label: String::new(),
                universe: 0,
                address: 0,
                profile: String::new(),
            };
            let (compiled, _) = imported.definition.compile(&imported.mode, placeholder)?;
            if &compiled.model != model {
                return Err("Mismatched definition key".into());
            }
        }
        let mut occupied = BTreeSet::new();
        let mut mapped = Map::new();
        for (&id, f) in &self.fixtures {
            let footprint = f.slots()?.len();
            if id != 0 && f.unassigned() && footprint <= 512 {
                continue;
            }
            let end = f.address as usize + footprint;
            let u = self.output(f.universe);
            if id == 0
                || !(1..=63999).contains(&f.universe)
                || !(1..=63999).contains(&u)
                || f.address == 0
                || end > 513
            {
                return Err(format!("Channel {id} outside DMX range"));
            }
            if mapped
                .insert(u, f.universe)
                .is_some_and(|old| old != f.universe)
            {
                return Err("Output universe collision".into());
            }
            for slot in f.address as usize..end {
                if !occupied.insert((u, slot)) {
                    return Err(format!("Overlap on {u}/{slot}"));
                }
            }
        }
        if self
            .group_names
            .iter()
            .any(|(id, name)| !self.groups.contains_key(id) || name.chars().count() > 120)
        {
            return Err("Group names must reference a group and fit in 120 characters".into());
        }
        for ids in self.groups.values() {
            if ids.is_empty()
                || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
                || ids.iter().any(|id| !self.fixtures.contains_key(id))
            {
                return Err("Groups require unique patched channels".into());
            }
        }
        Ok(())
    }
    pub fn output(&self, u: u16) -> u16 {
        self.routes.get(&u).copied().unwrap_or(u)
    }
    pub fn add(&mut self, first: u32, count: u16, mut f: Fixture) -> Result<()> {
        if !(1..=512).contains(&count) {
            return Err("Count must be 1–512".into());
        }
        let size = f.slots()?.len();
        let mut next = self.clone();
        for i in 0..count {
            let id = first.checked_add(i.into()).ok_or("Channel overflow")?;
            if next.fixtures.insert(id, f.clone()).is_some() {
                return Err(format!("Channel {id} already patched"));
            }
            if size > 512 || f.address > 512 {
                return Err("Address out of range".into());
            }
            if !f.unassigned() {
                f.address += size as u16;
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn select(&self, s: &str, current: &[u32]) -> Result<Vec<u32>> {
        let lower = s
            .to_lowercase()
            .replace([',', '+'], " + ")
            .replace('-', " - ");
        let mut tokens = lower.split_whitespace().peekable();
        let mut ids = if matches!(tokens.peek(), None | Some(&"+") | Some(&"-")) {
            current.to_vec()
        } else {
            vec![]
        };
        let mut included: BTreeSet<_> = ids.iter().copied().collect();
        let mut remove = false;
        while let Some(t) = tokens.next() {
            let members = match t {
                "+" | "-" => {
                    remove = t == "-";
                    if tokens.peek().is_none() {
                        return Err("Missing channel".into());
                    }
                    continue;
                }
                "all" => self.fixtures.keys().copied().collect(),
                "group" => self
                    .groups
                    .get(&number(tokens.next())?)
                    .ok_or("Unknown group")?
                    .clone(),
                _ => {
                    let start = number(Some(t))?;
                    let end = if tokens.next_if_eq(&"thru").is_some() {
                        number(tokens.next())?
                    } else {
                        start
                    };
                    if end < start || u64::from(end - start) >= self.fixtures.len() as u64 {
                        return Err("Invalid channel range".into());
                    }
                    (start..=end).collect()
                }
            };
            for id in members {
                if !self.fixtures.contains_key(&id) {
                    return Err(format!("Unpatched channel {id}"));
                }
                if remove {
                    included.remove(&id);
                } else if included.insert(id) {
                    ids.push(id)
                }
            }
            if remove {
                ids.retain(|id| included.contains(id));
            }
        }
        if ids.is_empty() {
            return Err("Select patched channels".into());
        }
        Ok(ids)
    }
}
fn number(s: Option<&str>) -> Result<u32> {
    s.and_then(|s| s.parse().ok())
        .ok_or("Expected channel or group number".into())
}
pub fn level(s: &str) -> Result<f64> {
    s.parse()
        .ok()
        .filter(|n| (0.0..=100.).contains(n))
        .ok_or("Expected 0–100 percent".into())
}
pub mod automation;
