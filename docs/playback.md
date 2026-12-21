# PilotAV Playback

Run PilotAV-Setup and choose Engine, Playback or Both. The console installer copies the selected executables and documentation to your chosen directory. It leaves shows, configuration, caches and unselected components in place. Close any running copy in that directory before upgrading. Start the desired executable from that folder. No services or drivers are installed.

## First playback

1. Launch pilotav-show. Open the address printed in its console and sign in as operator. The console prints a temporary password unless PILOTAV_OPERATOR is set. Keep HTTP traffic on a trusted, isolated AV network or inside a protected tunnel.
2. Open **Media** to upload, search and check file usage. Files stay outside shows in the Show data directory under media, or in PILOTAV_MEDIA. Back them up separately. In **Timeline** choose **+ Media clip**, pick a file and set its output, start time, source in-point, length, volume, opacity and fades. Click an existing clip to edit it. Save your show.
3. Open **Playback** on Show. Enter a unique computer name and the output it should receive. Choose **Add engine** for each machine. Copy its individual session key before leaving this tab or creating another key. A key grants media download and clock access and binds to the first receiver identity that checks in. Disconnect an individual engine to revoke that key, or disconnect all. Disarm, changing shows and restarting Show also revoke session keys. Media playback works independently of lighting arming.
4. Install **Playback** on each receiving computer. Run pilotav-playback, enter the reachable Show IP and port displayed in Playback (use the Show machine's AV address instead of localhost on remote computers) and that computer's key. Leave the optional adapter blank for local video and audio. The local rendering window opens in your default browser. Use the printed link in Chrome or Edge if needed. Keep this tab visible and the process running. **Start output** enables the display, sound and any selected adapter. **Mute** affects local audio. Select **Displays** or move the window to a monitor, then choose **Fullscreen**. Escape returns to windowed mode.
5. The main timeline supplies time. Place a file at 9.45 seconds and seek to 23.45 to see media time 14. Paused playback shows a still. Embedded clips follow their parent's time and trims. Later layers composite over earlier layers. Empty space is black. Other outputs can follow the same show with additional processes. Use separate cache directories and ports on the same machine.
6. The **Playback** tab automatically refreshes connection state, media transfers and presented frame times. Choose **Change** to route an engine live. For example, assign both side screens to Program and a third computer to Lobby. Assign clips to those same names. Each receiver downloads its own scheduled media. Stop output locally before closing the renderer. Close the Playback process to disconnect locally or select **Disconnect all** at Show. During connection loss, Playback extrapolates the last clock for PILOTAV_GRACE seconds (default 3), fades to black over one second and stops decoding. It retries the same address and resumes at the current position on reconnect. A revoked key requires a new session.

## Output adapters

Display and default-device audio use browser decoding and a 1280 × 720 composition. Optional adapters receive this composite as video only at a target 30 fps. They require locally supplied runtimes. Choose one alongside the local display.

- **camera** uses Python with numpy, pyvirtualcam and an installed compatible virtual camera driver. Set PILOTAV_PYTHON to the interpreter path if needed.
- **omt** needs PILOTAV_LIBOMT set to the absolute path to the trusted 64-bit libomt native library and its libvmx runtime dependencies. PILOTAV_OMT_NAME defaults to PilotAV.
- **srt:IP:port** sends H.264 MPEG-TS as an SRT caller. Start a listener first. Set PILOTAV_FFMPEG to an FFmpeg executable with libx264 and libsrt. This output has no passphrase configuration. Use a protected network.

The adapter worker bounds queued frames, drops excess frames and exits after inactivity. Validate throughput, timing and driver support on the target machine before use. There is no genlock or hard frame guarantee. Network audio, automatic discovery, persistent individual pairing, advanced composition and output switching remain future work.

## Configuration and builds

PILOTAV_SHOW (IP:port), PILOTAV_PLAYBACK_KEY and PILOTAV_VIDEO_OUT supply the console choices. Setting PILOTAV_SHOW suppresses browser launch and defaults to display only. PILOTAV_CACHE defaults to pilotav-cache. It holds the device identity and hash-verified files. PILOTAV_PLAYER_NAME names the device. PILOTAV_PLAYBACK_PORT defaults to 8732 on loopback. Keep the private rendering URL local.

Build with cargo build --release --locked then python tools/package.py using Python 3.11+. The script tests each choice and writes target/installer/PilotAV-Setup with the host executable suffix. Command line installation supports engine, playback or both followed by a directory.
