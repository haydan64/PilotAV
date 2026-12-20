# Runtime boundaries
The Show Engine owns one in-memory show. Browsers send versioned edits. Only the engine advances clocks, evaluates ownership and sends UDP frames. The lighting library has no HTTP or disk dependency. Keep physical output authorization outside saved show state.

Future Playback and Capture processes should communicate directly for media transport. Pair authenticated endpoints separately from discovery. A Witness must run off the controller host. Fail closed on leadership uncertainty. No automatic promotion until quorum, fencing and partition tests exist.
