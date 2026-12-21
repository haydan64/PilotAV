# Delivery order
The [full specification](requirements.md) defines scope. See README for verified functionality.
1. Authoritative lighting desk, local access, patch and command workflow.
2. Output commissioning, cues, parameter tracks and recovery.
3. Extended editing, timecode, device adapters, magic surfaces and configuration exchange.
4. Playback and Capture processes, authenticated pairing, routing, media sync and endpoint telemetry.
5. Standby replication and independent Witness quorum with partition tests before automatic failover.
6. Verified updates, optional remote services and field qualification.

## Current limitations

- Lighting is the working vertical slice. Profile imports, arbitrary home and range definitions, multi-part fixture editing, RDM and physical USB interfaces are pending. The Mover slot order is illustrative and must match the actual fixture personality before use.
- Cue numbers are unsigned integers. Blind editing covers recorded cue parameters. Editing active timeline clips can affect live output. Pause or disarm first. Clip undo is limited to 40 timeline edits. There is no full key selection canvas, distributed chase, external timecode or independent blind timeline buffer.
- Manual save history is bounded. Cross-show export and reference remapping are pending.
- HTTP polling uses revision and frame numbers to skip unchanged payloads. Rendering and edits use a shared lock. The 25 ms target period is best effort. Large rigs, multiple writers and disk pressure require profiling and stress testing. There is no hard real-time guarantee.
- Operator and viewer accounts are shared roles. Kiosk access, per-person audit trails, hardened login throttling and remote endpoint telemetry and persistent logs remain pending.
- File playback, projected main clock, local display, cache synchronization and named routes are implemented. See [Playback](playback.md) for adapter requirements and limits. Capture, Witness, discovery, advanced display management, OSC/MIDI, redundancy, update services and cloud integrations are unimplemented. The color strip and DMX monitor are basic rehearsal aids. There is no 3D venue renderer.
- The note timeline HTML informed the console design. Prototype 3 was unavailable in this checkout and the supplied files.
