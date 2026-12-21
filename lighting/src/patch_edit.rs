use super::{Result, automation::Show};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum PatchEdit {
    Repatch {
        universe: u16,
        address: u16,
        wrap: bool,
    },
    Duplicate {
        first: u32,
        universe: u16,
        address: u16,
        wrap: bool,
    },
    Label {
        label: String,
    },
    Remove,
}

impl Show {
    fn check_fixtures(&self, ids: &[u32]) -> Result<()> {
        if ids.is_empty()
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
            || ids.iter().any(|id| !self.patch.fixtures.contains_key(id))
        {
            return Err("Select unique patched channels".into());
        }
        Ok(())
    }

    // Validate the entire selection before changing any display names.
    pub fn label_fixtures(&mut self, ids: &[u32], label: &str) -> Result<()> {
        self.check_fixtures(ids)?;
        for id in ids {
            self.patch.fixtures.get_mut(id).unwrap().label = label.to_owned();
        }
        Ok(())
    }

    /// Commit the complete selection or leave the show unchanged.
    pub fn edit_patch(&mut self, ids: &[u32], edit: &PatchEdit) -> Result<Vec<u32>> {
        self.check_fixtures(ids)?;
        let mut next = self.clone();
        let selected = match edit {
            PatchEdit::Label { label } => {
                next.label_fixtures(ids, label)?;
                ids.to_vec()
            }
            PatchEdit::Remove => {
                for id in ids {
                    if let Some((g, _)) = self
                        .patch
                        .groups
                        .iter()
                        .find(|(_, members)| members.contains(id))
                    {
                        return Err(format!("Channel {id} belongs to group {g}"));
                    }
                    for (sheet, cues) in &self.sheets {
                        if let Some((n, _)) = cues.iter().find(|(_, c)| c.look.contains_key(id)) {
                            return Err(format!("Channel {id} is recorded in {sheet} cue {n}"));
                        }
                    }
                    if self.calls.iter().any(|c| c.cue.look.contains_key(id)) {
                        return Err(format!("Release active cue on channel {id} first"));
                    }
                    for t in &self.timelines {
                        for tr in &t.tracks {
                            if !tr.target.starts_with('@')
                                && self.patch.select(&tr.target, &[])?.contains(id)
                            {
                                return Err(format!("Channel {id} is used by {}", t.name));
                            }
                        }
                    }
                    next.patch.fixtures.remove(id);
                    next.base.remove(id);
                    next.manual.remove(id);
                    for call in &mut next.calls {
                        call.from.remove(id);
                    }
                }
                vec![]
            }
            PatchEdit::Repatch {
                universe,
                address,
                wrap,
            }
            | PatchEdit::Duplicate {
                universe,
                address,
                wrap,
                ..
            } => {
                let (mut u, mut a) = (*universe, *address);
                if !(1..=512).contains(&a) || !(1..=63999).contains(&u) {
                    return Err("Check starting universe and address".into());
                }
                let mut out = Vec::with_capacity(ids.len());
                for (i, id) in ids.iter().enumerate() {
                    let mut f = self.patch.fixtures[id].clone();
                    let size = f.slots()?.len() as u16;
                    if a + size > 513 {
                        if !wrap || u == 63999 {
                            return Err(format!("Fixture {id} does not fit universe {u}"));
                        }
                        u += 1;
                        a = 1;
                    }
                    f.universe = u;
                    f.address = a;
                    a += size;
                    let dest = if let PatchEdit::Duplicate { first, .. } = edit {
                        let n = first.checked_add(i as u32).ok_or("Channel overflow")?;
                        if self.patch.fixtures.contains_key(&n) {
                            return Err(format!("Channel {n} already patched"));
                        }
                        next.base.insert(n, f.home()?);
                        n
                    } else {
                        *id
                    };
                    next.patch.fixtures.insert(dest, f);
                    out.push(dest);
                }
                out
            }
        };
        next.validate()?;
        *self = next;
        Ok(selected)
    }
}
