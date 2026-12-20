# Protocols
Lighting packets use UDP. E1.31 data uses port 5568 and ArtDMX uses 6454. Test against a loopback receiver before connecting a dedicated lighting network. Stopping transmission may leave receivers holding their last look. Configure loss behavior at the receiver.

Media, MIDI, OSC, RDM and timecode adapters require separate interoperability tests. No proprietary SDKs are distributed.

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

## Commissioning

1. Start with PILOTAV_DEST set to off. Confirm sandbox and check the patch and raw slots. Custom profiles take ordered comma-separated lowercase names such as intensity,red,green,blue,pan,pan.fine. Fine bytes immediately follow the coarse slot. Test dimmers before multi-attribute fixtures.
2. Run python tools/smoke.py with the debug build. Both protocols are exercised over IPv4 loopback only.
3. For a supervised test on an isolated network, set PILOTAV_INTERFACE to the local lighting address. Set PILOTAV_DEST to multicast for sACN groups or to a receiver IPv4 address for unicast. Set PILOTAV_PROTOCOL to sacn or artnet and restart. Verify addresses, protocol, slot order, output universe mapping, receiver loss behavior and starting look. Use a safe receiver configuration and keep physical overrides available.
4. Enable output in Output and confirm the destination. Verify the receiver independently. Disarm stops sends. It does not send a blackout or stream termination sequence. Opening a show also disarms output.

The implementation sends full 512-slot frames over sACN multicast, sACN unicast or Art-Net unicast. Art-Net writes the mapped number directly to the 15-bit Port-Address. Check numbering on receivers that label port zero as universe one. There is no ArtPoll, sACN synchronization, discovery, persistent source CID or hardware certification.
