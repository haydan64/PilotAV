# Delivery order
The [full specification](requirements.md) defines scope. The [concert review](concert-review.md) maps all 41 sections to working features and gaps. See README for verified functionality.
1. Authoritative lighting desk, local access, patch and command workflow.
2. Output commissioning, cues, parameter tracks and recovery.
3. Extended editing, timecode, device adapters, magic surfaces and configuration exchange.
4. Playback and Capture processes, authenticated pairing, routing, media sync and endpoint telemetry.
5. Standby replication and independent Witness quorum with partition tests before automatic failover.
6. Verified updates, optional remote services and field qualification.

## Native import milestone

The Windows GNU build includes the GDTF importer and offline Ion converters in the Show Engine. Installer assembly, verification, protocol harnesses and benchmarks use Node on the build machine. Normal operation needs only the native executables and a supported browser. See the [import limits and profile results](architecture.md#fixture-import) and [dependency review](licensing.md). The local library stays on its controller. Patched definitions travel in version 2 shows.

Next, compare more fixture manuals against exported modes, especially multifunction moving heads and pixel arrays. Preserve rejection of ambiguous controls. Check macOS camera bridging, Linux V4L2 and clean installations on both platforms before distribution.

## Output reliability branch verification

| Area | Evidence | Remaining boundary |
| --- | --- | --- |
| Lighting transport | Windows GNU unit and unicast loopback tests | Physical arbitration, multicast networks and certification untested |
| Controlled shutdown | Armed stdin shutdown verifies three termination packets and process exit | Platform signal delivery, abrupt failure and unresponsive HTTP clients need separate tests |
| Remote playback | Headless managed Windows player, pairing, stop acknowledgement and stale start rejection | No hardware confirmation. Network partitions retain configured grace and fade |
| Fixture definitions | Native GDTF library and patch preview, multi-mode JSON, cell references, split slots, physical and named ranges, archive round trip | Expand manufacturer verification, switching and nested geometries |
| Archive recovery | Corrupt primary and unreadable autosave regressions | Recovery on disk exhaustion and power failure unverified |
| Hosted checks | Workflow defined for Windows GNU, Linux and macOS | Hosted jobs have not been observed on this branch |

Before the dedicated worker, the debug workload in node tools/loopback.cjs --profile measured median full-state times of 14.42, 69.84 and 164.46 ms at 100, 500 and 1,000 fixtures respectively after revision snapshot sharing. The largest run recorded five engine intervals of at least 50 ms and a peak lock wait of 35.37 ms. Before sharing snapshots the largest run measured 165.29 ms and three late intervals. These single runs do not demonstrate a throughput improvement. The worker now runs without the editor lock.

### Concert timing checks

Windows GNU release on localhost, `node tools/loopback.cjs --release --profile --wire --seconds 30`. Four clients repeatedly requested full state in batches with a 50 ms pause and one show save per rig. Each row measures interarrival time for universe 1 at the receiver. Missed periods come from the sender. Receiver scheduling can also affect the gaps.

| Fixtures | Mean gap (ms) | p95 (ms) | Max (ms) | Missed periods |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 25.00 | 26.94 | 30.81 | 0 |
| 500 | 25.04 | 33.72 | 68.64 | 2 |
| 1,000 | 25.02 | 37.59 | 58.52 | 2 |

A repeat with only one state encoder gave 0, 5 and 0 missed periods respectively and maximum gaps of 30.17, 103.32 and 43.04 ms. The change was discarded. Single runs cannot isolate the cause. Profile worker evaluation, wake-up delays and receiver scheduling separately under sustained load.

In two separate muted Edge runs with the editor blocked for 1.2 seconds, `tools/concert.test.cjs` decoded all nine requested 30 fps frames exactly on paused seeks. During playback the decoded image trailed the latest sampled DMX ramp by roughly 0.2 to 2.2 frames including measurement delay. This synthetic intra-frame clip does not establish frame lock. Repeat with long-GOP show media, audio and external display timing before relying on synchronization in production.

## Current limitations

- Lighting is the working vertical slice. JSON and in-app GDTF import remain experimental. Keep vendor source files. Nested geometry reference expansion, physical calibration, multipart editing, RDM and physical USB interfaces are pending. The Mover slot order is illustrative and must match the actual fixture personality before use.
- Cue numbers are unsigned integers. Blind editing covers recorded cue parameters and a local single-clip key draft. Editing active timeline clips can affect live output. Release or disarm first. Pause retains ownership. Clip undo is limited to 40 timeline edits. Key selection is limited to one parameter lane. Distributed chase, external timecode and persistent multi-clip blind staging are pending.
- Manual save history is bounded. Cross-show export and reference remapping are pending.
- HTTP polling uses revision and frame numbers to skip unchanged payloads. The lighting worker owns evaluation and transmission independently of the editor. Snapshot preparation, allocation and system scheduling still require profiling. The 25 ms target period is best effort. Large rigs, multiple writers and disk pressure require profiling and stress testing. There is no hard real-time guarantee.
- Operator and viewer accounts are shared roles. Kiosk access, per-person audit trails, hardened login throttling and remote endpoint telemetry and persistent logs remain pending.
- File playback, projected main clock, local display, cache synchronization and named routes are implemented. See [Playback](playback.md) for adapter requirements and limits. Capture, Witness, discovery, advanced display management, OSC/MIDI, redundancy, update services and cloud integrations are unimplemented. The color strip and DMX monitor are basic rehearsal aids. There is no 3D venue renderer.
- The note timeline HTML informed the console design. Prototype 3 was unavailable in this checkout and the supplied files.
