# PilotAV — Professional Show Production Software

Build PilotAV, a cross-platform, open-source, professional show
production and automation platform written primarily in Rust.

PilotAV is intended to be used globally by theaters, schools,
auditoriums, concert venues, esports productions, churches,
broadcast facilities, and other production environments.

The objective is to unify lighting, video, audio, show automation,
timecode, and distributed production equipment into one system.

This is a real application, not a mockup or proof of concept.
Implement actual functionality and maintain a buildable, usable
application throughout development.

Production lighting programming is the immediate priority, but
do not remove features from the overall scope described below.

## 1. Development environment and licensing

- Use Rust for the backend and native engine processes.
- Support Windows and Linux, with macOS support where practical.
- On Windows, support the x86_64-pc-windows-gnu Rust target.
- Do not require Microsoft Visual Studio or paid compiler tools.
- License PilotAV under AGPL-3.0.
- Preserve the repository's existing license.
- Use dependencies that permit commercial use without mandatory
  license fees and are compatible with the project's license.
- Verify the licenses of direct and transitive dependencies.
- Maintain a dependency license inventory and automated checks.
- Do not introduce proprietary SDK redistribution requirements
  without documenting and resolving their licensing restrictions.
- Where a requested protocol requires proprietary components,
  provide optional, isolated integrations when legally permitted.
- Do not require users to purchase software licenses to operate
  the core PilotAV platform.

Use a modular Cargo workspace so engines and shared libraries can
be developed, tested, and distributed independently.

Prefer Rust-native implementations where practical.

## 2. Web interface

The Show Engine hosts the browser-based user interface.

Use:
- Vanilla HTML.
- CSS.
- Vanilla JavaScript.
- Browser-standard APIs.
- WebSockets or another appropriate real-time communication
  mechanism.

Do not use:
- React.
- Angular.
- Vue.
- Vite.
- Electron.
- An externally hosted frontend.
- Unnecessary frontend dependencies.

We want direct control over HTTP hosting, API behavior,
communication, rendering, and application architecture.

Serve the frontend locally through the Show Engine.

The application must function without internet access and should
not require external CDNs.

Multiple browser windows and tabs must be able to access the same
Show Engine simultaneously, including from different computers.

Support multiple monitors by allowing individual workspaces,
inspectors, timelines, magic sheets, and other useful panels to
open in separate browser windows.

## 3. User interface design

Use the supplied HTML prototypes as design references.

PilotAV-Note-Timeline.html is the preferred visual and interaction
reference for the timeline.

PilotAV-Prototype-3.html provides additional references for the
broader application and previously discussed functionality.

Do not simply serve the prototypes as the actual application.
Integrate their useful design concepts into a working frontend
connected to the real Show Engine.

The interface should feel like professional production software,
rather than a generic dashboard or consumer web application.

Design requirements:
- Plain black and charcoal gradient backgrounds.
- Square corners.
- Compact but readable controls.
- Minimal visual noise.
- Clearly separated tracks and panels.
- Resizable panels.
- Consistent spacing.
- High information density appropriate for large lighting rigs.
- Clearly visible selection states.
- Clearly distinguish live, blind, sandbox, and disconnected modes.
- Avoid unnecessary instructional text permanently occupying
  workspace space.
- Use tooltips and contextual help where appropriate.
- Avoid excessive cards, badges, rounded elements, and decorative
  graphics.

The interface must comfortably accommodate hundreds of fixtures.

Provide a persistent command line for rapid keyboard-based
programming.

## 4. Engine architecture

Implement the following separate engine components.

### Show Engine

The Show Engine is the authoritative controller.

Responsibilities:
- Host the web interface.
- Manage authentication and user sessions.
- Manage show files.
- Execute timelines and cue sheets.
- Maintain fixture state.
- Resolve automation priorities.
- Manage timecode.
- Manage connected engines.
- Coordinate media distribution.
- Manage routing and automation instructions.
- Produce lighting output.
- Maintain system status and logs.

The Show Engine should not need to render or process video itself.

A Playback Engine may run beside the Show Engine on the same
computer when local video or audio processing is required.

### Playback Engine

The Playback Engine handles media rendering and output.

It may run on:
- The same machine as the Show Engine.
- Dedicated media servers.
- Mini PCs behind displays.
- Computers connected to projectors.
- Video wall controllers and other display systems.

Responsibilities:
- Video playback.
- Audio playback.
- Video compositing.
- Transitions.
- Effects.
- Physical and network video outputs.
- Physical and network audio outputs.
- Media caching.
- Receiving media synchronization instructions.
- Reporting playback and device status.

Playback Engines do not own or load show files.

They execute instructions received from the Show Engine.

### Capture Engine

The Capture Engine captures video and audio sources.

Support, where technically and legally practical:
- Desktop capture.
- Individual display capture.
- Window capture.
- Webcams.
- Microphones.
- Audio device capture.
- Hardware video capture devices.
- SDI and HDMI capture devices.
- Blackmagic capture devices.
- AVMATRIX capture devices.

A Capture Engine may run on an esports computer and capture its
desktop and webcam as independent sources.

It should capture on demand and avoid disrupting the user of the
computer as much as possible.

Capture Engines should be able to send media directly to Playback
Engines without requiring that media to pass through the Show Engine.

### Witness

The Witness participates in Show Engine redundancy and failover.

Multiple Witness instances must be supported.

Witness may coexist with Playback or Capture Engines.

Do not allow Witness to be installed or run on a machine hosting
a Show Engine.

## 5. Show files and persistence

Use a custom .pilotav file format.

A .pilotav file is a ZIP-compatible archive containing versioned,
structured JSON data.

Use a format version and a migration system.

The archive contains:
- Fixture patch.
- Fixture profiles and relevant profile information.
- Groups.
- Group fixture ordering.
- Cue sheets.
- Timelines.
- Timeline clips.
- Keyframes.
- Effect configurations.
- Magic boards.
- Magic pages.
- Routing configurations.
- Show-specific engine assignments.
- Show-specific settings.
- Current fixture-value snapshot.
- Timeline playback position snapshots.
- Version history.

Do not embed referenced video, audio, or other media files inside
the .pilotav archive.

The Show Engine should have a configurable shared media directory
used by all its show files.

Keep working show state in RAM, with reliable persistence to disk.
Do not require SQLite or another database unless a specific need
justifies it.

Implement:
- New show.
- Open show.
- Save.
- Save As.
- Autosave.
- Version history.
- Crash recovery.
- Backup copies in a configurable directory separate from the
  executable.
- Atomic or otherwise crash-safe file writes.
- Recovery from corrupt or interrupted saves.

Only one show may be loaded into a Show Engine at a time.

When saving a show, capture the current fixture values.

When loading a show, restore its saved fixture values and timeline
positions, but leave timelines paused rather than automatically
starting playback.

Allow configuration of startup behavior:
- Default: load the last used show.
- Alternatively: always load a specifically configured show.

Provide clear control over whether restoring saved fixture values
is permitted to produce physical lighting output.

## 6. Show configuration import and export

Support exporting selected portions of a show configuration into
other show files.

Examples:
- Fixture patch.
- Groups.
- Magic boards.
- Magic pages.
- Fixture profiles.
- Routing configurations.

An operator should be able to:

1. Update a magic board.
2. Select Export.
3. Select Magic Boards.
4. Select multiple existing show files.
5. Export the updated board into those show files.

Replace the corresponding exported configuration rather than
creating unnecessary duplicates.

If a fixture or group referenced by an imported object does not
exist, show that object as unresolved or grayed out.

Allow the operator to remap its referenced fixture or group.

Remapping must also be available for valid references, not only
broken references.

## 7. Lighting patch

One physical fixture occupies one logical channel.

If an operator wants to control several fixtures together, they
create a group.

Do not require multiple logical channels for individual RGB
components or fixture attributes.

Support:
- Conventional dimmers.
- RGB fixtures.
- RGBW fixtures.
- Fixtures with additional color emitters.
- Moving lights.
- Multi-cell fixtures.
- Pixel-controlled fixtures.
- Multiple DMX universes.
- Multiple physical addresses and fixture parts where necessary.
- Custom fixture profiles.

Fixture profiles should define:
- DMX footprint.
- Parameter names.
- Parameter ranges.
- Home values.
- DMX mapping.
- 8-bit and 16-bit attributes.
- Color mixing model.
- Fixture parts and cells.
- Pan and tilt.
- Zoom and focus.
- Shutter and strobe.
- Other supported attributes.

Support importing standard fixture profile formats where practical
and licensing permits.

Do not hard-code support for a specific venue or fixture inventory.

Provide a scalable patch interface with searchable tables,
bulk patching, fixture duplication, and address validation.

## 8. Lighting groups

Groups reference logical channels.

A group may contain an operator-defined collection of fixtures.

Group members should follow the group's current programming even
if those members were added after the programming was created.

Groups therefore must be resolved dynamically rather than converted
permanently to a fixed list of channels when programmed.

Allow custom fixture ordering within each group.

Group ordering is used for:
- Chases.
- Effects.
- Spatial timing.
- Distributed animations.
- Sequential programming.

Default ordering may follow channel number, but operators must be
able to change it.

## 9. Lighting output

Implement actual lighting output, including:
- sACN / ANSI E1.31.
- Art-Net.
- Physical DMX interfaces where supported.
- RDM where supported and feasible.

Provide configurable universe mapping.

By default:
- Logical Universe 1 maps to Output Universe 1.
- Logical Universe 2 maps to Output Universe 2.
- Continue equivalently for subsequent universes.

Allow operators to change these mappings.

Support output configuration including appropriate network
interfaces, protocol settings, destinations, and priorities.

Separate logical fixture evaluation from physical output encoding.

Maintain a consistent, reliable lighting output cycle independent
of frontend rendering and browser connection state.

Provide:
- Output enable and disable controls.
- Universe monitor.
- Raw DMX monitoring.
- Output status.
- Fixture output status.
- Simulation mode.
- Clear indication of actual versus simulated output.

Do not enable physical lighting output unexpectedly on first
launch or during development tests.

Provide a safe, explicitly controlled process for testing and
commissioning real lighting output.

## 10. Command line and manual lighting control

Implement fast keyboard-driven lighting programming.

The command line should support operations such as:

- Channel selection.
- Channel ranges.
- Adding and removing channels from selections.
- Group selection.
- Intensity changes.
- Color changes.
- Parameter changes.
- Full.
- Out.
- Home.
- Clear.
- Record.
- Update.
- Go To Cue.
- Next Cue.
- Release.
- Selecting and controlling multiple fixtures.

For example, a command such as:

    21 Thru 28 At 75

should set the selected fixture intensities to 75 percent.

Use a predictable parser with clear error reporting and command
feedback.

Provide a fixture-list-based programming interface rather than
requiring large fixture tiles.

Allow filtering and selection by:
- Channel number.
- Group.
- Fixture type.
- Label.
- Patched universe.
- Current output state.

Provide efficient bulk editing of fixture parameters.

## 11. Live, blind, and programming modes

Live changes affect actual output when output is enabled.

Blind programming edits the stored contents of a cue or timeline
without altering actual output.

Provide a dedicated lighting editor that can be used to edit the
look associated with a cue or timeline position.

Manual changes that conflict with running timeline automation
should normally be blocked unless automation has been explicitly
suspended or the appropriate programming mode is enabled.

Provide a clear automation-suspension or programming mode.

Make the current mode extremely obvious to the operator.

Do not allow silent or confusing transitions between live and blind
programming.

## 12. Cue sheets

Support multiple independent cue sheets.

Cue sheets are intended to be straightforward for beginners and
use conventional cue-based programming.

A cue includes:
- Cue number.
- Name or description.
- Fixture parameter snapshots.
- Delay.
- Fade duration.

Cue sheets use one delay and one fade per cue.

Advanced individual parameter timing belongs in timelines.

Avoid implementing traditional tracking behavior where editing an
earlier cue silently changes later cues.

When recording into a cue sheet:
- Include fixtures from the preceding cue's recorded fixture set.
- Include newly recorded fixtures.
- Store complete snapshots of the included fixtures.
- Do not store only parameter differences from previous cues.
- Allow explicit removal of fixtures from a cue.
- Distinguish an excluded fixture from a fixture explicitly
  recorded at zero intensity.
- Fixtures added to the patch after a cue was created must not
  unexpectedly become owned by that cue.

Provide clear visual feedback showing:
- Fixtures recorded in the current cue.
- Fixtures not recorded in the current cue.
- Fixtures currently illuminated by another automation source.
- Manual changes.
- Output ownership.

Provide a conventional cue sheet table and an optional timeline
view.

The cue sheet timeline should visually resemble the normal
timeline editor, allowing operators to understand the progression
of recorded fixture values across cues.

Its editing capabilities may be simpler than those of full
timelines.

## 13. Timeline system

Timelines are PilotAV's primary advanced programming method.

Support an unlimited practical number of timelines.

Each timeline may contain:
- Lighting channel tracks.
- Lighting group tracks.
- Video tracks.
- Audio tracks.
- Video input tracks.
- Audio input tracks.
- Output tracks.
- OSC tracks.
- MIDI tracks.
- Nested timeline tracks.

A timeline should not be limited to a single fixed show duration.

Support timeline zooming, scrolling, snapping, markers, multiple
selections, and efficient navigation.

Provide configurable track heights, including a compact mode.

The left-hand track-information column must remain readable.

Allow it to be resized.

## 14. Lighting timeline clips

Lighting channel and group tracks contain independent clip objects.

Visually, these should resemble colored notes in a MIDI editor,
following the supplied PilotAV-Note-Timeline.html reference.

Appearance:
- Solid colored rectangles.
- Square edges.
- No names displayed inside lighting clips.
- No permanently displayed graphs in collapsed tracks.
- Color represents the fixture's programmed color.
- Brightness represents programmed intensity.
- Gradients represent fades and color changes.
- Clear separation between adjacent clips.
- Clear selection outlines.
- No transparent clips with distracting grid lines visible through
  their surfaces.

Distinguish:
- Empty timeline space: releases automation ownership.
- Explicit blackout clip: actively commands zero intensity.

Lighting clips contain independent local keyframe data.

Support:
- Creating clips.
- Moving clips.
- Moving and copying clips between compatible tracks.
- Trimming clips.
- Extending clips.
- Splitting clips.
- Duplicating clips.
- Copying and pasting clips.
- Deleting clips.
- Undo and redo.
- Optional clip metadata in the inspector.

Moving a clip moves all its internal automation.

Trimming should retain underlying automation when practical so the
clip can be extended again.

Overlapping edits should overwrite the affected region while
preserving unaffected portions of existing clips.

Do not automatically shift the rest of the timeline unless an
operator explicitly requests ripple editing.

## 15. Lighting parameter subtracks

A collapsed lighting track provides the simple clip overview.

When expanded, it provides independent parameter subtracks.

Examples:
- Intensity.
- Color.
- Red.
- Green.
- Blue.
- White.
- Additional color emitters.
- Pan.
- Tilt.
- Zoom.
- Focus.
- Shutter.
- Strobe.
- Individual fixture cells and parts.

Do not overlay all parameter graphs on one track by default.

Operators should be able to choose which parameters and parameter
families are displayed.

Every parameter has independent keyframes.

For example:
- Color can change without generating pan or tilt keyframes.
- Pan can change without altering intensity.
- Intensity can be programmed without changing color.

Support linear, hold, smooth, and additional useful interpolation
curves.

Provide a high-level color track that converts a color into the
appropriate fixture's native color mixing parameters.

Allow advanced operators to expose and edit the actual fixture
color channels independently.

Represent multi-part and multi-cell fixtures as one logical fixture
when collapsed, with individual control available upon expansion.

## 16. Keyframe editing

Implement:
- Individual keyframe selection.
- Multi-selection.
- Shift-selection.
- Drag-selection of ranges.
- Moving keyframes.
- Editing values.
- Editing interpolation.
- Copying.
- Pasting.
- Deleting.
- Undo and redo.
- Keyboard shortcuts.

Ctrl+C and Ctrl+V must work reliably.

When pasting a range of keyframes, overwrite existing keyframes
for the affected parameters in the destination range.

Provide a paste preview when holding Ctrl and hovering over a
compatible destination track.

The preview should visually show the destination range and
proposed keyframes before committing the paste.

## 17. Brushes and effects

Implement two brush categories:

### Keyframe brush

Allows rapid painting of keyframe values onto timeline parameter
tracks.

### Effect brush

Allows operators to paint an effect over a timeline range.

Examples:
- Strobe.
- Pulse.
- Chase.
- Sine wave.
- Color sweep.
- Rainbow.
- Randomized effects.
- Moving-light sweeps.
- Custom parameter oscillations.

Hovering over a timeline position with an active effect brush
should display a preview of the generated effect.

The hover preview should cover approximately one-quarter of the
visible timeline width and may fade out toward its left edge.

Clicking and dragging commits the generated keyframes to the
selected range.

Default strobe brush frequency should be approximately 1 Hz.

Effect brushes should expose configurable properties, including:
- Frequency.
- Minimum and maximum values.
- Phase.
- Waveform.
- Fixture ordering.
- Spread.
- Direction.

Provide an effect library with reusable effects and presets.

Keep generated effects understandable and editable rather than
hiding all programming in an opaque effect object.

## 18. Timeline cues

Allow operators to insert numbered cue markers anywhere in a
timeline.

A cue marker includes:
- Number.
- Name.
- Time position.
- Pause or continue behavior.
- Loop configuration.

Cue 0 may be placed at the start.

By default:
- Go To Cue 0 starts playback at Cue 0.
- Playback continues until Cue 1.
- The timeline pauses at Cue 1.
- Pressing Next Cue at this point starts playback from Cue 1.
- It must not skip to Cue 2.

Each cue can independently specify whether playback pauses when
arriving at that marker or continues into its segment.

Each cue can independently specify whether its segment loops.

Example:
- Cue 2 plays a scene.
- Cue 3 automatically begins when Cue 2 finishes.
- Cue 3 loops while stagehands change the set.
- The operator advances to the following cue when ready.

Looping is available only when the timeline controls its own clock,
not when following external timecode.

When inserting a cue between existing cue numbers, automatically
suggest a number between them.

Example:
- Existing Cue 0.
- Existing Cue 1.
- New cue between them becomes Cue 0.5.

Allow manual cue renumbering.

## 19. Nested timelines

A timeline may be included as a clip inside another timeline.

Example:
- Main Show.
  - Opening.
  - Song 1.
  - Song 2.
  - Intermission.
  - Finale.

Each song may be programmed as a separate timeline and reused.

Nested timelines should evaluate relative to their position inside
the parent timeline.

Support editing, moving, trimming, and duplicating nested timeline
clips.

Prevent recursive nesting cycles.

Nested timelines inherit the automation priority of their parent
timeline, with their relative priority determined by their position
within the parent's track order.

## 20. Automation priority

Allow multiple timelines and cue sheets to operate simultaneously.

Resolve ownership consistently and predictably.

Priority rules:

1. Running timelines take priority over cue sheets for parameters
   they actively control.

2. Within a timeline, higher tracks take priority over lower tracks
   for overlapping controlled parameters.

3. Multiple simultaneously running independent timelines have a
   configurable priority order.

4. Nested timelines inherit their parent's priority position and
   resolve conflicts based on their position within that parent.

5. When multiple cue sheets control the same fixture parameters,
   the most recently called cue takes priority for the parameters
   or fixtures included in its snapshot.

6. A released or uncontrolled parameter does not override an
   active lower-priority automation source.

7. Explicit zero remains a real commanded value.

Provide an automation-priority inspector showing:
- Which timelines are running.
- Which cue sheets are active.
- Current priorities.
- Which automation source owns a particular fixture parameter.

Make simple single-timeline shows understandable without requiring
operators to configure advanced priority options.

## 21. Timecode and synchronization

Provide one designated main timeline that defines the system's
primary show-timecode relationship.

Other timelines may:
- Follow the main timeline's clock.
- Run independently using their own internal clocks.

The main timeline can act as a timecode master or slave.

Support timecode inputs and outputs where practical:
- Internal clock.
- SMPTE LTC.
- MIDI Timecode (MTC).
- Art-Net TimeCode.
- OSC-based timecode and transport.
- Other documented network-based timecode sources.

Support configurable frame rates, including relevant drop-frame
and non-drop-frame formats.

Provide:
- Timecode source selection.
- Timecode output selection.
- Timecode monitoring.
- Offset configuration.
- Synchronization status.
- Signal-loss detection.
- Drift monitoring.
- Configurable signal-loss behavior.

Use monotonic clocks and appropriate timing architecture.

Initially use software and network-based synchronization rather
than requiring specialized synchronization hardware.

Do not conflate ordinary operating-system clock synchronization
with show timecode.

A slave timeline must follow its external source and must not
independently loop or alter that source.

## 22. Video tracks

Support file-based video clips and live video sources.

An individual video track may have its own internal composition
timeline, similar in concept to a small video-editing workspace.

Support:
- Multiple video layers.
- Multiple clips per layer.
- Clip trimming.
- Clip positioning.
- Opacity.
- Scaling.
- Position.
- Rotation.
- Cropping.
- Transitions.
- Effect layers.
- Adjustment layers.
- Text and graphic elements.
- Layer compositing.

The parent show timeline treats that video composition as a single
video source.

Provide an editor for advanced video graphics and compositing
suitable for stage displays, projection, esports graphics, and
video walls.

Use original interface designs rather than reproducing a
proprietary application's interface.

## 23. Video inputs and outputs

Support configurable video sources and destinations, including:

- Local webcams.
- Desktop capture.
- Capture cards.
- SDI.
- HDMI.
- NDI.
- OMT.
- SRT.
- RTMP.
- Local display outputs.
- Virtual cameras where supported.

NDI, OMT, SRT, and RTMP should support input and output where
technically and legally practical.

Audit the licensing of protocol implementations, native SDKs,
codecs, and redistributable components.

Do not invent working protocol support or present mock connections
as implemented capabilities.

Provide expandable protocol integration interfaces so optional
licensed or hardware-specific adapters can be supplied separately.

## 24. Video output automation

Video output tracks represent actual output destinations.

A video source track defines the content.

An output track selects the video source track or composition
that will be sent to that output.

Example:

- Video source track: Opening Animation.
- Output track: Stage LED Wall.
- Output track routes Opening Animation to Stage LED Wall.

This separation allows one composition to feed multiple outputs.

Support routing changes over time.

Support cuts by default.

Allow transitions where the output engine or hardware supports
them without unacceptable performance impact.

## 25. Audio

Support:
- Audio file playback.
- Audio input sources.
- Audio output destinations.
- Audio tracks.
- Audio source selection.
- Audio output automation.
- Volume.
- Fade in and fade out.
- Mute.
- Audio associated with video.

Audio should follow its associated video by default.

Allow the receiving output to mute associated audio independently.

Where possible, allow audio embedded in a video source to be
exposed as an independently usable audio source.

Support professional audio devices and network-audio endpoints
where available through supported, legally permitted interfaces.

Do not require proprietary paid audio integrations for basic
audio output.

## 26. Routing matrix

Provide a routing-matrix workspace.

The matrix should include:
- Available video sources.
- Available audio sources.
- Output destinations.
- Current routes.
- Automation as a selectable source.

An output configured to use Automation may appear as an output
track in a timeline.

Allow operators to manually route sources when appropriate.

Distinguish manual routing from automation-controlled routing.

Support direct routing from Capture Engine to Playback Engine.

The Show Engine coordinates routing but does not need to relay
the actual media.

Support hybrid deployments where processing can be local or
distributed depending on the configured engine layout.

## 27. Media management and synchronization

The Show Engine owns a configurable shared media directory.

Media may be referenced by multiple show files.

Provide a media browser with:
- File listing.
- Upload.
- Metadata.
- Search.
- Preview where supported.
- Availability status.
- Referenced show information.

When a Playback Engine requires a media file available to the
Show Engine, synchronize the file to that Playback Engine.

Use:
- Content hashes.
- Transfer progress.
- Integrity verification.
- Media caches.
- Duplicate avoidance.
- Atomic completion of downloaded files.

Avoid transferring the same unchanged media repeatedly.

Media synchronization should not unnecessarily interrupt active
playback.

Permit operators to upload and distribute media through the
Show Engine's web interface.

## 28. Engine discovery and pairing

Provide automatic discovery of engines and their capabilities
where practical.

Allow manual engine configuration.

Each engine has:
- Persistent identity.
- Stable UUID.
- Human-readable name.
- Engine type.
- Protocol capabilities.
- Software version.
- Connection state.

Generate identities on first startup and retain them across
updates and reinstalls where practical.

An unpaired Playback or Capture Engine may be claimed by a
Show Engine.

Once paired, it must reject control from unrelated Show Engines.

Support release/unpairing from both:
- The Show Engine.
- The paired engine's local interface.

Authenticate communication between engines.

Do not rely on UUIDs alone as authentication credentials.

A redundant Show Engine pair should be able to control the
same paired devices as one logical Show Engine deployment
without allowing unrelated engines to take control.

## 29. Engine connection loss

If a Playback Engine loses its Show Engine connection:
- Continue its current playback for a configurable grace period.
- Attempt reconnection.
- Report connection-loss state locally.
- If reconnection attempts fail, fade to black and stop playback.

Make the behavior configurable where appropriate.

Provide clearly defined reconnection and recovery behavior.

Do not allow disconnected browser clients to queue changes for
later submission.

The authoritative Show Engine controls state.

A browser that disconnects should indicate that it is offline,
disable unsafe editing actions, and reload authoritative state
after reconnecting.

## 30. Display outputs

Playback Engines should discover available displays.

Support configurable output windows:
- Windowed.
- Fullscreen.
- Borderless fullscreen.
- Selected display.
- Borderless windows spanning multiple configured displays.

Allow output resolution and placement configuration.

Support multiple simultaneous display outputs where hardware
permits.

Support virtual video outputs and virtual cameras where feasible.

## 31. Magic boards and magic pages

Provide two user-configurable interface types.

### Magic boards

Desktop-oriented, freeform operator-control surfaces.

Allow:
- Custom layout.
- Fixture indicators.
- Fixture selection.
- Group controls.
- Buttons.
- Labels.
- Shapes.
- Faders.
- Cue controls.
- Timeline controls.
- Output controls.
- Status indicators.

Allow operators to represent the physical layout of their venue.

### Magic pages

Responsive layouts optimized for mobile devices, tablets, and
touchscreens.

Provide:
- Buttons.
- Faders.
- Group controls.
- Logical sections.
- Status indicators.
- Configurable arrangement.

Magic boards and magic pages are stored per show.

They must be exportable into other show files.

Do not require users to build a 3D venue model to use magic boards.

## 32. OSC and MIDI integration

Support OSC and MIDI for external control and automation.

Provide configurable:
- Inputs.
- Outputs.
- Device connections.
- Address and message mappings.
- Trigger mappings.
- Parameter mappings.

Support OSC and MIDI timeline tracks that send configured
messages at specific timeline positions.

Support incoming messages triggering permitted show operations.

Allow mapping physical control surfaces where practical.

Do not prioritize ETC Paradigm-specific integration at this stage.

## 33. Rehearsal sandbox and visualizer

Provide a rehearsal sandbox that prevents real-world output.

Sandbox behavior must be unmistakable.

When enabling sandbox mode:
- Clearly indicate its active state.
- Prevent physical lighting output.
- Prevent unintended real audio and video output.
- Allow simulated programming and playback.
- Provide a clear transition back to actual output.

Provide a basic real-time lighting visualization.

Optionally provide a 3D visualizer using Three.js or an appropriate
alternative.

The 3D visualizer should support:
- Configurable venue geometry.
- Fixture placement.
- Fixture orientation.
- Color.
- Intensity.
- Moving lights.
- Beam visualization.

The 3D visualizer is optional.

Do not hard-code the Scottsbluff auditorium or any other venue.

## 34. Multi-user support and authentication

Require users to log in.

Support multiple simultaneous web clients.

Keep initial roles simple:

### Viewer
Read-only access to permitted information.

### Kiosk
Restricted access to assigned magic boards or magic pages.
Intended for mounted Android tablets and similar devices.

### Show User
Permission to program and operate shows as authorized.

Enforce permissions on the backend, not only through frontend
visibility.

Synchronize shared application state through the Show Engine.

Provide:
- Session management.
- User identity.
- Change attribution.
- Login security.
- Concurrent editing safeguards.
- Clearly reported failed or conflicting edits.

Never treat offline browser state as authoritative.

## 35. Redundant Show Engines

Support optional redundant Show Engine deployments.

Allow two Show Engines on separate machines to synchronize
their authoritative show and runtime states.

Use an active/standby architecture initially.

Synchronize:
- Loaded show.
- Fixture patch.
- Cue sheets.
- Timelines.
- Programming changes.
- Current fixture state.
- Cue playback state.
- Timeline playback state.
- Routing configuration.
- Connected engine information.
- Relevant runtime configuration.

Automatic failover requires Witness participation.

Support multiple independent Witness instances.

Do not permit automatic failover without an appropriate quorum
and a safe mechanism for preventing simultaneous active leaders.

Prevent split-brain conditions.

Use leader terms, leases, fencing, or an equivalently robust
architecture so two Show Engines cannot independently issue
conflicting authoritative control instructions.

If safe automatic failover cannot be established, provide a
clearly indicated manual recovery process.

Do not advertise transparent failover until it has been tested
under realistic network partitions and process failures.

## 36. System status

Provide a dedicated status workspace with tabs.

Include:
- Show Engine status.
- Redundancy status.
- Witness status.
- Playback Engine status.
- Capture Engine status.
- Network status.
- Lighting output status.
- Media synchronization.
- Timecode status.
- System logs.
- Resource utilization.

Do not calculate media statistics solely at the Show Engine.

A media stream may travel directly between Capture and Playback
Engines.

Collect relevant statistics from the actual processing endpoints.

Where supported without unacceptable performance impacts, report:
- Frame rate.
- Dropped frames.
- Network throughput.
- Latency.
- CPU usage.
- GPU usage.
- Memory usage.
- Storage availability.

## 37. Updates

Support software updates for the PilotAV engine components.

Allow configurable update repositories and channels.

Prepare for official updates distributed through PilotAV's
infrastructure.

Support:
- Version discovery.
- Update availability notifications.
- Downloading.
- Verification.
- Compatibility checks.
- Controlled installation.
- Rollback where practical.

Do not interrupt a running show to install updates.

Updates should be on demand or explicitly scheduled.

Preserve engine identity, configuration, and show data.

## 38. Cloud services

The core PilotAV platform is free and open source.

The local application must work independently of cloud services.

Prepare the architecture to eventually support optional paid
cloud services, including:
- Secure remote engine access.
- Remote management.
- Remote monitoring.
- Optional cloud backups.
- Fleet management.
- Remote support.

Do not make a paid subscription necessary for core lighting,
video, audio, cue, timeline, or local engine functionality.

Do not expose engines directly to the internet by default.

Cloud functionality should be isolated from core local operation.

Use the PilotAV brand and pilotav.com/pilotav.net domains where
appropriate.

Do not assume that cloud infrastructure already exists.

## 39. Reliability and performance

PilotAV is intended for real production environments.

Prioritize:
- Stable lighting output.
- Consistent playback timing.
- Low operator-interface latency.
- Reliable state persistence.
- Predictable automation.
- Low CPU overhead.
- Efficient GPU utilization where applicable.
- Fault isolation.
- Recovery from process failures.
- Recovery from network interruptions.

The frontend must not be responsible for real-time lighting
output or authoritative automation evaluation.

Closing a browser window must not stop a running show.

The Show Engine and other engines should continue functioning
independently of their configuration interfaces.

Design for large fixture counts, multiple universes, long
timelines, many keyframes, and multiple simultaneous clients.

Use efficient rendering techniques and virtualization where
needed.

Avoid unnecessary deserialization, per-frame allocations, repeated
sorting, and blocking network or disk operations on real-time
execution paths.

## 40. Testing and verification

Implement meaningful automated tests.

Include:
- Fixture parameter evaluation.
- Fixture profile mapping.
- Universe mapping.
- sACN and Art-Net packet generation.
- Keyframe interpolation.
- Clip trimming and splitting.
- Range copy/paste.
- Group membership changes.
- Automation priority resolution.
- Cue recording semantics.
- Cue delay and fade.
- Timeline cue pause behavior.
- Next Cue behavior.
- Per-cue looping.
- Nested timelines.
- Show persistence.
- Show format migration.
- Authentication and permissions.
- Engine pairing.
- Media integrity.
- Failover and split-brain prevention.

Provide integration tests between engine processes.

Test the actual browser interface.

Do not count simulated or placeholder functionality as a completed
production feature.

Keep the distinction between implemented, simulated, partially
implemented, and planned functionality clear.

## 41. Development process

Begin by inspecting the existing repository, license, and any
supplied HTML prototypes.

Create:
- README.md.
- docs/requirements.md.
- docs/architecture.md.
- docs/roadmap.md.
- docs/show-format.md.
- docs/protocols.md.
- docs/licensing.md.

Preserve this complete specification in the repository.

Create a modular architecture and implement actual functionality.

Prioritize the first usable end-to-end lighting workflow:

1. Show Engine startup.
2. Browser login.
3. Fixture patching.
4. Group creation.
5. Command-line fixture selection and programming.
6. Real sACN output with explicit output enable.
7. Cue recording and playback.
8. Clip-based lighting timeline programming.
9. Independent parameter keyframes.
10. Show-file saving and restoration.
11. Validation with simulated and actual lighting output.

Then continue with the remaining features described above.

This implementation order is not a reduction of project scope.

Do not stop after generating architectural notes or a mock
frontend.

Keep the project buildable and runnable after each milestone.

Use clear implementation boundaries so adding future features
does not require replacing the core architecture.

Run formatting, linting, build verification, automated tests,
and dependency-license checks.

Test the Windows GNU target.

Document any limitations that cannot currently be resolved.

Make local Git commits at logical development milestones.

Do not push changes to GitHub unless explicitly instructed.

Make reasonable implementation decisions independently when
they do not materially conflict with this specification.

Ask questions only when a missing decision significantly affects
architecture, data integrity, licensing, or intended behavior.

The goal is to build a real professional production platform,
not merely to make a visually convincing demonstration.