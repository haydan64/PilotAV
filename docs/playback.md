# PilotAV Playback

Run PilotAV-Setup and choose Engine, Playback or Both. The console installer copies the selected executables and documentation to your chosen directory. It leaves shows, configuration, caches and unselected components in place. Close any running copy in that directory before upgrading. Start the desired executable from that folder. No services or drivers are installed.

## First playback

1. Launch pilotav-show. Open the address printed in its console and sign in as operator. The console prints a temporary password unless PILOTAV_OPERATOR is set. Keep HTTP traffic on a trusted, isolated AV network or inside a protected tunnel.
2. Open **Media** to upload, search and check file usage. Files stay outside shows in the Show data directory under media, or in PILOTAV_MEDIA. Back them up separately. After claiming the computer, add its track as described below.
3. Install **Playback** on each receiving computer. Run pilotav-playback. Accept the detected local Show address or paste the remote Show console URL. Choose 1 for local display and audio. The receiver announces itself to this Show Engine only. No manual pairing code is required.
4. Open **Playback** on Show and choose **Claim** beside the available computer. Check its name and device ID first. The default assignment is Program. Only the claiming Show Engine can control the receiver. The local rendering window opens in your default browser. Use the printed link in Chrome or Edge if needed. Keep this tab visible and the process running. **Start output** enables the display, sound and any selected adapter. **Mute** affects local audio. Select **Displays** or move the window to a monitor, then choose **Fullscreen**. Escape returns to windowed mode.
5. The main timeline supplies time. Place a file at 9.45 seconds and seek to 23.45 to see media time 14. Paused playback shows a still. Embedded clips follow their parent's time and trims. Later layers composite over earlier layers. Empty space is black. Other outputs can follow the same show with additional processes. Use one Playback instance per operating system user.
6. The **Playback** tab automatically refreshes connection state, media transfers and presented frame times. Choose **Change** to route an engine live. For example, assign both side screens to Program and a third computer to Lobby. Assign clips to those same names. Each receiver downloads its own scheduled media. Stop output locally before closing the renderer. Closing the Playback process preserves ownership. During connection loss, Playback extrapolates the last clock for PILOTAV_GRACE seconds (default 3), fades to black over one second and stops decoding. It retries the same address and resumes at the current position on reconnect. Disarming and opening a show stop active outputs while preserving ownership.

## Programming a Playback Engine

Choose **Timeline → + Playback track**, pick a claimed computer and click **Add**. The same choice is available under **+ Tracks → Playback Engine**. Use + Row to add several different computers together. Each lane starts empty. An offline claimed engine remains selectable for programming.

Use **+ Clip** beside the computer name to add at the playhead or click a blank time on that lane. Select a library file and set its source in-point, length, volume, opacity and fades. Click a clip to edit or delete it. Drag to move it, holding Ctrl to bypass snapping. Clips in one lane must not overlap. Right-click a lane for track removal. Save the show to retain edits.

A computer track follows its device ID even if the shared output assignment changes. To mirror a clip across an output, right-click the ruler and choose **Add shared output clip**. Existing shared clips continue to work and direct video layers composite on top within the timeline.

## Ownership

Once claimed, start Playback again to reconnect to its owner automatically. Show keeps its pairings and output assignments in playback-pairs.json in its data directory. Playback keeps its owner record under PilotAV/Playback in the current user's local application data directory (XDG state on Linux). Protect these files. Changing media cache, restarting either process or losing connectivity does not unlock the receiver. The initial exchange uses the trusted local network. Subsequent schedules and releases use per-receiver authenticated responses. HTTP does not encrypt the initial pairing or media.

To transfer ownership, choose **Remove** in the owning console. An offline receiver must reconnect once to collect its release. Close and restart Playback to offer it to another Show Engine. If the owner is unavailable, close Playback and run `./pilotav-playback.exe --reset` in its directory under the same Windows account (Linux uses `./pilotav-playback --reset`). This clears local ownership without deleting cached media. A stale offline entry at the old console can be removed there.

## Output adapters

Display and default-device audio use browser decoding and a 1280 × 720 composition. Optional adapters receive this composite as video only at a target 30 fps. They require locally supplied runtimes. Choose one alongside the local display.

- **camera** uses Python with numpy, pyvirtualcam and an installed compatible virtual camera driver. Set PILOTAV_PYTHON to the interpreter path if needed.
- **omt** needs PILOTAV_LIBOMT set to the absolute path to the trusted 64-bit libomt native library and its libvmx runtime dependencies. PILOTAV_OMT_NAME defaults to PilotAV.
- **srt:IP:port** sends H.264 MPEG-TS as an SRT caller. Start a listener first. Set PILOTAV_FFMPEG to an FFmpeg executable with libx264 and libsrt. This output has no passphrase configuration. Use a protected network.

The adapter worker bounds queued frames, drops excess frames and exits after inactivity. Validate throughput, timing and driver support on the target machine before use. There is no genlock or hard frame guarantee. Network audio, automatic discovery, persistent individual pairing, advanced composition and output switching remain future work.

## Configuration and builds

PILOTAV_SHOW (IP:port) and PILOTAV_VIDEO_OUT supply the console choices. Setting PILOTAV_SHOW suppresses browser launch and defaults to display only. PILOTAV_CACHE defaults to pilotav-cache. It holds the device identity and hash-verified files. PILOTAV_PLAYER_NAME names the device. PILOTAV_PLAYBACK_PORT defaults to 8732 on loopback. Keep the private rendering URL local.

Build with cargo build --release --locked then python tools/package.py using Python 3.11+. The script tests each choice and writes target/installer/PilotAV-Setup with the host executable suffix. Command line installation supports engine, playback or both followed by a directory.
