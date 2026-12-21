use super::*;
pub type Frames = Map<u16, Vec<u8>>;

impl Patch {
    pub fn render(&self, look: &Look) -> Frames {
        let mut frames = Frames::new();
        for (id, f) in &self.fixtures {
            if f.unassigned() {
                continue;
            }
            let frame = frames
                .entry(self.output(f.universe))
                .or_insert_with(|| vec![0; 512]);
            let slots = f.slots().expect("validated patch");
            let v = &look[id];
            let master = if slots.contains(&"intensity") {
                1.
            } else {
                v["intensity"] / 100.
            };
            let wide: BTreeSet<_> = slots
                .iter()
                .filter_map(|s| s.strip_suffix(".fine"))
                .collect();
            for (i, &name) in slots.iter().enumerate() {
                let param = name.strip_suffix(".fine").unwrap_or(name);
                let scale = if matches!(
                    definition::cell_attribute(param),
                    "red"
                        | "green"
                        | "blue"
                        | "white"
                        | "amber"
                        | "uv"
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
                ) {
                    if let Some((cell, _)) = param.split_once('.')
                        && definition::cell_attribute(param) != param
                        && slots
                            .iter()
                            .any(|s| s.strip_suffix(".intensity") == Some(cell))
                    {
                        1.
                    } else {
                        master
                    }
                } else {
                    1.
                };
                let scale = if param.ends_with(".intensity")
                    && definition::cell_attribute(param) == "intensity"
                {
                    master
                } else {
                    scale
                };
                let value = v[param] * scale / 100.;
                frame[f.address as usize - 1 + i] = if name != param {
                    (value * 65535.).round() as u16 as u8
                } else if wide.contains(param) {
                    ((value * 65535.).round() as u16 >> 8) as u8
                } else {
                    (value * 255.).round() as u8
                };
            }
        }
        frames
    }
}
pub fn sacn(cid: [u8; 16], u: u16, seq: u8, priority: u8, slots: &[u8]) -> [u8; 638] {
    let mut b = [0; 638];
    b[..16].copy_from_slice(b"\0\x10\0\0ASC-E1.17\0\0\0");
    for pos in [16, 38, 115] {
        b[pos..pos + 2].copy_from_slice(&(0x7000u16 + 638 - pos as u16).to_be_bytes())
    }
    b[21] = 4;
    b[22..38].copy_from_slice(&cid);
    b[43] = 2;
    b[44..51].copy_from_slice(b"PilotAV");
    b[108] = priority;
    b[111] = seq;
    b[113..115].copy_from_slice(&u.to_be_bytes());
    b[117..125].copy_from_slice(&[2, 0xa1, 0, 0, 0, 1, 2, 1]);
    b[126..].copy_from_slice(slots);
    b
}
pub fn artnet(port_address: u16, seq: u8, slots: &[u8]) -> [u8; 530] {
    let mut b = [0; 530];
    b[..12].copy_from_slice(b"Art-Net\0\0\x50\0\x0e");
    b[12] = seq;
    b[14..16].copy_from_slice(&port_address.to_le_bytes());
    b[16] = 2;
    b[18..].copy_from_slice(slots);
    b
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping() {
        let mut p = Patch::default();
        p.routes.insert(1, 300);
        let f = Fixture {
            model: String::new(),
            label: "Front".into(),
            address: 508,
            universe: 1,
            profile: "red,green,blue,pan,pan.fine".into(),
        };
        assert!(p.add(1, 2, f.clone()).is_err());
        assert!(p.fixtures.is_empty());
        p.add(1, 1, f.clone()).unwrap();
        assert!(p.add(2, 1, f.clone()).is_err());
        let mut v = f.home().unwrap();
        v.insert("intensity".into(), 75.);
        let frames = p.render(&Look::from([(1, v)]));
        assert_eq!(&frames[&300][507..], &[191, 191, 191, 128, 0]);
        let b = sacn([3; 16], 300, 42, 100, &frames[&300]);
        assert_eq!(&b[16..18], &[0x72, 0x6e]);
        assert_eq!(&b[111..115], &[42, 0, 1, 44]);
        assert_eq!(b[633], 191);
        let a = artnet(300, 1, &frames[&300]);
        assert_eq!(&a[14..18], &[44, 1, 2, 0]);
        assert_eq!(a[525], 191);
    }
}
