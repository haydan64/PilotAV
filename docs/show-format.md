# Show files
A .pilotav file is a ZIP archive containing show.json. The integer version selects a migration path. Reject unknown versions. Never store credentials, physical arming state or media bytes here. Store clock positions separately from runtime play flags.

## Version 1

The writer stores one uncompressed ZIP entry. The JSON root contains version and show. Show contains patch (fixtures, groups and routes), base (resolved percentage values per channel), manual (empty at save), sheets keyed by name and cue number, and timelines in priority order. Positions, lengths, delays, fades and local key times are seconds. A clip offset advances the local sampling origin after a trim. Track targets use the command selection grammar or @ followed by the child timeline name.

The reader supports a version 0 patch-only root with a patch field and generates home snapshots during migration. It rejects unknown versions, oversized payloads above 64 MiB and invalid patch or timeline data.

Saving syncs a sibling temporary archive, stages the previous readable file in the backup directory and renames the temporary file into place. Use distinct data and backup directories. If the startup archive is unreadable, the controller starts empty and logs the error. Open Backup or Autosave with the original name and save the recovered copy under a new name. Autosaves live under autosave/ with the prior copy under autosave/previous/.
