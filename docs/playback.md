# PilotAV Playback

Run PilotAV-Setup and choose Engine, Playback or Both. The console installer copies the selected executables and documentation to your chosen directory. It leaves shows, configuration, caches and unselected components in place. Close any running copy in that directory before upgrading. Start the desired executable from that folder. No services or drivers are installed.

## First playback

1. Launch pilotav-show. Open the address printed in its console and sign in as operator. The console prints a temporary password unless PILOTAV_OPERATOR is set. Keep HTTP traffic on a trusted, isolated AV network or inside a protected tunnel.
2. Create or select a timeline. Choose **Timeline → Media**. Upload a video or audio file supported by the browser on both computers. Choose the start time in seconds, source in-point, length, audio level, opacity and fades. **Program** is the default output name. Click **Add clip**. Click the resulting lane to edit or remove it. Save your show. Media is stored separately under the Show data directory in media, or in PILOTAV_MEDIA. Back it up separately.
3. In Media choose **Enable playback**. Copy the temporary key to trusted Playback computers. Anyone with the key can download media and receive the playback plan. The key grants no console editing rights. Replacing it disconnects all previous receivers. Disarm, changing shows and restarting Show also revoke it. Playback does not require lighting to be armed.
4. Launch pilotav-playback. Enter the Show IP and port, key and exact output name. Leave the optional adapter blank for local video and audio. The local rendering window opens in your default browser. Use the printed link in Chrome or Edge if needed. Keep this tab visible and the process running. **Start output** enables the display, sound and any selected adapter. **Mute** affects local audio. Select **Displays** or move the window to a monitor, then choose **Fullscreen**. Escape returns to windowed mode.
5. The main timeline supplies time. Place a file at 9.45 seconds and seek to 23.45 to see media time 14. Paused playback shows a still. Embedded clips follow their parent's time and trims. Later layers composite over earlier layers. Empty space is black. Other outputs can follow the same show with additional processes. Use separate cache directories and ports on the same machine.
6. In Media choose **Refresh** to see receiver status, transfer progress and the latest presented video frame. Stop output locally before closing the renderer. Close the Playback process to disconnect locally or select **Disconnect all** at Show. During connection loss, Playback extrapolates the last clock for PILOTAV_GRACE seconds (default 3), fades to black over one second and stops decoding. It retries the same address and resumes at the current position on reconnect. A revoked key requires a new session.

## Output adapters

Display and default-device audio use browser decoding and a 1280 × 720 composition. Optional adapters receive this composite as video only at a target 30 fps. They require locally supplied runtimes. Choose one alongside the local display.

- **camera** uses Python with numpy, pyvirtualcam and an installed compatible virtual camera driver. Set PILOTAV_PYTHON to the interpreter path if needed.
- **omt** needs PILOTAV_LIBOMT set to the absolute path to the trusted 64-bit libomt native library and its libvmx runtime dependencies. PILOTAV_OMT_NAME defaults to PilotAV.
- **srt:IP:port** sends H.264 MPEG-TS as an SRT caller. Start a listener first. Set PILOTAV_FFMPEG to an FFmpeg executable with libx264 and libsrt. This output has no passphrase configuration. Use a protected network.

The adapter worker bounds queued frames, drops excess frames and exits after inactivity. Validate throughput, timing and driver support on the target machine before use. There is no genlock or hard frame guarantee. Network audio, automatic discovery, persistent individual pairing, advanced composition and output switching remain future work.

## Configuration and builds

PILOTAV_SHOW (IP:port), PILOTAV_PLAYBACK_KEY, PILOTAV_OUTPUT and PILOTAV_VIDEO_OUT supply the console choices. Setting PILOTAV_SHOW suppresses browser launch and defaults to display only. PILOTAV_CACHE defaults to pilotav-cache. It holds the device identity and hash-verified files. PILOTAV_PLAYER_NAME names the device. PILOTAV_PLAYBACK_PORT defaults to 8732 on loopback. Keep the private rendering URL local.

Build with cargo build --release --locked then python tools/package.py using Python 3.11+. The script tests each choice and writes target/installer/PilotAV-Setup with the host executable suffix. Command line installation supports engine, playback or both followed by a directory.
