# Spike 0.a: which codec do the phones offer?

Runs a Cast receiver on a Mac, in Docker, and logs each phone's mirroring OFFER.
Status: **not yet built or run.**

1. Install and start Docker Desktop. Put the Mac and the phone on the same Wi-Fi (no guest network, no VPN).
2. Run `./run-mac.sh`. The first run compiles the receiver. Allow incoming connections if macOS asks.
3. On the phone: Google Home > Favorites or Devices > Cast my screen, or the Cast / Smart View quick tile. Pick `JetKVM-Spike`.
4. Keep the phone's screen moving for about 30 seconds, then stop. Repeat with the other phone.

| Output | Meaning |
|---|---|
| nothing after `listener ready` | The phone did not find or reach the Mac: network, firewall or VPN |
| `sender connected`, then `disconnected`, no OFFER | The phone rejected the receiver: identity or an unanswered request; see the log |
| `mirroring OFFER offered=[...]` | **The answer.** Lists every offered codec, e.g. `1:h264`, `2:vp8` |
| `CAPTURE ... frames` | Video arrives and is decrypted |

`out/session-*.log` holds every Cast message, including the raw OFFER. `out/session-*-N.h264` is the captured video when the phone sends H.264; use it for spike 0.b. Both files record what was on the phone's screen or its network details, so do not commit or share them.

The receiver code and the borrowed identity come from [castaway](https://github.com/schlarpc/castaway) (MIT), fetched at a pinned commit while the image builds. Neither is stored in this repository (N3). The identity is used from its offline table; the tool contacts no vendor server.
