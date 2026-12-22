# PilotAV

[Install Show Engine and Playback together or separately](docs/playback.md). Use **Media** for files, **Playback** for receiver pairing and routing, and **Timeline → + Playback track → + Clip** for programming.

A local Rust show controller with a browser lighting console. This is an early development build. The [complete product specification](docs/requirements.md) and [roadmap](docs/roadmap.md) include work that has yet to ship.

## Run

Use Rust 1.90 or newer with Cargo. On Windows use the x86_64-pc-windows-gnu host toolchain and 64-bit MinGW-w64 with binutils on PATH. No Visual Studio is required. For the existing development checkout with tools under target, run `. .\tools\windows-gnu.ps1` in PowerShell first. This only sets up the current shell. The local compiler and MinGW are ignored by Git and will be lost if you clean target. Fresh clones should use a normal rustup GNU installation and MinGW.

```sh
cargo run --locked -p pilotav-show
```

Open [the console](http://127.0.0.1:8731). Choose operator and enter the random password printed on startup. By default the server listens only on loopback and has no lighting destination. The compiled executable embeds the HTML, JavaScript and CSS. Rebuild after editing them. No internet is required at runtime.

## Locate a fixture

In **Fixtures**, click **Locate** to flash a light repeatedly (half a second at full, half a second off) until you click **End Locate** in its row or the header. Choosing another light transfers Locate. Closing the browser leaves Locate active. Disarming, changing the patch, opening a show or restarting clears it. Sandbox previews stay disarmed and clear on arming. Releasing returns to the current playback or manual levels. Locate leaves pan and tilt alone and stays out of recordings.

The [MAC 250 Krypton](https://www.martin.com/en/site_elements/user-manual-a6cd7ac8-4b7e-4f8e-b6ab-928fb1ad772b#page=32) uses shutter byte 32. The built-in Mover assumes a dedicated shutter open at 255. The imported Betopper 5ch moving profile with shutter on slot 7 uses 100% (DMX 255) automatically. For other custom profiles enter the working shutter percentage including the % sign or the raw steady-open DMX byte when prompted. The tab remembers it for that show, model and profile. Shift-click **Locate** to change it.

## First rehearsal

1. In Fixtures, choose RGB, first channel 21, count 8, universe 1 and address 1. Click Patch. RGB uses a virtual intensity master. IRGB has a physical dimmer slot.
2. Enter `21 Thru 28 At 75`. Click Store group with group 1 and an empty member field to use the selection. Use `Group 1 Color 30 55 100` then `Record 1`. Values are percentages. Use `21 + 23 - 21`, `Set pan 50`, `Full`, `Out`, `Home`, `Clear` or `Release`. Press / outside an input to focus the command line.
3. Enter `Group 1 Out`, then `Go To Cue 1`. In Cues, use the sheet field to create a separate cue list on record. Set delay and fade in seconds. Click a recorded channel to edit its stored values blind or exclude it. Active cue calls retain the original snapshot until recalled. Use `Next Cue` and `Release Cue` for the current sheet.
4. Add a timeline and a track targeting `Group 1`. Create a five-second clip with intensity at 100, then add a key at five seconds with value 0. Use Play. Click the caret beside the track name to see supported parameters, including ones with no keyframes yet. Add keys for red, green, blue or other profile parameters individually. Enter `@Act 1` to target an existing timeline named Act 1. Nested clips use start, length and offset only.
5. Click the ruler to seek. Click a clip to edit it. Drag to move. When moving or trimming a clip, either edge snaps within nine pixels to cue markers, the playhead, adjacent clips and clip edges on other tracks. An amber guide shows the alignment. Hold Ctrl to bypass snapping or Alt to duplicate. Click empty track space for the paste position. Ctrl+C/V copy and paste a whole clip outside text fields. Ctrl+Z/Y undo and redo timeline edits while stopped. The range tools copy or generate local keys into the inspector. Apply the clip to commit changes. Overlap trims or splits earlier clips. Playing timelines override cues. Pausing releases timeline ownership. Stop also rewinds.
6. Use the show name at the top to save, open, recover the previous save or open a one-minute autosave by name. Saving captures the current look, including active playback. Restored values become the base look. Opening a show disarms UDP and pauses all timelines.
7. Output shows mapped universe bytes in sandbox. Check the [commissioning notes](docs/protocols.md) before enabling any network output.

The arrow in the header opens the current workspace in another tab. The operator and optional viewer share authoritative state. Editing requires an active connection and matching show revision. Avoid editing the same object in multiple tabs.

## Restoring an earlier version

Click the show name to browse primary files, backups and autosaves. Selecting a row fills the name and focuses the corresponding open button. Use Saved version and Open version for earlier manual saves. Confirming an open replaces the current in-memory show and disarms output. To keep the latest file intact, save the restored version under a new name. The engine rejects manual saves over unreadable files.

History travels with the archive and keeps up to ten earlier manual saves within a 128 MiB history budget. The first save under a new name starts a new history. Separate backup and autosave files remain available even if the primary archive becomes unreadable.

## Inspecting playback

Open Status in a second tab. Show Engine reports actual cycle intervals, including the longest interval since startup and a count of gaps of at least 50 ms. Automation priority lists timelines in track evaluation priority order, manual control and active cue sheets (newest first). Enter a channel to see which source controls each parameter. Lighting outputs lists logical and mapped universes with fixture counts and nonzero slots. Packet counts describe local sends only.

## Output safety and show compatibility

Open **Outputs** in the header. Checking **Lighting** starts transmission immediately. OBS and Playback still ask for confirmation. Uncheck it to stop it independently. Timeline transport continues.

- **Lighting** controls DMX transmission. Other lighting sources can take over when you stop sending.
- Each [OBS device](docs/protocols.md#multiple-obs-devices) appears once a timeline has an OBS track. Choose which timeline each device follows. Releasing control leaves OBS on its current scene.
- Each claimed **Playback engine** controls its configured video and audio outputs together. Check for unconfirmed stops if a receiver disconnects.

Under **Output > Universe settings**, leave the first field blank for show priority or enter a mapped output universe. Choose 0 through 200, blank to inherit on a universe, or off to disable it for both protocols. Save under a new name for older shows. Version 2 files require the updated engine. See [format](docs/show-format.md).

Pause and automatic holds now retain lighting control. Edits and seeks can affect held lighting. **Release** leaves the playhead in place. **Stop** rewinds. Both clear that timeline's preview and release lighting. Undo and redo restore released timelines.

## Concert programming

See the [section review and operator guide](docs/concert-review.md) for graph and multi-clip keyboard controls, local blind editing, and rehearsal results. The main clock selector changes timecode labels and frame steps without retiming clips. Pause all timelines to change the rate. The −1f and +1f controls step the paused main clock. Old shows default to 30 fps. Fractional rates use exact 1000/1001 timing. DF skips label numbers at minute boundaries, preserving continuous frame ordinals.

## Paused lighting and timeline cues

Choose **Capture** beside the transport state to show lighting at the current playhead without starting playback. The button switches to **Release** while captured, playing or holding. Scrubbing and editing update captured lighting, including live lights when armed. One timeline can capture paused lighting at a time, respecting normal timeline priority. Capture stays out of recorded snapshots. Use **Release** in the header to end a capture from another workspace. Stop on that timeline, arming, disarming, opening a show or restarting also clears capture.

Choose **+ Cue** at the playhead or right-click the ruler and choose **Add cue here**. Set a number, name, time, arrival behavior and optional loop. The first marker at zero defaults to Cue 0. Between cues 0 and 1 the editor suggests 0.5. Drag a ruler flag to move a cue without seeking. It snaps to clip starts and ends across tracks, including OBS scene starts. Hold Ctrl for free movement or press Escape to cancel. Click the flag or use the cue list and **Edit cue** to edit its time, renumber or delete it.

**Go to cue** starts the selected cue. Playback pauses on reaching a hold. **Next cue** starts the held segment without skipping it. A loop repeats up to the next marker or the timeline end. Press **Next cue** during playback to leave the loop and advance. Embedded timelines follow the parent clock, so their own holds and loops apply only in standalone playback.

## Fixture groups

Open **Groups** and choose **New group**. PilotAV suggests the first unused number and starts with your current selection. Name the group, then click fixtures to add or remove them. Filter by channel, label, model or universe/address and choose **Add visible** to append the matches. **Add selection** appends channels from Fixtures or a linked Magic Sheet. Use the arrows to order members for effects.

Select a group on the left to edit it. Enter an unused **Group number** and click **Save group** to renumber its timeline targets, Magic Sheet buttons and group faders. Existing captions stay as entered. **Revert** discards draft changes. **Save group** updates the current show, including tracks that reference its number. Save the show file to keep edits across restarts. **Select members** sends the ordered channels to the programmer. Existing Magic Sheet captions are preserved and provide display names for unnamed groups.

In **Timeline → + Tracks**, choose **Group** and pick a group by number, name and size. Increasing Count takes successive listed groups, skipping gaps in the numbering. Use **+ Row** to pick unrelated groups. A command line containing just `Group 8`, for example, preselects that group track.

## Importing a fixture definition

With output disarmed, open **Fixtures > Add new fixtures**. Choose or drop one or more .gdtf files. The Show Engine imports supported modes into its local library. Browse by manufacturer and model, select a personality, and check the footprint, coarse and fine slots, defaults and named ranges against the fixture manual before patching. Review warnings for skipped modes. You can still select a local [definition JSON](docs/example-fixture.json). **Use basic profile** returns to the built-in profiles.

The version 1 definition format uses 1-based slots, an explicit footprint and optional fine slots that can be separated from their coarse slots. Supported continuous parameters are intensity, red, green, blue, white, amber, uv, cyan, magenta, yellow, lime, mint, lightblue, pink, warmwhite, coolwhite, shutter, pan, tilt, zoom, focus and iris. Initial percentages apply only at patch time. Existing Home behavior remains unchanged. Unknown parameters, gaps, duplicate names, overlapping slots and control commands are rejected. The compiled slots, model, initial look, normalized definition and selected mode travel with new shows. Older shows keep their compiled profiles. Use a different model name for an incompatible revision. Parameters may include ordered, inclusive raw DMX ranges with name, low and high. The ownership inspector shows the programmed range before virtual dimming. Explicit cells use names like `cell1.red` and `cell2.red`.

The [GDTF](https://github.com/mvrdevelopment/spec/blob/main/gdtf-spec.md) 1.1 and 1.2 importer supports a [bounded subset](docs/architecture.md#fixture-import). It reads description.xml directly in Rust. Keep your original files separately. Playback uses the normalized definition saved in the show. Cell numbers follow geometry encounter order.

## Changing the patch

In Fixtures, select a row, Shift-click a range or Ctrl-click channels in the desired order. The left panel shows the selected channels. Type in **Label** and press Enter or click **Save label**, even while armed. With no selection the panel targets the channel in Locate. **Add new fixtures** is separate and available while disarmed. A blank label clears the name. Save the show to keep the change. For address changes choose Edit selection while disarmed. Repatch packs the selected fixtures consecutively from the new address, preserving their channel numbers, programming and group references. Enable Continue in next universe to skip to address 1 when the next fixture would cross slot 512. An address collision rejects the entire operation.

Duplicate copies fixture labels and profiles to consecutive unused channels at home values. It leaves recorded cues and group membership unchanged. Dynamic tracks targeting all fixtures will also control new channels. Removal requires unused channels and clears timeline undo history so an old edit cannot bind to a reused channel.

## Configuration

Select the web listener and lighting adapter independently in `network.json` inside the Show Engine data directory. See [network setup](docs/protocols.md) for a multicast example. Restart the engine after changes. Environment variables override individual file settings and can also be used without a file. Network settings stay local to the controller and are excluded from show archives.

| Variable | Purpose and default |
| --- | --- |
| PILOTAV_OPERATOR | Operator password, random per run if absent |
| PILOTAV_VIEWER | Optional read-only account password. Configured passwords must be at least 12 characters |
| PILOTAV_BIND | HTTP socket, 127.0.0.1:8731 |
| PILOTAV_DATA | Show directory, pilotav-data under the working directory |
| PILOTAV_BACKUP | Previous manual saves, by default backup inside the data directory |
| PILOTAV_START | Startup show name without extension, otherwise last saved or opened |
| PILOTAV_DEST | Receiver IPv4 address, multicast (sACN only), or off (default) |
| PILOTAV_INTERFACE | Local UDP source and multicast egress IPv4 address. Multicast requires an explicit address |
| PILOTAV_SUBNET | Optional IPv4 CIDR guard for the lighting interface |
| PILOTAV_PROTOCOL | sacn or artnet, default sacn |
| PILOTAV_PRIORITY | Legacy show fallback sACN priority 0–200, default 100 |

The built-in HTTP server has no TLS. Keep it on loopback or behind a trusted, protected transport. Both accounts use shared role credentials and eight-hour idle sessions. Do not use this build for unattended or safety-critical production. No redundancy or watchdog is present.

## Verification

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked
cargo test --locked --workspace
node tools/licenses.cjs
node --check show/web/app.js
node --test tools/release.test.cjs tools/keys.test.cjs tools/brush.test.cjs tools/magic.test.cjs tools/timeline-cues.test.cjs tools/waveforms.test.cjs
node tools/smoke.cjs --unicast-only
node tools/gdtf.test.cjs
node tools/loopback.cjs
node tools/loopback.cjs --stall
cargo build --locked --workspace --release
node tools/package.cjs
node tools/gdtf.test.cjs --installed
```

PilotAV runs as native executables with a browser. Node 22 or newer is for development checks and packaging only. The smoke test starts disposable controllers, reserves localhost UDP ports 5568 and 6454, and checks sandbox silence, unicast delivery, permissions, stale edits, blind playback and archive restoration. Run with no other local listeners on those ports.

For the optional browser checks install playwright-core in the developer environment and use Edge or set TEST_BROWSER to a supported Chromium channel. Run `node tools/gdtf.test.cjs --installed --browser` and `node tools/playback_ownership.cjs --installed` separately after packaging. The latter needs a compatible installed browser discoverable by the native Playback Engine. The stereo checks use ws and CHROME set to a browser executable. For the two-receiver test supply a local video with at least 24 seconds of footage and a supported audio track, for example `node tools/playback.test.cjs concert.webm` with VP8 and Vorbis. Keep test media outside version control.

Windows GNU was tested with Rust 1.100.1. Linux and macOS builds, sustained load, physical fixtures, hardware interoperability and network partitions remain unverified. See [architecture](docs/architecture.md), [format](docs/show-format.md), [licensing](docs/licensing.md) and [known gaps](docs/roadmap.md).

Licensed under the [GNU AGPL v3](LICENSE).

## Magic Sheets

Open **Magic Sheets** and choose **+ New sheet** for a blank canvas, all fixtures or the current channel selection. Use **Edit layout** to add controls, drag them into place, resize with the corner handle and change captions, angles, colors or stacking order. **Touch layout** arranges the same items in a responsive grid during operation. Undo and redo are local to the current editing session. Save the show after editing.

Choose **Done editing** to operate. Click fixtures or groups to build a selection. Click a selected fixture again to remove it. Drag a box around fixtures to add them. After applying a level, palette or playback command, the next click starts fresh. Click empty space to clear. Fit sheet centers all controls by default. Scroll to zoom at the pointer, and use Pan or middle-drag to move anywhere. While editing, drag empty space to pan. Use the command line, level buttons or faders to control intensity. Faders send their value on release. Cue and timeline buttons can immediately affect live output. The Disarm control releases lighting and OBS. Export and Import copy individual sheets as JSON between shows with matching channel and group numbers. Verify target mappings before live operation.

Choose **Pop out sheet** to keep a sheet on a second display. Allow pop-ups for the Show Engine. The browser controls whether the requested window opens separately. The two views share selection in the same browser session. In the main window, **Cues** lists the selected channels above Record / update. The command line shows the selected addresses. Append a command such as `At 50` and press Enter. **Clear** clears the draft and shared selection without changing output. **Parameters** shows the supported controls, with counts for mixed selections. Adjust a slider or enter a percentage to affect only compatible fixtures.

In **Timeline**, **+ Tracks…** pre-fills one row per selected channel in pick order. Click **Add** to accept. Alternatively, set a count and first channel or group number, or use **+ Row** to mix target types. **Combine selection** and **+ Shared track** target all selected fixtures on a single track. Use **+ Scene** on the OBS track to pick a scene from OBS. Clip starts are absolute timeline times. Each clip sets its own media zero. Opening a show disables OBS. Restarting the engine restores a paused playhead with OBS disabled for the same saved show and timeline. See [OBS setup](docs/protocols.md).

Click a track name for actions including **Add tracks below…**. Drag the grip or name to a different row. The highest active track wins per fixture parameter. Empty sections allow lower tracks through. OBS is a separate Program lane and stays pinned.

With **Select**, click in an expanded parameter lane to add a keyframe. In empty space this creates a clip using the inspector length, capped at the next clip. Drag a dot horizontally for time and vertically for value. Right-click a dot for Linear, Smooth, Hold or deletion. A clip needs at least one key, so use Delete clip to remove the last one. Drag either edge of a lighting or nested clip to trim or extend up to its neighbors. Extending a lighting clip before its source start holds the first value. Choose **Cut** and click inside a clip to split it without moving later clips. Press Escape to return to Select. OBS scene cues run until the next scene and keep their own start controls.

Right-clicking a track also opens its menu. **Delete track** removes the lane and all its clips after confirmation. **Clear clips** keeps the track. You can duplicate a track, move it up or down, or change its target. Moving tracks can change playback priority. Right-click a clip to edit, copy, duplicate, split at the pointer or delete just that clip. Right-click empty space on a track to create or paste at that time. Pause playback before using **Undo** or **Redo**.

Choose **Keyframe brush** or **Effect brush** in the row below **+ Tracks…**. Hover to preview and drag horizontally on a lighting track or expanded parameter lane. Release to apply. **Done** returns to selection and **Undo** reverts a stroke. A keyframe stroke adds keys inside a clip and combines clips it crosses. Effects use formulas evaluated during playback. Use **Transition** across a join for a crossfade, or at an outside edge to blend with the underlying lighting source. Select a key and choose **Edit key on Magic Sheet** to adjust its value without setting manual overrides.

Use **Embed timeline** to place a reusable child on the parent timeline. Its local clock starts at the clip's beginning. Playing a child separately uses its private clock. The main timeline’s internal clock keeps running through gaps and beyond the last clip or OBS source. Pause, Stop, cue holds and loops still control playback. A finished clip releases its parameters to the underlying lighting look. Separately played sub-timelines stop at the end of their content. Only the main timeline has the timecode jump control. Add OBS scene clips explicitly. A blank OBS lane sends no media commands.

Open **Effects** to create a numbered show effect. Add up to 16 layers, each with its own waveform, parameter, levels, frequency, phase and spread. The last layer for a parameter takes priority. The preview simulates the group in member order without sending lighting data. A spread of 360° distributes one cycle across the group on a single track. Use 720° for two cycles. Select Forward, Reverse, Center out or Edges in to change the sequence. Mirror out and Mirror in shift the second half by 180° for opposing movement.

Choose **Save effect**, then **Use on timeline** and drag on a lighting track. The Effect brush also lists linked show effects. Select a painted clip and choose **Edit linked effect** to reopen its definition. Saving changes updates every linked clip across all timelines, including active output. Each clip retains its own timing. Duplicate a definition for an independent variation. Remove all uses before deleting an effect. Save the show to persist the library. Existing standalone effects keep their clip settings.

 Painting on a playing timeline changes live output. Rehearse in sandbox before arming. Signing out ends the shared session.

To build a separate show copy from an Ion rebuild archive, run `pilotav-show --ion-magic source.pilotav rebuild.zip result.pilotav`. Use a new filename and check the copy in sandbox. This reads MagicSheets.json and PaletteLevels.csv, retains object order, approximates symbols and imports groups plus per-channel RGB and white values. Color buttons apply to supported selected channels only. Missing group members are reported and omitted. Focus and effect buttons remain disabled. Color wheel and temperature parameters are skipped. The converter does not read native Eos show files.
