# Show files
A .pilotav file is a ZIP archive containing show.json. The integer version selects a migration path. Reject unknown versions. Never store credentials, physical arming state or media bytes here. Store clock positions separately from runtime play flags.

## Version 1

The writer stores an uncompressed show.json and optional history entries. The JSON root contains version and show. Show contains patch (fixtures, groups and routes), base (resolved percentage values per channel), manual (empty at save), sheets keyed by name and cue number, and timelines in priority order. Positions, lengths, delays, fades and local key times are seconds. A clip offset advances the local sampling origin after a trim. Track targets use the command selection grammar or @ followed by the child timeline name.

Manual saves to an existing name copy the previous readable show.json to history/<timestamp>.json and retain earlier entries in descending timestamp order. The identifier uses the previous file modification time in Unix milliseconds, advanced if needed to keep entries distinct. History is bounded to ten entries and 128 MiB total, independent of the 64 MiB per-entry limit. Saving to a fresh name starts a new history. Autosave writes only the current snapshot. Restoring a version loads it paused into memory and leaves the source archive untouched. Older readers can still open show.json but may drop history on save.

The reader supports a version 0 patch-only root with a patch field and generates home snapshots during migration. It rejects unknown versions, oversized payloads above 64 MiB and invalid patch or timeline data.

Saving syncs a sibling temporary archive, stages the previous readable file in the backup directory and renames the temporary file into place. Use distinct data and backup directories. If the startup archive is unreadable, the controller starts empty and logs the error. Open Backup or Autosave with the original name and save the recovered copy under a new name. Autosaves live under autosave/ with the prior copy under autosave/previous/.
