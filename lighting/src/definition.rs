//! Portable, explicitly versioned definitions. Compile only modes whose
//! behavior is representable by the existing ordered-slot renderer.
use super::{BTreeSet, Deserialize, Fixture, Result, Serialize, Values};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub version: u8,
    pub manufacturer: String,
    pub model: String,
    pub modes: Vec<Mode>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub name: String,
    pub footprint: u16,
    pub parameters: Vec<Parameter>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub name: String,
    pub coarse: u16,
    pub fine: Option<u16>,
    pub initial: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<NamedRange>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedRange {
    pub name: String,
    pub low: u16,
    pub high: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical: Option<[f64; 2]>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Imported {
    pub mode: String,
    pub definition: Definition,
}

pub fn cell_attribute(name: &str) -> &str {
    if let Some((cell, attr)) = name.split_once('.')
        && cell.strip_prefix("cell").is_some_and(|id| {
            id.parse::<u16>()
                .is_ok_and(|n| (1..=512).contains(&n) && n.to_string() == id)
        })
    {
        attr
    } else {
        name
    }
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control)
}

impl Definition {
    pub fn compile(&self, mode: &str, mut fixture: Fixture) -> Result<(Fixture, Values)> {
        if self.version != 1
            || !valid_name(&self.manufacturer)
            || !valid_name(&self.model)
            || !(1..=64).contains(&self.modes.len())
        {
            return Err(
                "Expected a version 1 fixture definition with manufacturer, model and 1-64 modes"
                    .into(),
            );
        }
        let mut names = BTreeSet::new();
        for m in &self.modes {
            if !valid_name(&m.name) || !names.insert(m.name.trim().to_lowercase()) {
                return Err("Use distinct mode names".into());
            }
        }
        let selected = self
            .modes
            .iter()
            .find(|m| m.name == mode)
            .ok_or("Missing fixture mode")?;
        fixture.profile = selected.profile()?;
        fixture.model = format!("{} {} ({})", self.manufacturer, self.model, selected.name);
        let mut values = fixture.home()?;
        for p in &selected.parameters {
            if let Some(initial) = p.initial {
                if !(0.0..=100.0).contains(&initial) {
                    return Err("Initial levels must be percentages from 0 through 100".into());
                }
                values.insert(p.name.clone(), initial);
            }
        }
        Ok((fixture, values))
    }
}

impl Mode {
    fn profile(&self) -> Result<String> {
        if !(1..=512).contains(&self.footprint)
            || self.parameters.len() > usize::from(self.footprint)
        {
            return Err("Invalid mode footprint".into());
        }
        let mut slots = vec![String::new(); self.footprint.into()];
        let mut names = BTreeSet::new();
        for p in &self.parameters {
            if !matches!(
                cell_attribute(&p.name),
                "intensity"
                    | "red"
                    | "green"
                    | "blue"
                    | "white"
                    | "amber"
                    | "lime"
                    | "cyan"
                    | "magenta"
                    | "yellow"
                    | "bluegreen"
                    | "lightblue"
                    | "warmwhite"
                    | "coolwhite"
                    | "mint"
                    | "pink"
                    | "orange"
                    | "uv"
                    | "pan"
                    | "tilt"
                    | "focus"
                    | "zoom"
                    | "iris"
                    | "shutter"
            ) {
                return Err(format!(
                    "Unsupported parameter {}. Only continuous controls can be imported",
                    p.name
                ));
            }
            if p.ranges.len() > 512
                || p.ranges.iter().any(|r| {
                    !valid_name(&r.name) || r.low > r.high || (p.fine.is_none() && r.high > 255)
                })
                || p.ranges.windows(2).any(|w| w[0].high >= w[1].low)
            {
                return Err("Use ordered, non-overlapping named DMX ranges".into());
            }
            if !names.insert(&p.name) || p.coarse == 0 || p.coarse > self.footprint {
                return Err("Repeated parameter or invalid coarse address".into());
            }
            let i = usize::from(p.coarse - 1);
            if !slots[i].is_empty() {
                return Err("Overlapping parameter".into());
            }
            slots[i] = p.name.clone();
            if let Some(fine) = p.fine {
                if fine == 0 || fine > self.footprint || !slots[usize::from(fine - 1)].is_empty() {
                    return Err("Fine address must be free and inside the footprint".into());
                }
                slots[usize::from(fine - 1)] = format!("{}.fine", p.name);
            }
        }
        if slots.iter().any(String::is_empty) {
            return Err("All mode slots must be defined".into());
        }
        Ok(slots.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Look, Patch};

    fn sample() -> Definition {
        serde_json::from_str(include_str!("../../docs/example-fixture.json")).unwrap()
    }
    fn fixture() -> Fixture {
        Fixture {
            model: String::new(),
            label: "Test".into(),
            universe: 1,
            address: 508,
            profile: String::new(),
        }
    }
    #[test]
    fn mode_preserves_position_when_color_changes() {
        let (f, mut v) = sample().compile("RGB Pan", fixture()).unwrap();
        assert_eq!(f.profile, "red,green,blue,pan,pan.fine");
        let mut patch = Patch::default();
        patch.add(1, 1, f).unwrap();
        v.insert("intensity".into(), 100.);
        v.insert("red".into(), 0.);
        let frame = patch.render(&Look::from([(1, v)]));
        assert_eq!(&frame[&1][507..], &[0, 255, 255, 64, 0]);
    }
    #[test]
    fn cells_obey_master_and_ranges_survive() {
        let mut d = sample();
        for (i, p) in d.modes[0].parameters.iter_mut().enumerate() {
            p.name = format!("cell{}.red", i + 1);
            p.initial = Some(100.);
        }
        let (f, mut values) = d.compile("RGB", fixture()).unwrap();
        values.insert("intensity".into(), 50.);
        values.insert("cell2.red".into(), 0.);
        let mut patch = Patch::default();
        patch.add(1, 1, f).unwrap();
        assert_eq!(
            &patch.render(&Look::from([(1, values)]))[&1][507..510],
            &[128, 0, 128]
        );
        d.modes[0].parameters[0].ranges = vec![NamedRange {
            name: "bad".into(),
            low: 1,
            high: 256,
            physical: None,
        }];
        assert!(d.compile("RGB", fixture()).is_err());
        d.modes[0].parameters[0].name = "cell1.reset".into();
        d.modes[0].parameters[0].ranges.clear();
        assert!(d.compile("RGB", fixture()).is_err());
    }
    #[test]
    fn unsafe_or_ambiguous_modes_fail_closed() {
        let mut d = sample();
        for fine in [None, Some(3), Some(4), Some(6)] {
            d.modes[1].parameters[3].fine = fine;
            assert!(d.compile("RGB Pan", fixture()).is_err());
        }
        let mut d = sample();
        d.modes[0].parameters[0].name = "reset".into();
        assert!(d.compile("RGB", fixture()).is_err());
        d.modes[0].name = "rgb pan".into();
        assert!(d.compile("RGB Pan", fixture()).is_err());
    }
}
