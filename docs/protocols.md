# Protocols
Lighting packets use UDP. E1.31 data uses port 5568 and ArtDMX uses 6454. Test against a loopback receiver before connecting a dedicated lighting network. Stopping transmission may leave receivers holding their last look. Configure loss behavior at the receiver.

Media, MIDI, OSC, RDM and timecode adapters require separate interoperability tests. No proprietary SDKs are distributed.

## Commissioning

1. Start with PILOTAV_DEST unset. Confirm sandbox and check the patch and raw slots. Custom profiles take ordered comma-separated lowercase names such as intensity,red,green,blue,pan,pan.fine. Fine bytes immediately follow the coarse slot. Test dimmers before multi-attribute fixtures.
2. Run python tools/smoke.py with the debug build. Both protocols are exercised over IPv4 loopback only.
3. For a supervised test on an isolated network, set PILOTAV_INTERFACE and PILOTAV_DEST to the appropriate local and receiver IPv4 addresses. Set PILOTAV_PROTOCOL to sacn or artnet and restart. Verify addresses, protocol, slot order, output universe mapping, receiver loss behavior and starting look. Use a safe receiver configuration and keep physical overrides available.
4. Enable output in Output and confirm the destination. Verify the receiver independently. Disarm stops sends. It does not send a blackout or stream termination sequence. Opening a show also disarms output.

The implementation sends full 512-slot unicast frames. Art-Net writes the mapped number directly to the 15-bit Port-Address. Check numbering on receivers that label port zero as universe one. There is no multicast membership management, ArtPoll, sACN synchronization, discovery, persistent source CID or hardware certification.
