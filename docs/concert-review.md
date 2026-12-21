# Concert programming review

This is a gap review of [the 41-section specification](requirements.md) against the [roadmap](roadmap.md) on the output reliability branch. A working path is evidence of an implementation, not certification for a show.

| Section | Working path | Next gap or boundary |
| --- | --- | --- |
| 1 Environment | Rust workspace, Windows GNU, dependency check | Repeat builds on Linux and macOS |
| 2 Browser | Native JavaScript and revision polling | Reconnect and stale-session rehearsals |
| 3 Interface | Dark console, square lanes, compact mode | Keyboard focus and narrow-screen review |
| 4 Engines | Show worker and paired Playback renderer | Capture and Witness deferred |
| 5 Persistence | Versioned ZIP, history, autosave and backup | Power-loss and full-disk fault injection |
| 6 Exchange | Ion CSV and normalized profile import | Cross-show object selection and ID remapping |
| 7 Patch | Slots, cells, split fine slots, ranges, modes, simple geometry references | Nested references, switching, physical calibration |
| 8 Groups | Ordered membership and live group targets | Large-scale organization and spatial tools |
| 9 Lighting output | sACN, PAP, universe overrides, Art-Net | Physical arbitration, USB and RDM |
| 10 Command line | Selections, levels, cue commands | Broader console vocabulary and field feedback |
| 11 Programming | Blind cue snapshots and local blind clip keys | Multi-clip persistent blind workspace |
| 12 Cues | Full snapshots, exclusion, delay and fade | Cue-sheet timeline view |
| 13 Timeline | Track filter, compact lanes, zoom, markers, batch edits | More track types and arbitrary heights |
| 14 Clips | Trim, split, move, duplicate, multi-copy | Batch drag across different target layouts |
| 15 Parameters | Expand, split curves, explicit cell attributes | Cell groups and calibrated color UI |
| 16 Keys | Point selection, Shift ranges, nudge and paste preview | Cross-parameter selection and remapping |
| 17 Brushes | Editable effect layers, key painting and presets | Broader effects and ordering options |
| 18 Timeline cues | Markers, pause, next and loop | Physical control surface rehearsals |
| 19 Nesting | Relative time, offsets and cycle rejection | Deeply nested editing and resource limits |
| 20 Ownership | Priority order and per-parameter inspector | Trace all contributing source values |
| 21 Sync | Shared clock, seek generation, selectable frame rates and drop-frame labels | External timecode, variable frame rate and display latency |
| 22 Video | File playback, canvas compositing and decoded frames | Real concert footage and decoder stress |
| 23 Inputs and outputs | Local display and named Playback outputs | Capture sources and hardware qualification |
| 24 Output automation | Clip opacity, fades and OBS source automation | Broader output parameter automation |
| 25 Audio | Media volume, fades and PCM worklet | End-to-end speaker latency and drift |
| 26 Routing | Local named routes and validation | Full programmable matrix |
| 27 Media | External files and cache synchronization | Large-library recovery and offline relinking |
| 28 Pairing | Manual authenticated links | Automatic discovery |
| 29 Loss | Grace, fade and remote stop acknowledgement | Partition and reconnection drills |
| 30 Displays | Window and fullscreen playback | Hardware display assignment and recovery |
| 31 Magic | Sheets, fixture controls and palettes | Complete board and page workflows |
| 32 OSC and MIDI | Deferred | Input and output adapters |
| 33 Sandbox | Output gate, rehearsal preview, DMX monitor | Remote loss windows and venue visualizer |
| 34 Users | Operator and viewer sessions, revision checks | Individual accounts, kiosk and audit history |
| 35 Redundancy | Deferred | Witness, replication and partition-safe failover |
| 36 Status | Timing counters, transport and ownership | Persistent diagnostics and endpoint health |
| 37 Updates | Local packaging | Verified update channel deferred |
| 38 Cloud | Deferred | Optional fleet functionality |
| 39 Reliability | Independent lighting thread, simulated stress | Deadline misses and long-duration media testing |
| 40 Verification | Rust, JS, browser and loopback | Cross-platform field and physical tests |
| 41 Process | Local incremental commits, documentation, license audit | Hosted checks require a separately authorized push |

## Operator workflow

- Filter lighting tracks by fixture number, label, group text or lane number. Compact reduces lighting header height and keeps graph lanes full size. Priority follows the underlying lane order.
- Ctrl/Cmd-click saved lighting clips to toggle selection. Copy the selection and paste at the playhead on the same targets, or move it there. Relative spacing is preserved. Batch edits reject collisions and undo together. The normal inspector edits the last clip only. Single-clip paste uses its Start field.
- Expand an individual curve. Ctrl/Cmd-click points or Shift-click an endpoint. Shift-drag a time range on the curve. Left and right nudge by one show frame, up and down by one percentage point. Shift multiplies the step by ten. Ctrl/Cmd+C copies points. Hold Ctrl/Cmd and move over the matching curve to preview the replacement interval. Ctrl/Cmd+V commits it. Escape clears the graph selection and point clipboard. Alt bypasses snapping when dragging a key.
- The From and To controls use local source seconds. Shift and delete edit the draft over all parameters. Apply commits the change. Normal graph edits can affect live output.
- Select one lighting clip and choose **Edit saved clip in blind**. Start from the stored clip, set draft keys and inspect the interpolated level before effects. Keep draft allows returning to the console to release transport. Store checks the source, target and revision, then rejects playing, held or previewed timelines including nested parents. Drafts are private to the current browser page and lost on reload. Store is a normal undoable timeline edit. Existing global timeline undo requires transport stopped and releases timeline ownership.

## Timecode and rehearsal

The internal clock stores clip times in seconds. Supported rates are 23.976, 24, 25, 29.97, 30, 50, 59.94 and 60. Both 29.97 and 59.94 offer drop-frame labels. Fractional rates use exact rational durations. At 29.97 DF, frame 1800 displays as `00:01:00;02` and frame 17982 as `00:10:00;00`. See [SMPTE's explanation of drop-frame numbering](https://www.smpte.org/hubfs/er1002-2017%20%282%29.pdf?hsLang=en#page=140). Skipped labels are rejected. Match the show rate to the source where possible. The timecode setting does not change the 40 Hz lighting rate, media decoder rate or display refresh.

The renderer receives the next loop or hold on the signed schedule. It limits extrapolation to that boundary and keeps looping layers alive across clock polls. Final loops whose end depends on external OBS duration still rely on the next clock update. No external timecode source was connected.

## Reproducing the checks

Use disposable builds following the repository setup. The optional browser tests need playwright-core and Edge or Chrome. Do not run two UDP tests on port 5568 at the same time.

- `node tools/soak.cjs 3600` runs a sandboxed 500-fixture release engine with two concurrent reads, group edits and repeated manual saves. Sandbox advances transport and evaluates state on demand. It does not drive the packet renderer every tick. The script finishes with a conflicting edit and save, then verifies restoration from backup after corrupting only its own temporary primary.
- `node tools/soak.cjs 1500 --wire` additionally enables localhost-only UDP and checks every received sequence and termination for five universes. Windows process CPU is cumulative seconds. Memory values are bytes. Other platforms currently omit resource sampling.
- `node tools/loopback.cjs --release --profile --wire --seconds 60` runs four concurrent readers, group effects and nested timelines. Worker phase counters are cumulative and measure wall time, including preemption. The missed-work counter counts elapsed deadlines before the previous tick finished. The remainder occurred afterward. These measurements cannot attribute scheduling delays to a specific process.
- `node tools/concert.test.cjs` exercises paired debug engines, an isolated UDP receiver and decoded frame numbers. Set TEST_MEDIA to sd, hd or fast to generate long-GOP WebM with WebCodecs. Set TEST_EDITOR to 1 for browser editing tests. TEST_EDITOR_ONLY skips UDP and playback.
- `node tools/av-loop.test.cjs 1800` runs the actual browser renderer with a simulated loopback clock, 30 fps VP8 and an independent 48 kHz WAV amplitude ramp. It decodes frame numbers from pixels and estimates audio position from waveform RMS. Playwright samples at roughly 125 ms intervals. This is a software probe. Samples from the first 500 ms and last 100 ms of each eight-second loop are counted separately. The boundary blank count includes unavailable measurements during decoder seeks or audio meter reconnection. It does not measure the duration of a physical dropout.

## Windows GNU rehearsal evidence

The Latitude reference machine was also running builds, browser tests and other development work during portions of these runs. All physical outputs were excluded. Numbers from overlapping tests should not be treated as a capacity rating.

### Four full-state readers, 60 seconds per rig

| Fixtures | Gap mean / p95 / max ms | Frame build mean ms | UDP mean ms | Missed periods during work / afterward |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 25.03 / 28.01 / 61.47 | 0.561 | 0.120 | 0 / 3 |
| 500 | 25.03 / 35.19 / 58.66 | 3.016 | 0.178 | 0 / 3 |
| 1,000 | 25.03 / 42.70 / 77.55 | 6.683 | 0.272 | 1 / 2 |

Seven frame evaluations crossed 25 ms at 1,000 fixtures. No send phase crossed 25 ms in these three runs. In a separate debug run the editor mutex was held for 1.2 seconds with four blocked readers. The measurement window recorded 37 changing frames at 25.02 ms median spacing and 27.49 ms maximum spacing.

### Mixed workload

The one-hour sandbox test started on a disposable copy of the branch's original release binary while development continued. It completed 3,162 workload cycles, 143,210 worker ticks, 252 intervals of at least 50 ms and 823 missed 25 ms periods. The maximum interval was 285.27 ms. The process used about 55.5 CPU seconds over 3,585 seconds between samples, or 1.55% of one logical core. Across 107 samples, working set peaked at 30.1 MiB. Private memory rose from 5.4 MiB to 19.1 MiB, fluctuating down to 10.9 MiB on the penultimate sample. This baseline used a separate PowerShell process to query resource counters, which adds measurement overhead. Current Windows sampling queries the child process directly. Rerun the hour on a dedicated host with the final binary.

The 25-minute wire run used the release worker with phase counters before the clock selector and repeat projection changes. At 500 fixtures, five universes and two clients it completed 1,416 read cycles and 59,821 output ticks. The receiver saw no sequence discontinuities and three termination packets per universe. Universe 1 had mean / p95 / maximum gaps of 25.09 / 32 / 281 ms. This run used an earlier monotonic timer with coarse Windows resolution. The harness now uses performance.now() for finer arrival timing. The sender itself recorded a 275.22 ms maximum interval, 250.35 ms maximum wake delay and 212 missed periods, one before the previous tick finished. Mean frame evaluation was 1.26 ms and mean UDP work 0.15 ms. Seven evaluations and one UDP phase reached 25 ms. There were 129 missed periods between elapsed seconds 1,112 and 1,209, overlapping workspace builds. No additional periods were missed between 1,305 seconds and the end. This is correlation only.

The wire engine used about 62.2 CPU seconds over 1,494 seconds between resource samples, averaging 4.2% of one logical core. Private memory went from 7.5 MiB to 18.6 MiB and peaked at 19.3 MiB in samples. Peak working set was 30.8 MiB. Private memory was roughly flat over the last five minutes. This does not exclude slower leaks. The final save and group edit at the same revision produced one conflict, followed by successful retry. The backup restored the previous group and all 500 fixtures disarmed after intentional damage to the disposable primary.

### Video and audio

The final browser suite checked nine paused seeks per clip on VP8 intra 160×90 at 30 fps, VP8 640×360 at 30 fps with a 60-frame requested GOP, VP9 1280×720 at 24 fps with a 48-frame GOP, and VP8 854×480 at 60 fps with a 30-frame GOP. All 36 decoded frame codes matched. The initial long-GOP test exposed an off-by-one error from millisecond timestamp rounding. Paused video seeks now include a half-millisecond tolerance. The suite verifies a small playing seek, pause, resume, a signed loop boundary and sandbox release. These generated clips have regular timestamps and synthetic graphics.

Before repeat projection, 30 minutes of paired audio and image decoding produced 11,654 usable samples outside loop boundaries. Estimated median audio lead was 30.5 ms and p95 absolute difference 60.0 ms, with a 145.9 ms maximum. One sample was unavailable away from boundaries and 224 of 954 boundary samples were unavailable. After adding repeat projection, an eight-minute run crossed 59 observed loops with no sampled layer removal. Median lead was 31.3 ms and p95 absolute difference 63.1 ms, with a 76.8 ms maximum across 3,117 usable samples. Two samples were unavailable away from boundaries and 22 of 249 were unavailable near boundaries. The change reduces the observed disruption at wraps. It does not demonstrate seamless looping, audio hardware synchronization or frame lock.

### Next acceptance work

1. Capture scheduler traces around missed periods in repeat runs with and without competing builds. Compare against production hardware and longer idle baselines.
2. Measure actual audio and display latency with a flash and click test. Exercise loop pre-roll and dual decoders with real variable-frame-rate, H.264 and long-GOP show files.
3. Rehearse a complete show using multiple cue sheets and nested timelines. Verify ownership, release and recovery under concurrent edits. Add persistent multi-clip blind staging and cross-lane key edits.
4. Validate GDTF mappings with authorized manufacturer profiles and extend geometry references before field use. Run separate Linux and macOS checks.

## Native fixture importer regression run

The Windows GNU release was installed in disposable directories with the executable search path empty. All three component selections matched the release binaries. Both installed engines passed the operator, archive, library and managed-browser tests applicable to their roles. Static PE import inspection found no scripting runtime in the installer, engines or camera DLL. This host retained its development tools. Repeat on a pristine Windows image, Linux and macOS before distribution.

The migrated localhost benchmark produced these short samples with four HTTP readers, a save, nested effects and 120 measured intervals per rig.

Fixtures | Mean evaluation ms | UDP interval p95 ms | Maximum UDP interval ms | Sender missed periods
---|---|---|---|---
100 | 0.35 | 25.57 | 26.31 | 0
500 | 1.59 | 26.28 | 37.45 | 0
1,000 | 3.32 | 27.15 | 29.15 | 0

With the desk deliberately locked, four blocked readers and a signed Playback clock, the final debug run received 38 frames with a median gap of 25.02 ms and maximum of 25.65 ms. An earlier run during compilation reached 59.53 ms. An eight-second mixed run missed one period. A subsequent 65-second release test at 500 fixtures completed 2,617 output ticks with zero missed periods. Universe 1 mean, p95 and maximum receiver gaps were 25.00, 26.17 and 36.95 ms. Every universe terminated three times. Peak resident memory was 28,016,640 bytes. Save conflicts, backup recovery and disarmed restore passed. These are regression samples and do not establish long-duration reliability.
