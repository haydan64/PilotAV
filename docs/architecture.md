# Runtime boundaries
The Show Engine owns one in-memory show. Browsers send versioned edits. Only the engine advances clocks, evaluates ownership and sends UDP frames. The lighting library has no HTTP or disk dependency. Keep physical output authorization outside saved show state.

Future Playback and Capture processes should communicate directly for media transport. Pair authenticated endpoints separately from discovery. A Witness must run off the controller host. Fail closed on leadership uncertainty. No automatic promotion until quorum, fencing and partition tests exist.

## Implemented paths

- The Axum host embeds the console. POST /login creates an opaque session. GET /state and POST /action require the session token in Authorization. Mutations check role and revision under the desk lock. Disarm bypasses the revision check. Browser selections stay local and are included with each command.
- Each edit works on a candidate show before validation and replacement. A dedicated thread advances monotonic playback and sends enabled frames. Browser closure has no effect on playback. Paused timelines release control. The engine evaluates base values, called sheets in call order, manual values, then playing timelines from lowest to highest priority. A nested track samples the child at its clip-relative time. Validation rejects cycles and bounds expansion.
- Cue calls clone their snapshots. Blind changes only modify the stored cue. DMX encoding uses the resolved values and output universe mapping. UDP errors disarm transmission. The packet count reports local sends and provides no receiver acknowledgement.
- File operations serialize separately and release the desk lock for disk access. The process holds no cross-process file lock. Use a separate data directory per controller.

## Playback and browser updates

The engine caches the evaluated look, per-parameter owners and DMX slots until a committed action or advancing clock invalidates them. Armed outputs still transmit every cycle. A single delayed tick checks intervening markers in order and respects pause and repeat boundaries. The Status panel reports intervals measured after acquiring the desk lock.

The first GET /state returns a full snapshot. Subsequent polls can supply X-Show-Revision and X-Frame-Generation to omit unchanged show and frame data. Timeline positions and playing flags are always returned. Large JSON payloads are serialized after releasing the desk lock. Reconnection requests a full snapshot.
