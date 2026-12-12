# Protocols

## Art-Net

- Default UDP port: 6454.
- ArtDmx validates the header, opcode, version, even payload length from 2 to 512 bytes, and 15-bit Port-Address.
- Channels are 1–512. Missing channels within short payloads remain unknown.
- Sequence zero disables ordering. The monitor counts duplicates, older packets, and gaps.
- `AUTO_LOCK` retains the first valid source until timeout. `HTP_MERGE` takes the highest value from up to two sources, with a 10-second hold.
- ArtPollReply requires an official OEM code. Tests cover 1, 4, 5, and 255 universes and reject 256.

## MIDI

- `midir` enumerates inputs. Supported events are CC 0–119, Note On, and Note Off.
- Note On with velocity zero counts as Note Off.
- The engine ignores SysEx, real-time, transport, and Channel Mode messages.
- An open port remains valid during silence. Learn runs for 15 seconds and requires explicit confirmation.

## Global Caché CC

- TCP uses port 4998 and carriage-return framing.
- The client supports `getversion`, `getdevices`, `getstate`, and `setstate`.
- Only connectors in advertised `RELAY` modules qualify.
- A qualifying IP2CC reports `device,1,3 RELAY` and uses `1:1` through `1:3`.
- A successful write must confirm the connector and state through the documented `state` response or the IP2CC `setstate` echo.
- Each session serializes requests, reconnects with backoff, and suspends mappings when capabilities change.
