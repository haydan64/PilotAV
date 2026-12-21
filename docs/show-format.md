# Show files
A .pilotav file is a ZIP archive containing show.json. The integer version selects a migration path. Reject unknown versions. Never store credentials, physical arming state or media bytes here. Store clock positions separately from runtime play flags.

## Optional concert programming fields

Version 2 keeps the existing readers. Missing `show.frame_rate` means 30 fps. Other rates are strings matching the clock selector. Timecode action frames are continuous zero-based ordinals even for drop-frame displays. All clip, marker and key positions remain seconds. Older readers that ignore this field will show 30 fps labels.

New imports preserve normalized fixture definitions in `show.patch.definitions` keyed by compiled model label. Each entry contains the selected mode and definition. Compiled fixture profiles and the base look remain usable without the library. Named ranges use inclusive unsigned raw levels. Coarse and fine slots share a full 16-bit level, even when separated. Optional physical pairs on parameters and ranges describe endpoints in the source units. Cell attributes take the form `cell1.red` and `cell1.red.fine`. Source GDTF archives, meshes, control credentials and media stay external. Legacy files do not need definitions reconstructed. The browser's blind draft is local until explicitly stored.

## Single-part Ion CSV import

Use the current build of the Show Engine for offline conversion. Supply a JSON object mapping exact Fixture names to PilotAV profiles, for example `{"Wash 4ch":"intensity,red,green,blue"}`. Check the slot order against the fixture personality before enabling output. Run from the project root with a new destination filename.

```powershell
./target/debug/pilotav-show.exe --ion-patch patch.csv profiles.json "pilotav-data/New Show.pilotav" "pilotav-data/Original.pilotav"
```

Omit the last path to start from an empty show. The importer validates single-part rows, channel uniqueness, absolute addresses, slot overlap and compatibility with any existing patch. It does not replace existing files or change the running engine. The destination filesystem must support hard links. Open the resulting file in the show browser.

## Version 2

The same ZIP layout now stores show.lighting. Its priority is 0 through 200 (new shows start at 100). Null uses the local legacy network priority. Overrides map physical universe numbers to priorities. Disabled lists mapped universes suppressed for both protocols. The writer validates before saving. The version 0 patch importer and version 1 reader default missing settings to local fallback with all patched outputs enabled. Saving upgrades the archive. Older engines cannot read version 2. Keep the original or use Save As. No runtime hold, arm, lock or controller CID is stored. Optional lighting.pap maps physical universes to full arrays of 512 integer priorities. Empty maps are omitted. Older version 2 builds reject unknown lighting settings, so keep a copy before enabling PAP.

## Version 1

Fixtures can retain the original model separately from the operator label and slot profile. A universe and address both equal to zero represent an unassigned channel. Such channels participate in programming but emit no DMX. Search for Unpatched and use Edit selection to assign addresses. Earlier builds reject these channels.

The writer stores an uncompressed show.json and optional history entries. The JSON root contains version and show. Show contains patch (fixtures, groups and routes), base (resolved percentage values per channel), manual (empty at save), sheets keyed by name and cue number, and timelines in priority order. Positions, lengths, delays, fades and local key times are seconds. A clip offset advances the local sampling origin after a trim. Track targets use the command selection grammar or @ followed by the child timeline name.

Manual saves to an existing name copy the previous readable show.json to history/<timestamp>.json and retain earlier entries in descending timestamp order. The identifier uses the previous file modification time in Unix milliseconds, advanced if needed to keep entries distinct. History is bounded to ten entries and 128 MiB total, independent of the 64 MiB per-entry limit. Saving to a fresh name starts a new history. Autosave writes only the current snapshot. Restoring a version loads it paused into memory and leaves the source archive untouched. Readers must support the root version to open show.json.

The reader supports a version 0 patch-only root with a patch field and generates home snapshots during migration. It rejects unknown versions, oversized payloads above 64 MiB and invalid patch or timeline data.

Saving syncs a sibling temporary archive, stages the previous readable file in the backup directory and renames the temporary file into place. Use distinct data and backup directories. If the startup archive is unreadable, the controller starts empty in recovery mode, logs the error and suspends autosave. This also applies when the primary is missing and an autosave exists. Recovery mode only allows saving to a fresh name. Opening, creating or successfully saving a show leaves recovery mode. Unreadable autosaves are preserved for manual inspection. Open Backup or Autosave with the original name and save the recovered copy under a new name. Autosaves live under autosave/ with the prior copy under autosave/previous/.
