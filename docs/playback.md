# PilotAV Playback

Run PilotAV-Setup and choose Engine, Playback or Both. The console installer copies the selected executables and documentation to your chosen directory. It leaves shows, configuration, caches and unselected components in place. Close any running copy in that directory before upgrading. Start the desired executable from that folder. The Windows Playback install includes pilotav_camera.dll. Close capture applications before upgrading. No services or kernel drivers are installed.

## First playback

1. Launch pilotav-show. Open the address printed in its console and sign in as operator. The console prints a temporary password unless PILOTAV_OPERATOR is set. Keep HTTP traffic on a trusted, isolated AV network or inside a protected tunnel.
2. Open **Media** to upload, search and check file usage. Files stay outside shows in the Show data directory under media, or in PILOTAV_MEDIA. Back them up separately. After claiming the computer, add its track as described below.
3. Install **Playback** on each receiving computer. Launch pilotav-playback and leave it running. An unpaired instance waits for an invitation on UDP 8734. Keep that port restricted to the trusted Show computer. Playback needs an installed Chromium-based browser and a logged-in graphical session for physical displays.
4. In Show Engine open **Playback**, enter the receiver's IPv4 address, and choose **Connect computer**. For a receiver on the same computer use the address Show is bound to. Check the computer name and device ID, then choose **Claim**. Existing pairs reconnect without another invitation.
5. Select **Configure** beside the computer. Choose the shared feed, disconnect grace period and up to eight named destinations. Enable the destinations you want to run. Set each destination's resolution and target frame rate. Choose video and audio destinations independently. Select a display for windowed or fullscreen output. Set the audio level separately. Zero mutes it. For a second independent feed, set **Source** to a named shared feed. Leave it blank to render this computer's timeline track over the shared feed. For example, two windows can mirror Program while a third shows Lobby alone.
6. Choose **Save configuration**, then **Start** beside the receiver when ready. Saving never starts output. Each enabled destination gets a dedicated renderer. **Stop** closes them before editing settings. The receiver table reports rendering and adapter errors. If the browser window closes unexpectedly, stop and start the receiver outputs again.
7. The main timeline supplies time. Place a file at 9.45 seconds and seek to 23.45 to see media time 14. Paused playback shows a still. Embedded clips follow their parent's time and trims. Later layers composite over earlier layers. Empty space is black. Use one Playback instance per operating system user.
8. During connection loss, Playback extrapolates the last clock for the configured grace period (default 3 seconds), fades to black over one second and closes managed outputs. A local watchdog checks expiration every 100 ms. An unreachable receiver cannot receive immediate disarm. The desk shows STOP UNCONFIRMED until the receiver reports the matching stop number with no managed channels. Start requests must echo the current startTicket from the device list. Stops, configuration changes and player restarts invalidate previous confirmations. Stops require no ticket. Refresh old browser windows and upgrade both components together. Windows assigns each launched renderer to a private kill-on-close job. If assignment fails the renderer is stopped and the launch error is reported. Older players cannot confirm stops. It retries the same address and resumes on reconnect to the same session. Disarming, opening a show, or restarting either engine stops output without removing ownership. Start again from Show Engine.

## Programming a Playback Engine

Choose **Timeline → + Playback track**, pick a claimed computer and click **Add**. The same choice is available under **+ Tracks → Playback Engine**. Use + Row to add several different computers together. Each lane starts empty. An offline claimed engine remains selectable for programming.

Use **+ Clip** beside the computer name to add at the playhead or click a blank time on that lane. Select a library file and set its source in-point, length, volume, opacity and fades. Click a clip to edit or delete it. Drag to move it, holding Ctrl to bypass snapping. Clips in one lane must not overlap. Right-click a lane for track removal. Save the show to retain edits.

A computer track follows its device ID even if the shared output assignment changes. To mirror a clip across an output, right-click the ruler and choose **Add shared output clip**. Existing shared clips continue to work and direct video layers composite on top within the timeline.

## Ownership

Once claimed, start Playback again to reconnect to its owner automatically. Show keeps its pairings and output assignments in playback-pairs.json in its data directory. Playback keeps its owner record under PilotAV/Playback in the current user's local application data directory (XDG state on Linux). Protect these files. Changing media cache, restarting either process or losing connectivity does not unlock the receiver. The initial exchange uses the trusted local network. Subsequent schedules and releases use per-receiver authenticated responses. HTTP does not encrypt the initial pairing or media.

To transfer ownership, choose **Remove** in the owning console. An offline receiver must reconnect once to collect its release. Close and restart Playback to offer it to another Show Engine. If the owner is unavailable, close Playback and run `./pilotav-playback.exe --reset` in its directory under the same Windows account (Linux uses `./pilotav-playback --reset`). This clears local ownership without deleting cached media. A stale offline entry at the old console can be removed there.

## Output adapters

### Audio routing

On each destination card, choose **Audio destination** separately from **Video destination**. Use **Off** for silent outputs, **Default speakers** for the system output, or select a specific Windows playback device. A disconnected selection reports an error. Reopen Configure and reselect it if Windows renumbers the device. Choose **Off · audio only** under video to route audio without a picture. Add another card with the same source to send sound to multiple destinations. Avoid routing the same audio twice to one mixer.

For OBS on Windows, name the card Program, choose **Virtual camera** and **PilotAV virtual microphone**, set the volume, save, then start the receiver. In the OBS Video Capture Device properties choose **PilotAV Program**, enable **Use custom audio device**, and select **PilotAV Program Mic**. The microphone is a 64-bit DirectShow device in the Playback user session. It does not install a system-wide Windows recording endpoint. Stop unregisters it. The virtual microphone sends stereo PCM at 48 kHz. Windows speaker outputs use shared-mode WASAPI at the endpoint mix rate for 48 and 96 kHz devices. Other mix rates use Windows conversion from 48 kHz. Clip fades and volume precede output volume. Audible clips stay at normal speed during small timing differences. Seeks and large clock changes still reposition the clip. The local route is separate from SRT and OMT video. It does not embed audio in network streams. Existing configurations retain default speaker audio on display outputs and silence elsewhere.

### Video adapters

Some adapters need additional runtimes. All destination choices are made in Show Engine. Keep executable paths under the control of the local installer.

- **Virtual camera** on 64-bit Windows uses the bundled Rust DirectShow source. Set the output name to Program, for example, and choose **Start**. In 64-bit OBS on that computer, running as the same Windows user, add a **Video Capture Device** and choose **PilotAV Program**. Use the device default resolution and frame rate. Each camera has one fixed format while active. Use distinct output names to publish independent cameras. After a format change, reopen the capture device. Stop removes the current user's camera registrations and existing captures go black. After an abnormal exit, start and stop the same named outputs to clear stale registrations. Media Foundation-only clients and 32-bit clients are unsupported.
- On Linux set PILOTAV_CAMERA_DEVICE to a dedicated V4L2 loopback device such as /dev/video10. This output requires FFmpeg. On macOS set PILOTAV_CAMERA_BRIDGE to an operator-provided native executable taking width, height and fps arguments and reading packed RGBA frames on standard input. No macOS camera bridge is bundled. Both adapters need platform validation.
- **omt** uses the trusted 64-bit libomt and libvmx runtimes installed beside the Playback executable. PILOTAV_LIBOMT can also point to an absolute library path. Choose the OMT source name in Configure.
- **SRT** sends H.264 MPEG-TS as an SRT caller. Start a listener first. Set PILOTAV_FFMPEG to an FFmpeg executable with libx264 and libsrt. This output has no passphrase configuration. Use a protected network.

## Concert clock checks

Each signed schedule contains the main position from a lighting tick, its age when the clock request was sampled, and a discontinuity number for explicit jumps. Playback estimates network travel using the request midpoint. It rejects active schedules with sample age above one second. A small seek realigns the decoder even during continuous playback. A paused seek keeps the clock stopped. Enable lighting preview to inspect a released timeline alongside video.

On browsers supporting VideoFrame the renderer retains at most three decoded surfaces per playing video and selects a due presentation timestamp. Older browsers fall back to direct video rendering. The queue is cleared on seeks and layer removal. Muted clips can adjust playback speed to chase drift. There is no display genlock, audio device latency calibration or guarantee of exact frame delivery.

After a debug workspace build, run node tools/concert.test.cjs with playwright-core available and UDP 5568 free. The default browser is headless Edge. Set TEST_BROWSER=chrome to use Chrome. The test generates an eight-second 30 fps VP8 clip locally, reads its frame numbers from rendered pixels and compares them with a loopback dimmer ramp. It uses a temporary profile under target, no physical output adapters, and no external media. Its five-frame failure threshold detects gross divergence. It is not a production acceptance threshold.

The adapter worker bounds queued frames and drops excess frames when busy. Windows cameras stay registered until Stop and output black after two seconds without a new frame. Validate throughput, timing and driver support on the target machine before use. There is no genlock or hard frame guarantee. Network audio, automatic discovery, advanced composition and seamless live output switching remain future work.

## Configuration and builds

Playback stores its identity and hash-verified files in pilotav-cache. The internal rendering service is loopback-only on port 8732. No local browser setup is required. The Show Engine stores configuration alongside receiver ownership. The Start command is scoped to the running receiver session and is never persisted.

Build with cargo build --release --locked then node tools/package.cjs using Node 22 or later on the build machine. The script tests each choice and writes target/installer/PilotAV-Setup with the host executable suffix. Command line installation supports engine, playback or both followed by a directory.
