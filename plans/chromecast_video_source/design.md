# Design & requirements: Google Cast video source for the JetKVM Mini

Status: **planning only, no code written.** Written against `jetkvm/mini` @ `8341fc9` (2026-12-18).
Companion file: [`plan.md`](./plan.md) — the step-by-step checklist.

**Scope (2026-12-20): Google Cast only, using a borrowed, user-supplied identity. Miracast is out of scope.** Earlier revisions covered Miracast/MS-MICE; that is dropped because the target senders are Redmi/Samsung phones, which do not send Miracast over the network, and neither Mini can receive Wi-Fi Direct Miracast.

---

## 1. Goal

Add a video source that needs no HDMI input: the browser shows a screen that the target device sends over the network with **Google Cast** screen mirroring ("Cast Streaming"). Keyboard and mouse still go through the Mini's USB HID port, unchanged.

Typical targets:
- An Android phone or tablet (Redmi, Samsung Galaxy A/C) with no USB DisplayPort Alt mode, connected over USB OTG for HID, casting from the Google Home app.
- A Chrome or ChromeOS machine mirroring a tab or the desktop.

Cast is added **alongside** the existing HDMI and OS Services sources, not in place of them. OS Services recognises only Windows, macOS and Linux (`os_services_wire.h:213-216`) and relies on a desktop model (shell, clipboard, Downloads folder); it cannot run on Android. Cast is the non-HDMI source that plays, for a phone, the role OS Services plays for a desktop.

## 2. Requirements

**Functional**
- R1. Discover and receive a Google Cast *mirroring* session, acting as the Cast **receiver**.
- R2. Relay the sender's encoded video straight into the existing WebRTC guest-video path; the browser decodes it. **The device decodes nothing and re-encodes nothing, for any codec** — it is a codec broker between two transports (§4). Its only codec job is to agree on one codec that both the Cast sender will send and the viewing browser will decode.
- R3. USB HID keyboard/mouse keep working while casting.
- R4. A settings control chooses the video source (HDMI / HDMI-with-cast-fallback / Cast only), toggles the Cast receiver with a receiver name, and selects the **relay codec** (default H.264), which the receiver pins for both legs.
- R5. The browser and LCD show cast state (waiting / casting / sender name) instead of a false "no signal".
- R6. Only one cast session at a time; the existing single-session video model is unchanged.

**Prerequisite**
- R0. The dev toolchain is proven end to end (build, host tests, flash, a visible change on the device) on a stock checkout before any feature work. See `plan.md` Phase S.

**Non-functional**
- N1. Off by default: disabled means no open sockets and no mDNS advertisement.
- N2. No unauthenticated control surface: the Cast listener sits behind the same access control as the rest of the device (lesson from `kvm#1329`, §6.2).
- N3. The borrowed Cast identity never enters the source tree; it is loaded from the TF card behind a provider interface.
- N4. Stay within the memory and socket budgets (§5); give memory back when disabled (combined-load leak limit ≤1023 bytes).
- N5. Fit the 6 MiB app partition shared with the 2.5 MiB web UI. **Measured baseline (2026-12-21, stock ESP-IDF 6.0.2): ethernet leaves 1.64 MiB (26 %) free; the Mini W (wifi) image leaves ~483 KiB (8 %).** The Cast receiver is cheap in flash: the TLS/crypto (mbedTLS ~113 KB), AES-CTR (esp_libsrtp ~18 KB), JSON (cJSON ~9 KB), WebRTC (esp_peer ~94 KB) and mDNS (~39 KB) it needs are **already linked**, so the only new third-party code is a protobuf runtime for CastV2 framing — **measured ~10 KB** (nanopb at the firmware's `-O2`; hand-rolling the handful of messages is ~2-3 KB). With our own receiver C (~20-50 KB) that is ~30-60 KB all-in, well inside 483 KiB. **Flash is not what constrains codec choice:** because the device only relays encoded frames (R2, §4), relaying VP8 adds a small RTP packetizer in esp_peer (plan 3.g), not a decoder — a few KB, not a partition problem. H.264-only is a *simplification* (it needs no esp_peer change), not a flash requirement. The real limits are RAM/PSRAM (§5) and Wi-Fi airtime (0.c).
- N6. The platform parts (not the identity) should be shaped so they can be offered upstream as small, independent PRs.

## 3. Key findings

### 3.1 The firmware already has a non-HDMI video source

OS Services "guest video" already sends non-HDMI H.264 to the browser: a companion program on the host encodes H.264 and sends it over USB, and the firmware passes those frames straight into WebRTC, with no HDMI capture and no hardware encoder. A cast receiver is a second producer on the same API.

- **Producer API** (`components/webrtc_transport/include/webrtc_transport.h`):
  - `webrtc_transport_set_guest_mode(w,h,fps)` (:626) allows up to 3840×2160 at 60 fps.
  - `reserve_guest_access_unit` (:641), `commit_cpu_access_unit` (:654), `note_video_gap` (:662), `set_video_switching` (:666), `take_sync_idr_request` (:685), `guest_bitrate` (:709).
- **Example producer:** `components/jetkvm_os_services/jetkvm_os_services.c:1693-1784` (`platform_frame_reserve`, `platform_frame_commit`).
  - Timestamps frames on the local 90 kHz arrival clock, kept monotonic (`os_services_session.c:2394`).
  - Caches SPS/PPS and prepends them to IDRs that lack them (`os_services_session.c:2236-2334`).
- **Parking HDMI capture:** `jetkvm_video_present_guest` (`jetkvm_video.h:70`), `guest_owns_display` (:73), `lend_guest_buffers` (:83). `present_guest` also reprograms the EDID and pulses HPD for a USB display; a network source needs a variant that does neither.
- **UI:** already knows `VideoSource = physical | guest | switching_to_*` (`frontend/jetkvm-ui/src/hooks/stores.ts:200-217`) and has a "switching source" overlay (`WebRTCVideo.tsx:1259-1266`).

### 3.2 Hard constraints

| Constraint | Where | Consequence |
|---|---|---|
| No H.264 *decoder* on the device. esp_h264 only encodes. | `rpc_video.c:336` | The device **never decodes** a cast stream — it relays encoded frames. True for *any* codec, so codec choice is a packetization question, not a decoding one. The LCD cannot preview a cast stream. |
| esp_peer's **outbound** RTP packetizer implements **H.264 only** today (plus MJPEG). | `webrtc_transport.c:1770`, `third_party/esp_peer` | A packetization limit, **not** a decode limit. Relaying a codec end to end needs only RTP (de)packetization on each leg — never a decoder, since browsers decode H.264/VP8/VP9 natively. H.264 is the zero-effort path (esp_peer already packetizes it); relaying VP8 just adds a VP8 packetizer (plan 3.g, small). The ANSWER pins the chosen relay codec; if the sender doesn't offer it (spike 0.a), decline or switch codec per the R4 setting. |
| Default SDP profile is Main 3.1 (`4d001f`); the firmware echoes the browser's profile. | `sdp.c:80`, `h264_profile.c:133-155` | High-profile *probably* decodes in Chrome/Firefox (`level-asymmetry-allowed=1`). Safari is the risk. Test in spike 0.b. |
| The RTP packetizer sets the marker on **every slice**, not once per AU. | `third_party/esp_peer/src/core/rtp.c:110,131` | Multi-slice frames can make the browser end frames early. Small esp_peer fix needed. |
| B-frames break RTP timestamps (taken from PTS in send order). | `rtp.c:192-198` | Request a stream with no B-frames in the ANSWER, or drop it. |
| An AU is at most **512 KiB**; 2 slots. | `sdkconfig.defaults:123`, `webrtc_transport/Kconfig:72-98` | A 1080p IDR can exceed this. Borrow the parked capture buffers (~3 MB each), or raise the limit. |
| Raw TLS needs `reserve_tls`; 16 owner slots, "fifteen owners use TLS today". | `jetkvm_memory_policy.h:278-281, 342-360` | The Cast TLS listener on 8009 takes the **last** TLS owner slot. |
| 32 sockets, ~26 budgeted. | `sdkconfig.defaults:126-134` | Cast needs ~4 (8009 listen+conn, RTP+RTCP). Raise `LWIP_MAX_SOCKETS` if tight. |
| UDP receive mailbox holds 64 packets. | `sdkconfig.defaults:173-177` | At ~20 Mbit/s the RTP reader must drain within ~35 ms. Dedicated high-priority task. |
| mDNS: one hard-coded service, 3 TXT keys, 33-byte values, `MDNS_MAX_SERVICES=1`. | `jetkvm_mdns.h:24-56`, `sdkconfig.defaults:154` | Needs a multi-service extension. The espressif/mdns library supports it. |
| No protobuf library in managed deps. | `dependencies.lock` | IDF's `protobuf-c` is pulled in by `protocomm` on the Wi-Fi build only. Check Ethernet, or hand-roll the few CastV2 messages. |
| App partition 6 MiB; web UI up to 2.5 MiB; Wi-Fi build also embeds ~730 KB C5 firmware. | `partitions.csv`, `web_app/CMakeLists.txt:23-33` | `idf.py size` before starting; keep the receiver small. |
| Custom firmware is allowed. | `SECURITY.md` | No secure-boot blocker. |

### 3.3 Protocol facts (Google Cast mirroring)

Sources: castaway's `DECISION-LOG.md` D31/D41 and `crates/proto-cast`. microsoft.com and googlesource were unreachable from this session, so these are second-hand and must be re-checked against openscreen once reachable.

- **Discovery:** `_googlecast._tcp`, whose TXT record **must** include `st`. Openscreen drops records without it.
- **Control:** TLS on TCP 8009, CastV2 framing (4-byte length + protobuf `CastMessage`). Namespaces: connection, heartbeat, receiver, deviceauth, webrtc (OFFER/ANSWER).
- **Device auth is the blocker.**
  - The sender checks the peer certificate chains to Google's Cast roots; a self-signed chain fails with `kCastV2CertNotSignedByTrustedCa`.
  - Shanocast, AirReceiver, AirServer and castaway all **replay a borrowed vendor identity**: a fixed key, peer certs on a 2-day schedule, one precomputed signature per window. Works because the sender does not enforce the nonce by default.
  - castaway's table (at `4fd6ad1`) runs to 2030-12-06; revocable via the Cast CRL at any time.
  - The receiver's TLS cert must have `notAfter` within 4 days, or senders reject it before auth.
- **Media:** the OFFER lists streams (observed: h264/vp8/vp9/hevc video, Opus audio), each with an `index` and `codecName`. The **sender decides what to offer; the receiver decides what to receive** by echoing the chosen stream `index` in the ANSWER's `sendIndexes` (confirmed in castaway `proto-cast/src/mirror.rs:negotiate`). So the receiver *can* force one codec — it selects only that index — but only among what the sender offered; it cannot make a sender add a codec. RTP is per-frame with frame IDs, AES-128-CTR encrypted (key/IV from the OFFER). RTCP carries feedback and PLI. **Some offers contain no H.264** (castaway fixtures show opus+vp9+vp8), which is the only case needing the VP8 relay path.
- **Senders known to work with software receivers:** Chrome tab/desktop mirroring, Android Play Services screen cast.

### 3.4 Prior art upstream (checked 2026-12-20)

- **`jetkvm/mini#201` (open, Backlog)** — "use only OS Services as a display source (without an HDMI connected)." The maintainer (adamshiervani) says this already works: Settings → OS Services → turn off Video streaming, pick the computer's own display under *Capture display*, turn Video streaming back on. Auto display selection on HDMI disconnect landed in `#170`. This is the easiest way to exercise the guest-video path (§3.5). Needs an active display; no BIOS/pre-boot video.
- **`jetkvm/kvm#1329` (closed, not merged, original Go firmware)** — "RTSP server, Chromecast WebRTC casting, multi-session" by qoole. **Opposite direction:** it made the KVM a Cast *sender* to a Chromecast on the network, so it never solved device auth.
  - **Why closed** (maintainer, paraphrased): stale since March, conflicts with `dev`, open review findings "one of them an unauthenticated route with full device control", and it "replaces the single-session model, which we have not decided to change." Asked to "start with an issue for one of the three features … so that we can agree on the design first." **Casting was not called out of scope.**
  - **Lessons (drive N2, R6, and the PR plan):** design issue before any PR; never add an unauthenticated route; don't touch the single-session model (cast is one more owner of the single slot); reusable `splitAnnexB()` from its `rtsp.go`.

### 3.5 How to try guest video today (no build, no casting)

Exercises the exact firmware path this plan reuses, on a stock Mini:
1. Install **OS Services** on a computer with a running OS and an active display.
2. Connect it to the Mini's USB-C port.
3. Web UI: **Settings → OS Services** → turn **Video streaming** off → set **Capture display** to the computer's own display → turn **Video streaming** back on.
4. Leave HDMI unplugged. The browser shows the computer's screen as H.264 the computer encoded over USB; HDMI capture and the encoder are idle.

Watch: source shows `guest`; a "switching" overlay replaces "no signal"; resolution can exceed the HDMI cap; the LCD shows no preview. The only differences from Cast: source is USB vs network, and OS Services also swaps the EDID (the cast path skips that). Needs a hardware Mini; cannot be done from a cloud session.

## 4. Architecture

```
 sender (Android via Google Home / Chrome tab or desktop)
   │  mDNS discovery (_googlecast._tcp)
   ▼
 ┌──────────── components/jetkvm_cast_source (new) ─────────────┐
 │  gcast adapter (control task core 0 + RTP reader, PSRAM stack)│
 │   TLS 8009 · CastV2 · OFFER/ANSWER · RTP + AES-128-CTR        │
 │                     │                                         │
 │  cast_source_core (pure C, host-tested)                       │
 │   • session arbitration (one active caster)                   │
 │   • AU assembly, SPS/PPS cache, IDR detection, AVCC→AnnexB    │
 │   • local 90 kHz monotonic clock (OS Services frame_pts style)│
 │   • browser PLI → Cast RTCP PLI to the sender                 │
 │   • gap → webrtc_transport_note_video_gap()                   │
 └──────────────┬────────────────────────────────────────────────┘
                │ reserve_guest_access_unit / commit_cpu_access_unit
                ▼
   webrtc_transport (existing) ──► esp_peer ──► browser (decodes)
                ▲
   jetkvm_video: park HDMI capture, lend buffers, no EDID/HPD (new variant)

 USB HID (jetkvm_usb_hid / jetkvm_hid_input): unchanged
```

**Design rules**
- **JetKVM decodes nothing; it is a codec broker.** It terminates two transports — Cast RTP (in) and WebRTC RTP (out) — and relays the *encoded* frames between them. Its only codec responsibility is to settle on one codec in the intersection of {what the Cast sender offers} ∩ {what esp_peer can packetize and the browser decodes}, and to (de)packetize that codec on each leg. Because the Cast session is established **before** a browser viewer connects, the relay codec is chosen up front — pinned by the R4 setting (default H.264) — and both legs are shaped to it: the firmware selects that codec in the Cast ANSWER and advertises the same one in the browser's WebRTC SDP. No live cross-negotiation, no decode, no re-encode.
- Cast is a third source alongside HDMI and OS Services. All three compiled in, mutually exclusive at runtime: whichever is active owns the single video slot, so keeping OS Services costs nothing while casting.
- One owner of the video slot: generalise today's "guest owns display" boolean into an owner enum `HDMI | OS_SERVICES | CAST`. Keep the `jetkvm_video.c` change small and on its own.
- Keep protocol parsing in `*_core.c` files that build on the host (`tests/run_host_test.sh`): CastV2 framing, OFFER/ANSWER, RTP frame reassembly.
- Copy each frame into the lease buffer once. No decode, no other copies.
- Off by default; disabled opens no sockets and advertises no mDNS service.
- The borrowed identity is never in the source tree; loaded from the TF card behind a provider interface.

## 5. User-visible behaviour

**Settings** (Settings → Video, shown only with the new capability flags):
- *Video source*: **HDMI** (default) · **HDMI, switch to cast when a cast starts** (falls back to HDMI when the cast ends) · **Cast only** (HDMI capture parked, "no signal" diagnosis suppressed).
- *Google Cast*: on/off, and a receiver name (default `JetKVM-XXXXXX`).
- *Relay codec*: default **H.264** (the one codec needing no esp_peer change); VP8 selectable only once the VP8 relay (plan 3.g) is built. The device relays, never decodes, so this just picks which codec it packetizes on both legs. Because Cast connects before the browser, the codec is pinned up front rather than negotiated live.
- *Require confirmation on device*: optional. A new cast request shows on the LCD and needs an SW2 press to accept — cheap protection against LAN hijack.

**Storage:** the component's own NVS namespace, following the OS Services pattern (`rpc_os_services.c:84-131`). Avoids bumping the shared settings schema.

**Browser:** a new `videoSource` value `cast` with `castSender`; a "Waiting for cast to *JetKVM-XXXXXX*…" overlay built on `VideoPausedOverlay` and added to `heldByKvm`; the diagnosis engine skips HDMI steps and the EDID sweep when the source is cast (`diagnose.ts:377-413, 505`).

**LCD:** the HDMI label becomes `Cast: waiting` / `Cast: <sender>`; the LCD preview stops (`jetkvm_screen_preview_stop()`).

**Screenshots:** "not available while casting" for now (no decoder). Later, offer the newest IDR to the browser.

**Input:** USB HID unchanged. On Android the phone mirrors its whole screen, so absolute mouse coordinates line up. For desktop Chrome, pointer mapping only makes sense for a full-desktop mirror, not a single tab.

## 6. Resource budget (confirm in spike 0.c and plan phase 1)

| Resource | Cast | Note |
|---|---|---|
| Sockets | 8009 listen+conn, RTP+RTCP ≈ 4 | Raise `LWIP_MAX_SOCKETS` if tight with remote access in use |
| Tasks | 1 control (core 0, pri 3-4) + 1 RTP reader (pri 5, PSRAM stack) | Keep core 1 for `direct_h264` and `webrtc_peer` |
| TLS owners | 1 (the last free slot) | The 8009 listener |
| PSRAM | AU reassembly ≈ 1-2 MB via parked capture buffers; + identity table (few hundred KB, from TF card) | 4 MiB admission floor |
| Flash | ~30-60 KB total: protobuf **measured ~10 KB** (nanopb @ `-O2`) + our receiver C. TLS/AES/JSON/WebRTC/mDNS already linked → 0 marginal | Well inside the Mini W's ~483 KiB free (N5) |

## 7. Risks and open questions

1. **Cast identity** is borrowed, shared, revocable; the known table expires 2030-12-06. Keep it pluggable and out of the tree; don't expect it upstream.
2. **The codec offer may contain no H.264** — spike 0.a decides whether the VP8 relay path (plan 3.g) is needed. This is a dev-effort question (add a VP8 packetizer to esp_peer — no decoder, few KB of flash), not a fit question. Likely moot for the Redmi/Samsung phones, which mirror with the hardware H.264 encoder; Chrome desktop is the sender more apt to prefer VP8/VP9.
3. **Safari/strict decoders with High profile** — pick the h264 stream's constrained profile in the ANSWER; test viewing browsers in spike 0.b.
4. **Latency** — Cast over a LAN is ~100-200 ms plus WebRTC; never buffer more than ~one frame.
5. **Security** — a new TLS listener on the LAN; off by default, one caster at a time, optional on-device confirm, behind existing access control.
6. **USB power** — casting Android over OTG may mean the phone powers the Mini; recommend EXT power.
7. **Network topology** — phone Wi-Fi and Mini must be one L2 segment with mDNS passing; guest Wi-Fi / client isolation / some mesh break discovery. Most likely "it doesn't show up" cause.

## 8. Decisions

Settled (2026-12-19/20):
- Hardware: both units available; develop on the **Mini W** (Wi-Fi is the tighter environment); the wired Mini is a secondary check and is fully viable for Cast.
- Senders: Redmi and Samsung Galaxy A/C phones, via Google Home "Cast my screen"; also Chrome desktop.
- Cast identity: borrowed, user-supplied, from TF card, out of tree — accepted.
- Upstream: PR to `jetkvm/mini` only once proven; develop on a personal fork, one branch per phase.
- Scope: Google Cast only; Miracast dropped.

Open, to settle in phase 0:
- Which Android versions/phones to test (at least the Redmi and one Samsung).
- Default cast resolution/bitrate on the Mini W (from spike 0.c).
- If the OFFER has no H.264: either decline, or enable the VP8 relay (plan 3.g — a VP8 packetizer in esp_peer, no decoder, fits flash fine). Decide by effort and by how often your senders omit H.264 (0.a), not by flash.

Fallback if Cast fails for Android (identity revoked, or codec doesn't fit): **scrcpy over wireless ADB** — plain H.264, no certificates; reuses phases 1-2 and 4-5 and only swaps the `gcast/` adapter.

## Appendix: reference code consulted

- `jetkvm/mini` (this repo): `components/jetkvm_video`, `webrtc_transport`, `jetkvm_os_services`, `jetkvm_mdns`, `jetkvm_memory_policy`, `third_party/esp_peer`, `frontend/jetkvm-ui`.
- `jetkvm/kvm`: original RV1106/Linux firmware, cloned at `/home/user/kvm` for comparison.
- `schlarpc/castaway` (Rust multi-protocol receiver): `docs/DECISION-LOG.md` (D31, D41 on Cast device-auth replay), `crates/proto-cast`, `crates/crypto-cast-auth`, `crates/cast-replay`.
- `coder0107git/shanocast`: a small Linux Cast receiver using the same replay technique; simplest reference for spike 0.a.
