# Protocols
Lighting packets use UDP. E1.31 data uses port 5568 and ArtDMX uses 6454. Test against a loopback receiver before connecting a dedicated lighting network. Stopping transmission may leave receivers holding their last look. Configure loss behavior at the receiver.

Media, MIDI, OSC, RDM and timecode adapters require separate interoperability tests. No proprietary SDKs are distributed.
