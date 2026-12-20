use pilotav_lighting::{automation::*, *};
fn rig() -> Show {
    let mut s = Show::default();
    s.patch
        .add(
            21,
            8,
            Fixture {
                universe: 1,
                address: 1,
                label: "Side".into(),
                profile: "RGB".into(),
            },
        )
        .unwrap();
    for (&id, f) in &s.patch.fixtures {
        s.base.insert(id, f.home().unwrap());
    }
    s
}
#[test]
fn full_snapshots() {
    let mut s = rig();
    let ids = s.command("21 Thru 28 - 22 At 75", &[], "A").unwrap();
    s.record("A", 1, &ids, String::new(), 2., 4.).unwrap();
    s.command("21 Out", &[], "A").unwrap();
    s.command("record 2", &[22], "A").unwrap();
    assert_eq!(s.sheets["A"][&2].look.len(), 8);
    assert_eq!(s.sheets["A"][&1].look.len(), 7);
    s.command("Next Cue", &[], "A").unwrap();
    s.tick(1.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 0.);
    s.tick(3.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 37.5);
    s.tick(2.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 75.);
}
fn clip(start: f64, length: f64, value: f64) -> Clip {
    Clip {
        start,
        length,
        offset: 0.,
        keys: [(
            "intensity".into(),
            vec![
                Key {
                    time: 0.,
                    value,
                    curve: Curve::Linear,
                },
                Key {
                    time: 10.,
                    value: 0.,
                    curve: Curve::Hold,
                },
            ],
        )]
        .into(),
    }
}
#[test]
fn trim_overwrite_priority() {
    let mut s = rig();
    s.patch.groups.insert(1, vec![21]);
    let mut tr = Track {
        target: "Group 1".into(),
        clips: vec![clip(0., 10., 100.)],
    };
    tr.overwrite(clip(2., 3., 0.));
    assert_eq!(tr.clips.len(), 3);
    assert_eq!(tr.clips[2].offset, 5.);
    s.timelines.push(Timeline {
        name: "Top".into(),
        playing: true,
        tracks: vec![tr],
        ..Default::default()
    });
    s.timelines.push(Timeline {
        name: "Base".into(),
        playing: true,
        tracks: vec![Track {
            target: "22".into(),
            clips: vec![clip(0., 10., 100.)],
        }],
        ..Default::default()
    });
    s.tick(3.);
    assert_eq!(s.evaluate().0[&22]["intensity"], 70.);
    s.patch.groups.insert(1, vec![22, 21]);
    s.validate().unwrap();
    assert_eq!(s.evaluate().0[&22]["intensity"], 0.);
    assert!(s.command("22 full", &[], "A").is_err());
    s.tick(3.);
    assert_eq!(s.evaluate().0[&22]["intensity"], 40.);
    s.tick(5.);
    assert!(s.evaluate().1.is_empty());
}
#[test]
fn marker_pause_loop_next() {
    let mut t = Timeline {
        playing: true,
        markers: vec![
            Marker {
                time: 1.,
                number: 1.,
                pause: true,
                repeat: true,
            },
            Marker {
                time: 4.,
                number: 2.,
                pause: true,
                repeat: false,
            },
        ],
        ..Default::default()
    };
    t.advance(1.1, false);
    assert!(!t.playing);
    assert_eq!(t.position, 1.);
    t.playing = true;
    t.advance(3.5, false);
    assert_eq!(t.position, 1.5);
    t.advance(0., true);
    assert_eq!(t.position, 4.);
    assert!(!t.playing);
}

#[test]
fn nested_relative_time_and_cycles() {
    let mut s = rig();
    let mut outer = clip(4., 5., 0.);
    outer.keys.clear();
    outer.offset = 1.;
    s.timelines = vec![
        Timeline {
            name: "Main".into(),
            playing: true,
            position: 6.,
            tracks: vec![Track {
                target: "@Song".into(),
                clips: vec![outer.clone()],
            }],
            ..Default::default()
        },
        Timeline {
            name: "Song".into(),
            tracks: vec![Track {
                target: "21".into(),
                clips: vec![clip(0., 10., 100.)],
            }],
            ..Default::default()
        },
    ];
    s.validate().unwrap();
    assert_eq!(s.evaluate().0[&21]["intensity"], 70.);
    assert!(s.command("21 Out", &[], "A").is_err());
    s.timelines[1].tracks.push(Track {
        target: "@Main".into(),
        clips: vec![outer],
    });
    assert!(s.validate().is_err());
}
