# Protocols
Lighting packets use UDP. E1.31 data uses port 5568 and ArtDMX uses 6454. Test against a loopback receiver before connecting a dedicated lighting network. Stopping transmission may leave receivers holding their last look. Configure loss behavior at the receiver.

MIDI, OSC, RDM and external timecode adapters require separate interoperability tests. No proprietary SDKs are distributed.

## OBS timeline control

1. Enable the WebSocket server in OBS Studio under Tools → WebSocket Server Settings. PilotAV uses [OBS WebSocket v5](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md#media-inputs) at `127.0.0.1:4455` by default. Set `PILOTAV_OBS_ADDR` to a numeric IP and port on the Show Engine to override it. Enable authentication and supply `PILOTAV_OBS_PASSWORD` in the engine process environment before starting it. Keep the password out of the show, browser and repository. The connection uses plain WebSocket, so restrict access to localhost or a trusted, isolated network.
2. In OBS, put a seekable **Media Source** or **VLC Video Source** on Program. In PilotAV, select a timeline and choose **+ Tracks…**, select **OBS program** and click **Add**. Use **+ Scene** at the playhead or right-click a time on the OBS lane and choose **Add scene here**. Pick from the connected OBS scene collection and enter a start time in seconds. **Refresh** queries the [OBS scene list](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md#getscenelist) again. Click a clip to edit, drag to move, or right-click to delete. Save the show to retain the clips. Scene names must still exist in OBS. Open **Outputs**, select the timeline if prompted, and check the device when ready to affect Program. The engine immediately aligns enabled sources, including those in enabled groups and nested scenes. Shared sources move everywhere they are used. Audio-only files loaded through these same source types may also follow. Preview-only items, browser players, captures and media without a positive reported duration are skipped.
3. Click or drag the time ruler to seek. With scene clips, the last clip at or before the playhead selects Program and sets the media clock. At 10.5 seconds, a clip starting at 8 seconds seeks to 2.5 seconds. Each clip lasts until the next, including repeats of the same scene. Before the first clip PilotAV waits without switching Program. Seeking back before the first clip resets media from the last controlled scene when it is still on Program. An empty track is silent. Embedded scenes use the child clip’s local time. **Play** runs OBS at its configured speed (use 100%). **Pause** holds the current time. **Stop** pauses and returns to zero. Shorter videos hold near their final frame. The longest available source can extend the timeline.
4. Unchecking a device releases control and leaves playback as-is. To reset videos first, press **Stop** and wait for OBS to follow. The Magic Sheet **Stop all outputs** action, disabling OBS, removing the track or opening or creating a show clears restart recovery. If linked at shutdown, the engine restores the matching playhead on startup. Re-enable OBS explicitly. It keeps the OBS track and cursor locally in `obs-resume.json`, updated on edits and every 250 ms during playback. Save the show and timeline first. Lighting starts disarmed. Closing the browser leaves the engine running. OBS control works independently of lighting output.

### OBS source automation

Expand the caret next to **OBS**, pick a scene clip, and expand a source. **Refresh** rereads OBS. The labels show the last values read from OBS. Click in the shaded lane to add a key, drag to edit time or value, and right-click to delete or change interpolation. On the first edit after the clip start, PilotAV adds the source's initial value at time zero. Moving that clip moves its automation.

- **Visibility** and **Mute** are held on/off switches. Use the top of the lane for on and the bottom for off.
- **Volume** runs from silence to 100% (unity gain) with Linear, Smooth or Hold interpolation. OBS shares volume and mute across all uses of that input. Visibility is specific to the item within its containing scene or group.
- Only keyed controls are written. They keep their last value until changed. Missing or renamed items are skipped. Check shared audio before enabling OBS. The [OBS WebSocket commands](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md#setsceneitemenabled) operate on the live scene collection.

The engine follows one timeline by name. Reordering it preserves the link. Scrubbing waits for 110 ms of quiet before seeking to the latest position. OBS plays at its own speed between transport changes. Delayed cursor reports no longer trigger periodic correction seeks. Seek explicitly to realign media. Decoding, network delays and keyframe spacing affect accuracy. This is timeline chase without frame lock or external LTC/MTC input. On disconnect the engine retries every two seconds and resumes at the current playhead. Rehearse scene switches and check media duration and seek behavior before a live show.

### Multiple OBS devices

The Outputs menu shows OBS devices only when the show contains an OBS track. Each device can follow one timeline at a time. Multiple devices can follow the same timeline. They receive the same scene names and source automation, so match those names and scene item IDs across the receivers. Use separate timelines for different programming. Unchecking one device leaves the others linked.

For multiple connections, create `obs-devices.json` in the Show Engine data directory and restart the engine. This local file replaces the single `PILOTAV_OBS_ADDR` endpoint. Include the local device if you use it. For example, on an isolated network you could use

```json
[
  {"name":"OBS Stage","address":"127.0.0.1:4455","password_id":"STAGE"},
  {"name":"OBS Lobby","address":"192.168.1.25:4455","password_id":"LOBBY"}
]
```

Set `PILOTAV_OBS_PASSWORD_STAGE` and `PILOTAV_OBS_PASSWORD_LOBBY` in the engine environment. Omitting `password_id` uses `PILOTAV_OBS_PASSWORD`. Use 1–16 unique device names and numeric IP and port pairs. Keep credentials out of the file. Without a device file, the original single connection still works.

The scene dialog lets you choose where to read scenes before linking. While linked, it reads from the first linked device in configuration order. Output checkboxes indicate whether PilotAV is trying to control each device. Read the status under the device name to verify the connection.

## Network setup

Edit `pilotav-data/network.json` in the working directory or `network.json` under PILOTAV_DATA. Use local addresses assigned by the operating system. For example, replace these documentation addresses with the two addresses assigned to your controller.

```json
{
  "bind": "192.0.2.20:8731",
  "interface": "198.51.100.10",
  "subnet": "198.51.100.0/24",
  "protocol": "sacn",
  "destination": "multicast",
  "priority": 100
}
```

The web listener accepts connections at the configured bind address. Use a trusted AV network because HTTP is unencrypted. The lighting socket binds the interface address and sets IP_MULTICAST_IF for multicast. The optional subnet validates the source IP at startup. It does not change host routes or netmasks. Invalid settings or unavailable addresses stop startup instead of silently choosing another interface. Without a file or environment overrides, the web listener defaults to loopback on port 8731 and transmission is unavailable.

For sACN multicast the engine derives the destination from each mapped output universe. The last two octets are the high and low bytes of that universe. Universe 1 uses 239.255.0.1 and universe 256 uses 239.255.1.0. UDP port 5568 and multicast TTL 1 keep the output local to the lighting link. Receivers must subscribe to the desired groups. See [sACN addressing examples](https://grandocs.samcarlton.com/grandma3/2-3/network_design_protocols/).

Use a unicast receiver address instead of multicast for point-to-point output. Set destination to off to disable arming. The [environment overrides](../README.md#configuration) take precedence. Restart after changing network settings. Check Status → Lighting outputs for the effective bind addresses and per-universe destinations.

## Windows firewall

With PilotAV running on a Private AV adapter, use PowerShell from the project root. Run `.\tools\windows-firewall.ps1` for a read-only check or add `-Apply -WhatIf` to preview the rule. If needed, run `.\tools\windows-firewall.ps1 -Apply` in elevated PowerShell. Use `-Remove` to undo the rule. For a custom data directory pass `-Config` with the path to network.json.

The script scopes one inbound TCP allow rule to the running Show Engine executable, AV interface, web IP, port and directly attached IPv4 subnet. Reapply after changing these settings or the executable path. Other rules and policy can affect access. The script does not enable the firewall, change profiles, modify routing or open inbound lighting ports. An allow rule does not restrict access while the firewall is disabled. See [Microsoft's firewall rule guidance](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules).

From another AV PC use `Test-NetConnection -ComputerName <web-IP> -Port <web-port>` to check the TCP path before troubleshooting login.

## Commissioning

1. Start with PILOTAV_DEST set to off. Confirm sandbox and check the patch and raw slots. Custom profiles take ordered comma-separated lowercase names such as intensity,red,green,blue,pan,pan.fine. A fine slot references its matching coarse parameter by name and may be non-adjacent. Test dimmers before multi-attribute fixtures.
2. Run node tools/smoke.cjs --unicast-only with the debug build. Both protocols are exercised over IPv4 loopback only.
3. For a supervised test on an isolated network, set PILOTAV_INTERFACE to the local lighting address. Set PILOTAV_DEST to multicast for sACN groups or to a receiver IPv4 address for unicast. Set PILOTAV_PROTOCOL to sacn or artnet and restart. Verify addresses, protocol, slot order, output universe mapping, receiver loss behavior and starting look. Use a safe receiver configuration and keep physical overrides available.
4. Verify the destination under **Outputs** in the header before checking **Lighting**. Transmission starts immediately. Verify the receiver independently. Unchecking **Lighting** queues three termination packets per active sACN universe on the next engine tick. Art-Net stops immediately. Neither sends a blackout. Disarm and verify release before exiting the process. Opening a show also disarms output.

The implementation sends full 512-slot frames over sACN multicast, sACN unicast or Art-Net unicast. Art-Net writes the mapped number directly to the 15-bit Port-Address. Check numbering on receivers that label port zero as universe one. There is no ArtPoll, sACN synchronization, discovery or hardware certification. Keep controller.cid in the data directory across upgrades. Never clone it to another controller.

## Optional per-address priority

In Output choose Address priorities while disarmed. Enter a mapped universe and an inclusive range such as 1-12. The first edit copies the current universe priority into all 512 slots. The resulting map is independent of later universe priority edits. Use off to delete it. Zero relinquishes the address on supporting receivers. The level packet still contains every address and the configured universe priority. Verify fallback behavior on receivers that ignore PAP or lose the extension packets.

PilotAV sends the [ETC per-address priority extension](https://etclabs.github.io/sACNDocs/head/per_address_priority.html) with start code 0xDD before the first level and approximately every 800 ms. Stream termination uses three level packets. Leave PAP off for complete universe ownership. Art-Net ignores these maps.

## Controlled shutdown

Use Ctrl+C, Ctrl+Break on Windows or SIGTERM on Unix. Supervisors may start
pilotav-show with --stdin-shutdown and write a line containing shutdown.
The engine rejects new show actions, disables OBS control, withdraws remote
playback authorizations and terminates active sACN streams before leaving.
It serves stop responses for one second before draining HTTP connections.
UDP delivery and prompt receipt by disconnected players cannot be guaranteed.
Forced termination and power loss bypass cleanup. Art-Net has no equivalent
termination flag. Save edits before exit.
