use pilotav_lighting::{automation::*, *};
#[test]
fn ordered_group_selection_remove_and_readd() {
    let mut s = rig();
    s.patch.groups.insert(1, vec![24, 22, 21, 23]);
    assert_eq!(
        s.patch
            .select("Group 1 + 21 - 21 Thru 22 + 22 + 21", &[])
            .unwrap(),
        [24, 23, 22, 21]
    );
    assert_eq!(
        s.patch.select("- Group 1 + 24", &[21, 22, 25]).unwrap(),
        [25, 24]
    );
}
fn rig() -> Show {
    let mut s = Show::default();
    s.patch
        .add(
            21,
            8,
            Fixture {
                model: String::new(),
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
fn locate_opens_shutter_without_lamp_commands() {
    let mut s = rig();
    let f = s.patch.fixtures.get_mut(&21).unwrap();
    f.model = "Mac 250 Krypton 16B".into();
    f.profile = "shutter,intensity,pan".into();
    let mut values = f.home().unwrap();
    values.extend(f.locate().unwrap().levels(Some(255)).unwrap());
    s.base.insert(21, values);
    assert_eq!(&s.patch.render(&s.base)[&1][..3], &[32, 255, 128]);
    let f = s.patch.fixtures.get_mut(&21).unwrap();
    f.model = "Betopper 5ch moving".into();
    let custom = f.locate().unwrap();
    assert!(custom.levels(None).is_err());
    assert_eq!(custom.levels(Some(0)).unwrap()["shutter"], 0.);
    f.profile = "blower,haze".into();
    assert!(f.locate().is_none());
    f.profile = "Dimmer".into();
    f.universe = 0;
    f.address = 0;
    assert!(f.locate().is_none());
}
#[test]
fn betopper_locate_matches_manual_full_even_with_cached_raw_byte() {
    let mut s = Show::default();
    s.patch.add(42,1,Fixture {
        model:"Betopper 5ch moving".into(),
        profile:"pan,pan.fine,tilt,tilt.fine,positionspeed,intensity,shutter,colorwheel,gobowheel,beamfx,reserved,control".into(),
        label:"Test mover".into(), universe:7, address:1,
    }).unwrap();
    let f = &s.patch.fixtures[&42];
    let mut v = f.home().unwrap();
    let profile = f.locate().unwrap();
    assert_eq!(profile.open, Some(255));
    assert_eq!(
        profile.levels(None).unwrap(),
        profile.levels(Some(100)).unwrap()
    );
    v.extend(profile.levels(Some(100)).unwrap());
    s.base.insert(42, v);
    let frame = s.patch.render(&s.base);
    assert_eq!(
        &frame[&7][..12],
        &[128, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0, 0]
    );
    s.base.get_mut(&42).unwrap().insert("intensity".into(), 0.);
    assert_eq!(&s.patch.render(&s.base)[&7][5..7], &[0, 255]);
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
        ..Default::default()
    }
}
#[test]
fn top_track_wins_only_for_parameters_it_controls() {
    let mut s = rig();
    let track = |value| Track {
        target: "21".into(),
        clips: vec![clip(0., 10., value)],
    };
    let mut lower = track(70.);
    lower.clips[0].keys.insert(
        "red".into(),
        vec![Key {
            time: 0.,
            value: 20.,
            curve: Curve::Hold,
        }],
    );
    s.timelines.push(Timeline {
        name: "Act".into(),
        playing: true,
        tracks: vec![track(40.), lower],
        ..Default::default()
    });
    s.validate().unwrap();
    let before = s.evaluate().0;
    assert_eq!(before[&21]["intensity"], 40.);
    assert_eq!(before[&21]["red"], 20.);
    s.timelines[0].tracks.swap(0, 1);
    assert_eq!(s.evaluate().0[&21]["intensity"], 70.);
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
fn master_clock_outlives_lighting_and_unlinked_obs() {
    let mut s = rig();
    s.timelines.push(Timeline {
        name: "main".into(),
        playing: true,
        tracks: vec![Track {
            target: "21".into(),
            clips: vec![clip(0.05, 8.35, 100.)],
        }],
        obs_track: Some(ObsTrack {
            start: 0.,
            clips: vec![SceneClip {
                start: 9.45,
                scene: "Intro".into(),
                sources: vec![],
            }],
        }),
        ..Default::default()
    });
    s.tick(8.);
    assert!(s.evaluate().1.contains_key(&21));
    s.tick(0.4);
    assert!(s.timelines[0].playing);
    assert!(s.evaluate().1.is_empty());
    s.tick(2.);
    assert_eq!(s.timelines[0].position, 10.4);
    assert!(s.timelines[0].playing);
    s.timelines.push(Timeline {
        name: "New master".into(),
        playing: true,
        master: true,
        ..Default::default()
    });
    s.tick(120.);
    assert!(!s.timelines[0].playing);
    assert!(s.timelines[1].playing);
    assert_eq!(s.timelines[1].position, 120.);
}
#[test]
fn master_respects_holds_and_final_loop() {
    let mut t = Timeline {
        master: true,
        playing: true,
        markers: vec![Marker {
            name: "Hold".into(),
            time: 2.,
            number: 1.,
            pause: true,
            repeat: true,
        }],
        tracks: vec![Track {
            target: "21".into(),
            clips: vec![clip(0., 5., 100.)],
        }],
        ..Default::default()
    };
    assert_eq!(t.projection_boundary(0.), Some((2., None)));
    assert_eq!(t.projection_boundary(2.), Some((5., Some(2.))));
    t.advance(10., false);
    assert!(!t.playing);
    assert_eq!(t.position, 2.);
    t.advance(0., true);
    t.advance(4., false);
    assert!(t.playing);
    assert_eq!(t.position, 3.);
    t.markers[0].repeat = false;
    t.advance(30., false);
    assert_eq!(t.position, 33.);
    assert!(t.playing);
}
#[test]
fn marker_pause_loop_next() {
    let mut t = Timeline {
        playing: true,
        markers: vec![
            Marker {
                name: String::new(),
                time: 1.,
                number: 1.,
                pause: true,
                repeat: true,
            },
            Marker {
                name: String::new(),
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
    t.advance(0., true);
    assert!(t.playing);
    assert_eq!(t.position, 1.);
    assert_eq!(t.projection_boundary(1.), Some((4., Some(1.))));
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

#[test]
fn patch_transactions_preserve_programming() {
    use patch_edit::PatchEdit::*;
    let mut s = rig();
    s.command("21 At 60", &[], "A").unwrap();
    s.command("Record 1", &[21], "A").unwrap();
    let move_to = |address, wrap| Repatch {
        universe: 1,
        address,
        wrap,
    };
    assert!(s.edit_patch(&[21, 22], &move_to(7, false)).is_err());
    assert!(s.edit_patch(&[21, 22], &move_to(510, false)).is_err());
    assert_eq!(s.patch.fixtures[&21].address, 1);
    s.edit_patch(&[22, 21], &move_to(510, true)).unwrap();
    assert_eq!(s.patch.fixtures[&22].address, 510);
    assert_eq!(s.patch.fixtures[&21].universe, 2);
    assert_eq!(s.patch.render(&s.evaluate().0)[&2][0], 153);
    assert_eq!(
        s.edit_patch(
            &[21, 22],
            &Duplicate {
                universe: 3,
                address: 1,
                first: 90,
                wrap: false
            }
        )
        .unwrap(),
        vec![90, 91]
    );
    assert_eq!(s.evaluate().0[&90]["intensity"], 0.);
    assert_eq!(s.sheets["A"][&1].look.len(), 1);
    assert!(s.edit_patch(&[90, 21], &Remove).is_err());
    assert!(s.patch.fixtures.contains_key(&90));
    s.patch.groups.insert(2, vec![91]);
    assert!(s.edit_patch(&[91], &Remove).is_err());
    s.edit_patch(&[90], &Remove).unwrap();
    assert!(!s.base.contains_key(&90));
}
#[test]
fn reject_chained_fine_attributes() {
    let mut s = rig();
    s.patch.fixtures.get_mut(&21).unwrap().profile = "pan,pan.fine,pan.fine.fine".into();
    assert!(s.patch.validate().is_err());
}

#[test]
fn late_tick_respects_every_boundary() {
    let mut t = Timeline {
        playing: true,
        markers: (1..=4)
            .map(|n| Marker {
                name: String::new(),
                time: n as f64,
                number: n as f64,
                pause: n == 3,
                repeat: false,
            })
            .collect(),
        ..Default::default()
    };
    t.advance(5., false);
    assert_eq!(t.position, 3.);
    assert!(!t.playing);
    t.position = 0.;
    t.playing = true;
    t.markers[1].repeat = true;
    t.advance(6.25, false);
    assert_eq!(t.position, 2.25);
    assert!(t.playing);
}

#[test]
fn unassigned_channels_keep_their_model_and_do_not_emit() {
    let mut s = rig();
    let mut fixture = s.patch.fixtures[&21].clone();
    fixture.model = "Wash 3ch".into();
    fixture.universe = 0;
    assert!(s.patch.add(50, 1, fixture.clone()).is_err());
    fixture.address = 0;
    s.patch.add(50, 2, fixture.clone()).unwrap();
    for i in [50, 51] {
        s.base.insert(i, fixture.home().unwrap());
    }
    s.command("50 Full", &[], "A").unwrap();
    let mut s: Show = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
    s.validate().unwrap();
    assert_eq!(s.patch.fixtures[&50].model, "Wash 3ch");
    assert_eq!(s.patch.render(&s.evaluate().0).len(), 1);
    s.edit_patch(
        &[50],
        &patch_edit::PatchEdit::Repatch {
            universe: 3,
            address: 1,
            wrap: false,
        },
    )
    .unwrap();
    assert_eq!(&s.patch.render(&s.evaluate().0)[&3][..3], &[255; 3]);
    assert!(s.patch.fixtures[&51].unassigned());
}

#[test]
fn obs_track_extends_empty_timeline_by_start_and_duration() {
    let mut s = rig();
    s.timelines.push(Timeline {
        name: "Video".into(),
        obs_track: Some(ObsTrack {
            start: 2.5,
            clips: vec![SceneClip {
                start: 2.5,
                scene: "Video".into(),
                sources: vec![],
            }],
        }),
        playing: true,
        ..Default::default()
    });
    // A separately playing child still stops after its media.
    s.timelines.push(Timeline {
        name: "Main".into(),
        master: true,
        ..Default::default()
    });
    s.tick_with_media(4., Some(("Video", 3.)));
    assert!(s.timelines[0].playing);
    s.tick_with_media(2., Some(("Video", 3.)));
    assert!(!s.timelines[0].playing);
    assert_eq!(s.timelines[0].position, 5.5);
}
#[test]
fn brush_keeps_trimmed_source_time_and_other_parameters() {
    let original = Clip {
        start: 1.,
        length: 5.,
        offset: 2.,
        keys: [(
            "red".into(),
            vec![
                Key {
                    time: 0.,
                    value: 0.,
                    curve: Curve::Linear,
                },
                Key {
                    time: 10.,
                    value: 100.,
                    curve: Curve::Linear,
                },
            ],
        )]
        .into(),
        ..Default::default()
    };
    let mut tr = Track {
        target: "21".into(),
        clips: vec![original],
    };
    tr.paint(Clip {
        start: 2.,
        length: 2.,
        offset: 0.,
        keys: [(
            "intensity".into(),
            vec![Key {
                time: 0.,
                value: 70.,
                curve: Curve::Hold,
            }],
        )]
        .into(),
        ..Default::default()
    });
    assert_eq!(tr.clips.len(), 1);
    for clip in &tr.clips {
        assert_eq!(
            sample(&clip.keys["red"], clip.offset),
            Some((clip.start + 1.) * 10.)
        );
    }
    assert_eq!(
        sample(&tr.clips[0].keys["intensity"], tr.clips[0].offset + 1.),
        Some(70.)
    );
}

#[test]
fn early_video_end_does_not_skip_later_scene() {
    let mut s = rig();
    s.timelines.push(Timeline {
        name: "Program".into(),
        playing: true,
        obs_track: Some(ObsTrack {
            start: 0.,
            clips: vec![
                SceneClip {
                    sources: vec![],
                    start: 8.,
                    scene: "Intro".into(),
                },
                SceneClip {
                    sources: vec![],
                    start: 16.,
                    scene: "Finale".into(),
                },
            ],
        }),
        ..Default::default()
    });
    s.tick_with_media(8., Some(("Program", 0.)));
    s.tick_with_media(8., Some(("Program", 2.)));
    assert_eq!(s.timelines[0].position, 16.);
    assert!(s.timelines[0].playing);
    s.tick_with_media(7., Some(("Program", 5.)));
    assert_eq!(s.timelines[0].position, 23.);
    assert!(s.timelines[0].playing);
}

#[test]
fn brush_merges_touched_clips_and_keeps_earlier_keys() {
    let mut tr = Track {
        target: "21".into(),
        clips: vec![clip(1., 4., 25.), clip(5., 4., 75.), clip(10., 1., 50.)],
    };
    let mut stroke = clip(3., 4., 40.);
    stroke.keys.get_mut("intensity").unwrap()[1].time = 4.;
    tr.paint(stroke);
    assert_eq!(tr.clips.len(), 2);
    let host = &tr.clips[0];
    assert_eq!((host.start, host.end()), (1., 9.));
    assert_eq!(
        host.keys["intensity"]
            .iter()
            .map(|k| k.time)
            .collect::<Vec<_>>(),
        [0., 2., 4., 6.]
    );
}
#[test]
fn formula_and_transitions_follow_the_underlying_look() {
    let mut s = rig();
    s.command("21 At 20", &[], "A").unwrap();
    let mut a = clip(0., 4., 100.);
    a.keys.get_mut("intensity").unwrap().truncate(1);
    a.transition.enter = 2.;
    let mut b = clip(4., 4., 0.);
    b.transition = Transition {
        cross: true,
        enter: 2.,
        exit: 2.,
        smooth: false,
    };
    let fx = Clip {
        start: 8.,
        length: 1000.,
        effects: vec![Effect {
            linked: None,
            source_offset: 0.,
            spread: 0.,
            order: EffectOrder::Forward,
            preset: "Sine".into(),
            param: "intensity".into(),
            low: 10.,
            high: 90.,
            frequency: 1.,
            phase: 0.,
            start: 0.,
            length: None,
        }],
        ..Default::default()
    };
    s.timelines.push(Timeline {
        name: "Main".into(),
        playing: true,
        tracks: vec![Track {
            target: "21".into(),
            clips: vec![a, b, fx],
        }],
        ..Default::default()
    });
    s.validate().unwrap();
    for (at, want) in [
        (0., 20.),
        (1., 60.),
        (4., 100.),
        (5., 50.),
        (7., 10.),
        (8., 10.),
        (98.5, 90.),
    ] {
        s.timelines[0].position = at;
        assert!((s.evaluate().0[&21]["intensity"] - want).abs() < 1e-6);
    }
}
#[test]
fn nested_scene_uses_parent_position_and_clip_offset() {
    let mut s = rig();
    let nested = Clip {
        start: 10.,
        length: 20.,
        offset: 1.,
        ..Default::default()
    };
    s.timelines = vec![
        Timeline {
            name: "Main".into(),
            master: true,
            tracks: vec![Track {
                target: "@Intro".into(),
                clips: vec![nested],
            }],
            ..Default::default()
        },
        Timeline {
            name: "Intro".into(),
            position: 17.,
            obs_track: Some(ObsTrack {
                start: 0.,
                clips: vec![SceneClip {
                    scene: "Logo".into(),
                    start: 4.,
                    sources: vec![],
                }],
            }),
            ..Default::default()
        },
    ];
    s.validate().unwrap();
    assert!(s.scene_at(&s.timelines[0], 12.).is_none());
    let (scene, origin) = s.scene_at(&s.timelines[0], 15.).unwrap();
    assert_eq!((&*scene.scene, origin), ("Logo", 13.));
    assert!(s.scene_at(&s.timelines[0], 30.).is_none());
    assert_eq!(s.timelines[1].position, 17.);
}

#[test]
fn library_edits_reach_all_clips_in_group_order() {
    let mut s = rig();
    s.patch.groups.insert(1, vec![24, 21, 22, 23]);
    let fx = Effect {
        preset: "Sine".into(),
        param: "red".into(),
        high: 100.,
        frequency: 1.,
        spread: 360.,
        ..Default::default()
    };
    s.effect_presets.insert(
        1,
        EffectPreset {
            name: "Ripple".into(),
            layers: vec![fx],
        },
    );
    let mut track = Track {
        target: "Group 1".into(),
        clips: vec![],
    };
    for start in [0., 5.] {
        track.paint(Clip {
            start,
            length: 4.,
            effects: vec![Effect {
                linked: Some(1),
                ..Default::default()
            }],
            ..Default::default()
        });
    }
    s.timelines.push(Timeline {
        name: "main".into(),
        playing: true,
        tracks: vec![track],
        ..Default::default()
    });
    s.validate().unwrap();
    let mut s: Show = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    s.timelines[0].playing = true;
    for high in [100., 32.] {
        s.effect_presets.get_mut(&1).unwrap().layers[0].high = high;
        for time in [0.5, 5.5] {
            s.timelines[0].position = time;
            let look = s.evaluate().0;
            assert_eq!(look[&24]["red"], high);
            assert_eq!(look[&22]["red"], 0.);
        }
    }
    s.effect_presets.get_mut(&1).unwrap().layers[0].order = EffectOrder::CenterOut;
    assert_eq!(s.evaluate().0[&21]["red"], 32.);
    s.effect_presets.clear();
    assert!(s.validate().is_err());
}
#[test]
fn paused_fade_retains_control_until_release() {
    let mut s = rig();
    s.timelines.push(Timeline {
        name: "Fade".into(),
        playing: true,
        tracks: vec![Track {
            target: "21".into(),
            clips: vec![clip(0., 10., 100.)],
        }],
        ..Default::default()
    });
    s.tick(3.);
    s.timelines[0].pause();
    s.tick(2.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 70.);
    assert_eq!(s.timelines[0].state(), "Holding");
    assert!(s.command("21 full", &[], "A").is_err());
    s.timelines[0].playing = true;
    s.tick(1.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 60.);
    s.timelines[0].release(false);
    assert_eq!(s.timelines[0].position, 4.);
    assert!(s.evaluate().1.is_empty());
    s.timelines[0].release(true);
    assert_eq!(s.timelines[0].position, 0.);
    assert_eq!(s.timelines[0].state(), "Stopped");
}
#[test]
fn mapped_priorities_are_bounded() {
    let mut s = rig();
    s.lighting.priority = Some(105);
    s.lighting.overrides.insert(2, 0);
    assert_eq!(s.lighting.effective(1, 100), 105);
    assert_eq!(s.lighting.effective(2, 100), 0);
    s.validate().unwrap();
    s.lighting.pap.insert(1, vec![100; 511]);
    assert!(s.validate().is_err());
    s.lighting.pap.insert(1, vec![201; 512]);
    assert!(s.validate().is_err());
    s.lighting.pap.insert(1, vec![0; 512]);
    s.validate().unwrap();
    s.lighting.overrides.insert(2, 201);
    assert!(s.validate().is_err());
}

#[test]
fn blind_guard_follows_holds_previews_and_nested_tracks() {
    let mut s = rig();
    for name in ["Parent", "Middle", "Child", "Independent"] {
        s.timelines.push(Timeline {
            name: name.into(),
            ..Default::default()
        });
    }
    for (i, name) in ["Middle", "Child"].iter().enumerate() {
        s.timelines[i].tracks.push(Track {
            target: format!("@{name}"),
            clips: vec![],
        });
    }
    assert!(!s.on_stage(2, None));
    assert!(s.on_stage(2, Some("Parent")));
    s.timelines[0].playing = true;
    assert!(s.on_stage(2, None));
    assert!(!s.on_stage(3, None));
    s.timelines[0].pause();
    assert!(s.on_stage(2, None));
    s.timelines[0].release(false);
    assert!(!s.on_stage(2, None));
}

#[test]
fn blind_changes_leave_called_and_later_snapshots_untouched() {
    let mut s = rig();
    s.command("21 At 80", &[], "A").unwrap();
    s.record("A", 1, &[21], "First".into(), 1., 2.).unwrap();
    s.record("A", 2, &[22], "Next".into(), 0., 0.).unwrap();
    s.command("21 Out", &[], "A").unwrap();
    s.go("A", 1).unwrap();
    s.sheets
        .get_mut("A")
        .unwrap()
        .get_mut(&1)
        .unwrap()
        .look
        .get_mut(&21)
        .unwrap()
        .insert("intensity".into(), 0.);
    s.tick(2.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 40.);
    s.tick(1.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 80.);
    s.go("A", 2).unwrap();
    assert_eq!(s.evaluate().0[&21]["intensity"], 80.);
    s.go("A", 1).unwrap();
    s.tick(3.);
    assert_eq!(s.evaluate().0[&21]["intensity"], 0.);
}

#[test]
fn timeline_zero_wins_until_release_then_returns_to_fading_underlay() {
    let mut s = rig();
    for (name, level) in [("Blackout", 0.), ("Wash", 100.)] {
        let mut c = clip(0., 10., level);
        if name == "Wash" {
            c.keys.insert(
                "red".into(),
                vec![Key {
                    time: 0.,
                    value: 42.,
                    curve: Curve::Hold,
                }],
            );
        }
        s.timelines.push(Timeline {
            name: name.into(),
            playing: true,
            tracks: vec![Track {
                target: "21".into(),
                clips: vec![c],
            }],
            ..Default::default()
        });
    }
    s.validate().unwrap();
    s.tick(2.);
    s.timelines[0].pause();
    s.tick(1.);
    let (values, owners) = s.evaluate();
    assert_eq!(values[&21]["intensity"], 0.);
    assert_eq!(owners[&21]["intensity"], "Blackout");
    assert_eq!(values[&21]["red"], 42.);
    assert_eq!(owners[&21]["red"], "Wash");
    s.timelines[0].release(false);
    let (values, owners) = s.evaluate();
    assert_eq!(values[&21]["intensity"], 70.);
    assert_eq!(owners[&21]["intensity"], "Wash");
    s.timelines[1].release(true);
    assert!(s.evaluate().1.is_empty());
}
