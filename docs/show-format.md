# Show files
A .pilotav file is a ZIP archive containing show.json. The integer version selects a migration path. Reject unknown versions. Never store credentials, physical arming state or media bytes here. Store clock positions separately from runtime play flags.

## Single-part Ion CSV import

Use the current build of the Show Engine for offline conversion. Supply a JSON object mapping exact Fixture names to PilotAV profiles, for example `{"Wash 4ch":"intensity,red,green,blue"}`. Check the slot order against the fixture personality before enabling output. Run from the project root with a new destination filename.

```powershell
python tools/ion_patch.py patch.csv profiles.json "pilotav-data/New Show.pilotav" --engine target/debug/pilotav-show.exe --source "pilotav-data/Original.pilotav"
```

Omit --source to start from an empty show. The importer validates single-part rows, channel uniqueness, absolute addresses, slot overlap and compatibility with any existing patch. It does not replace existing files or change the running engine. The destination filesystem must support hard links. Open the resulting file in the show browser.

## Version 1

Fixtures can retain the original model separately from the operator label and slot profile. A universe and address both equal to zero represent an unassigned channel. Such channels participate in programming but emit no DMX. Search for Unpatched and use Edit selection to assign addresses. Earlier builds reject these channels.

The writer stores an uncompressed show.json and optional history entries. The JSON root contains version and show. Show contains patch (fixtures, groups and routes), base (resolved percentage values per channel), manual (empty at save), sheets keyed by name and cue number, and timelines in priority order. Positions, lengths, delays, fades and local key times are seconds. A clip offset advances the local sampling origin after a trim. Track targets use the command selection grammar or @ followed by the child timeline name.

Manual saves to an existing name copy the previous readable show.json to history/<timestamp>.json and retain earlier entries in descending timestamp order. The identifier uses the previous file modification time in Unix milliseconds, advanced if needed to keep entries distinct. History is bounded to ten entries and 128 MiB total, independent of the 64 MiB per-entry limit. Saving to a fresh name starts a new history. Autosave writes only the current snapshot. Restoring a version loads it paused into memory and leaves the source archive untouched. Older readers can still open show.json but may drop history on save.

The reader supports a version 0 patch-only root with a patch field and generates home snapshots during migration. It rejects unknown versions, oversized payloads above 64 MiB and invalid patch or timeline data.

Saving syncs a sibling temporary archive, stages the previous readable file in the backup directory and renames the temporary file into place. Use distinct data and backup directories. If the startup archive is unreadable, the controller starts empty and logs the error. Open Backup or Autosave with the original name and save the recovered copy under a new name. Autosaves live under autosave/ with the prior copy under autosave/previous/.
