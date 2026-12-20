# Plan: network cast video source (Miracast + Google Cast) for the JetKVM Mini

Status: **planning only, no code written.** Written against `jetkvm/mini` @ `8341fc9` (2026-12-18).

## 0. Decisions (2026-12-19)

| Question | Answer | Effect on the plan |
|---|---|---|
| Hardware | Both units are available. Development targets the **Mini W**. | Wi-Fi is the primary environment: limited airtime, a TX queue of 8 frames over SDIO, a 64 KiB TCP window. The wired Mini is a secondary check. |
| Senders (update 2026-12-20) | **Redmi (Xiaomi) and Samsung Galaxy A/C phones, none with USB DisplayPort Alt mode.** | Cast is started from the Google Home app ("Cast my screen"), through Play Services. The OEM quick tiles (Smart View, Xiaomi Cast) are Wi-Fi Direct Miracast, which neither Mini can receive. **The wired Mini is fully viable for Cast**, and probably the better target, since Ethernet removes the 0f airtime limit. It needs the phone's Wi-Fi and the Mini's Ethernet on one network with mDNS passing between them (no guest network or client isolation). USB is only used for HID over OTG, with the Mini on EXT power. |
| Senders | **Probably Android.** | **Google Cast comes first.** Android has no Miracast-over-Infrastructure source. The Android OEMs that still send Miracast (e.g. Samsung Smart View) use classic **Wi-Fi Direct**, and the C5 under ESP-Hosted cannot act as a P2P group owner. Miracast drops to an optional Windows-only phase. |
| Cast identity | Using a borrowed, user-supplied identity is **OK**. | Phase 4 goes ahead, with the identity loaded from the TF card and kept out of the source tree. |
| Upstream | **PR to `jetkvm/mini` once it is proven to work.** | Development happens on a personal fork, with one branch per phase so each part can become a small upstream PR. Split the work so the parts JetKVM can accept stand without the Cast receiver (§9). |

**Revised order:** phase 0 (Android-focused spikes) → 1 (platform) → 2 (mDNS) → **4 (Google Cast)** → 5 (UI) → 6 (hardening) → 3 (Miracast/MICE for Windows, optional, needs the C5 beacon spike 0b).

## 1. Goal

Add a mode with no HDMI input. The browser shows a screen that the target device sends over the network:

- **Miracast**, using Microsoft's "Miracast over Infrastructure" (MS-MICE).
- **Google Cast** screen mirroring ("Cast Streaming").

Keyboard and mouse still go through the Mini's USB HID port, unchanged.

Typical targets:
- A laptop with no HDMI output, or one whose HDMI port is in use.
- An Android phone or tablet, connected over USB OTG for HID.
- A Chrome or ChromeOS machine.

## 2. Key findings

### 2.1 The firmware already has a non-HDMI video source

The firmware already sends a second, non-HDMI video source to the browser: OS Services "guest video". A companion program on the host encodes H.264 and sends it over USB. The firmware passes those frames straight into WebRTC, with no HDMI capture and no hardware encoder. A cast receiver is a second producer on the same API.

- **Producer API** (`components/webrtc_transport/include/webrtc_transport.h`):
  - `webrtc_transport_set_guest_mode(w,h,fps)` (:626) allows up to 3840×2160 at 60 fps.
  - `reserve_guest_access_unit` (:641), `commit_cpu_access_unit` (:654), `note_video_gap` (:662), `set_video_switching` (:666), `take_sync_idr_request` (:685), `guest_bitrate` (:709).
- **Example producer:** `components/jetkvm_os_services/jetkvm_os_services.c:1693-1784` (`platform_frame_reserve`, `platform_frame_commit`, etc.).
  - It timestamps frames on the local 90 kHz arrival clock and keeps them monotonic (`os_services_session.c:2394`).
  - It caches SPS/PPS and puts them in front of IDRs that lack them (`os_services_session.c:2236-2334`).
- **Parking HDMI capture:** `jetkvm_video_present_guest` (`jetkvm_video.h:70`), `guest_owns_display` (:73), `lend_guest_buffers` (:83).
  - `present_guest` also reprograms the EDID and pulses HPD for a USB display. A network source needs a variant that does neither.
- **UI:** it already knows `VideoSource = physical | guest | switching_to_*` (`frontend/jetkvm-ui/src/hooks/stores.ts:200-217`). It also has a "switching source" overlay (`WebRTCVideo.tsx:1259-1266`).

### 2.2 Hard constraints

| Constraint | Where | Consequence |
|---|---|---|
| No H.264 *decoder* on the device. The esp_h264 hardware block only encodes. | `rpc_video.c:336` | Video must be **passed through**, not transcoded. The browser decodes it. The LCD cannot preview a cast stream. |
| WebRTC sends **H.264 only**. esp_peer also has MJPEG, but no VP8, VP9 or AV1. | `webrtc_transport.c:1770`, `third_party/esp_peer` | The sender must agree to H.264. Otherwise VP8 has to be added (§6, phase 4b). |
| The default SDP profile is Main 3.1 (`4d001f`). The firmware echoes the browser's profile. | `sdp.c:80`, `h264_profile.c:133-155` | High-profile streams *probably* still decode in Chrome and Firefox (`level-asymmetry-allowed=1`). Safari is the risk. Test in phase 0. |
| The RTP packetizer sets the marker on **every slice**, not once per access unit (AU). | `third_party/esp_peer/src/core/rtp.c:110,131` | Senders that split a frame into several slices can make the browser end frames early. Likely needs a small esp_peer fix. |
| A B-frame stream would break RTP timestamps. They are taken from PTS in send order. | `rtp.c:192-198` | Miracast forbids B-frames. For Cast, ask for none, or drop the stream. |
| An AU is at most **512 KiB** (`CONFIG_WEBRTC_TRANSPORT_MAX_AU_BYTES`). There are 2 slots. | `sdkconfig.defaults:123`, `webrtc_transport/Kconfig:72-98` | A 1080p IDR can be larger. Borrow the parked capture buffers, about 3 MB each (OS Services does this), or raise the limit. |
| Raw TLS needs `reserve_tls`. The owner table has 16 slots, and "fifteen owners use TLS today". | `jetkvm_memory_policy.h:278-281, 342-360` | Cast takes the **last** TLS owner slot. |
| 32 sockets, about 26 already budgeted. | `sdkconfig.defaults:126-134` | Miracast needs about 4-5 and Cast about 4. Running both probably means raising `LWIP_MAX_SOCKETS`. |
| UDP receive mailbox holds 64 packets. | `sdkconfig.defaults:173-177` | At about 20 Mbit/s the RTP reader must drain within about 35 ms. Give it a dedicated, higher-priority task. |
| mDNS has one hard-coded service (`_jetkvm._tcp`), 3 TXT keys, 33-byte values, and `MDNS_MAX_SERVICES=1`. | `jetkvm_mdns.h:24-56`, `sdkconfig.defaults:154` | Needs a multi-service extension. The espressif/mdns library underneath already supports it. |
| No protobuf library in the managed dependencies. | `dependencies.lock` | IDF's `protobuf-c` is already pulled in by `protocomm`, on the Wi-Fi build only. Check it links on Ethernet, or hand-roll the few CastV2 messages, which are tiny. |
| The app partition is 6 MiB. The web UI takes up to 2.5 MiB, and the Wi-Fi build also embeds about 730 KB of C5 firmware. | `partitions.csv`, `web_app/CMakeLists.txt:23-33` | Run `idf.py size` before starting. Each receiver must stay small. |
| Custom firmware is allowed. | `SECURITY.md` ("USB and debug ports can flash any firmware"; custom versions skip the signature check) | No secure-boot blocker. |

### 2.3 Protocol facts that drive the design

Sources: the [MS-MICE] spec, via castaway's `docs/miracast-protocol-notes.md` §1.10 and §4, and castaway's `DECISION-LOG.md` D31/D41 and `crates/proto-cast`. The microsoft.com and googlesource hosts were unreachable from this session.

**Miracast over Infrastructure (MS-MICE)**

- **Discovery:**
  - The sink registers `<name>._display._tcp` on port 7250 with TXT `container_id=<GUID>`.
  - **[MS-MICE] §3.1.3 also requires Wi-Fi Direct beacons and probe responses carrying a WSC vendor-extension attribute.** That is how Windows learns MICE is available. A source that does not see it "MUST fall back to using standard Miracast".
  - **This is the main risk for the wired Mini, which has no radio** (§7).
- **Control:**
  - The source opens TCP 7250 and sends `SOURCE_READY` (TLV: friendly name, RTSP port, source ID).
  - The sink then dials the source's RTSP port, 7236, and runs WFD M1-M7 as an RTSP client.
  - Keepalive and M13 `wfd_idr_request` handle loss.
- **Security:** the DTLS stream encryption and the PIN are optional. v1 advertises capability `0x05` (MICE, version 1, no encryption, no PIN). It refuses HDCP with `wfd_content_protection: none`, as Windows' own sink does.
- **Media:**
  - UDP RTP, payload type 33, carrying MPEG-2 TS. The TS carries PES, which carries Annex-B H.264.
  - Profile is Constrained Baseline or Constrained High, **no B-slices**. SPS/PPS come with every IDR, usually.
  - The resolution can change mid-stream with a new SPS in the stream itself.
  - Audio can be **LPCM** 48 kHz/16-bit big-endian, AAC or AC-3.
- **Windows only MICE-casts over a WPA2-secured WLAN on the source side.** It picks the first advertised IP.

**Google Cast mirroring**

- **Discovery:** `_googlecast._tcp`, whose TXT record **must** include `st`. Openscreen drops records without it.
- **Control:** TLS on TCP 8009 with CastV2 framing (4-byte length plus protobuf `CastMessage`). Namespaces: connection, heartbeat, receiver, deviceauth, and webrtc (OFFER/ANSWER).
- **Device auth is the blocker.**
  - The sender checks that the peer certificate chains to Google's Cast roots.
  - A self-signed chain fails with `kCastV2CertNotSignedByTrustedCa`.
  - Shanocast, AirReceiver, AirServer and castaway all work by **replaying a borrowed vendor identity**: a fixed key, peer certificates on a 2-day schedule, and one precomputed signature per window. This works because the sender does not enforce the nonce by default.
  - castaway's table runs to 2027-12-06. The identity can be revoked through the Cast CRL at any time.
  - The receiver's TLS certificate must have `notAfter` within 4 days, or senders reject it before auth starts.
- **Media:**
  - The OFFER lists streams. Observed offers include h264 / vp8 / vp9 (+ hevc) video and Opus audio. The ANSWER picks one video and one audio stream and a UDP port.
  - RTP is per-frame with frame IDs, encrypted with AES-128-CTR. The key and IV mask come from the OFFER.
  - RTCP carries feedback and PLI.
  - **Some offers contain no H.264 at all** (castaway fixtures show vp9 + vp8 only), so VP8 support may be needed.
- **Senders known to work with software receivers:** Chrome tab and desktop mirroring, and Android Play Services screen cast (castaway `checks.android-cast`).

## 3. Architecture

```
 sender (Windows / Android / Chrome)
   │  mDNS discovery           (+ Wi-Fi Direct beacon for MICE, see §7)
   ▼
 ┌──────────── components/jetkvm_cast_source (new) ─────────────┐
 │  receiver adapters (one task each, core 0, PSRAM stacks)      │
 │   ├─ miracast/  MICE 7250 · RTSP client · RTP→TS→PES→AnnexB   │
 │   └─ gcast/     TLS 8009 · CastV2 · OFFER/ANSWER · RTP+AES    │
 │                     │                                         │
 │  cast_source_core (pure C, host-tested)                       │
 │   • session arbitration (one active caster)                   │
 │   • AU assembly, SPS/PPS cache, IDR detection, AVCC→AnnexB    │
 │   • local 90 kHz monotonic clock (OS Services frame_pts style)│
 │   • PLI → upstream IDR request (M13 / RTCP PLI)               │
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
- **One component and one owner.** HDMI, OS Services guest and cast are mutually exclusive owners of the video slot.
  - Generalise today's "guest owns display" boolean into an owner enum: `HDMI | OS_SERVICES | CAST`.
  - Keep the change in `jetkvm_video.c` small and on its own.
- **Keep protocol parsing in `*_core.c` files that build on the host** (repo convention, `tests/run_host_test.sh`). That covers the WFD/RTSP parser, TS demux, CastV2 framing and RTP frame reassembly.
- **Copy each frame into the lease buffer once.** No decoding and no other copies.
- **Off by default.** A disabled receiver opens no sockets and advertises no mDNS service.

## 4. User-visible behaviour

**Settings** (Settings → Video, shown only with the new capability flags):
- *Video source*:
  - **HDMI** (default).
  - **HDMI, switch to cast when a cast starts**: falls back to HDMI when the cast ends.
  - **Cast only**: HDMI capture stays parked and the "no signal" diagnosis is suppressed.
- *Receivers*: Miracast on/off, Google Cast on/off, and a receiver name (default `JetKVM-XXXXXX`).
- *Require confirmation on device*: optional. A new cast request shows on the LCD and needs a button press (SW2) to accept. This is cheap protection against anyone on the LAN hijacking the view.

**Storage:** settings live in the component's own NVS namespace, following the OS Services pattern (`rpc_os_services.c:84-131`). That avoids bumping the shared settings schema (v8 → v9 plus a migration).

**Browser:**
- A new `videoSource` value, `cast`, with `castProtocol` and `castSender`.
- An overlay "Waiting for cast to *JetKVM-XXXXXX*…" built on `VideoPausedOverlay` and added to `heldByKvm`.
- The diagnosis engine skips the HDMI steps and the EDID sweep when the source is cast (`diagnose.ts:377-413, 505`).

**LCD:** the HDMI label becomes `Cast: waiting` or `Cast: <sender>`, and the LCD preview stops (`jetkvm_screen_preview_stop()`).

**Screenshots:** return "not available while casting" for now (there is no decoder). Later, the newest IDR could be offered to the browser to decode.

**Input:** USB HID is unchanged. Document that absolute mouse coordinates only line up in *duplicate/mirror* mode. In Windows' "extend" mode the cast picture is a different display from the one the mouse is on.

## 5. Phased plan

Each phase is one or more small PRs, per the repo's `CLAUDE.md`.

### Phase 0: go/no-go spikes (no firmware changes)

| # | Question | How |
|---|---|---|
| 0a | **Will Windows 11 list a MICE sink that has no Wi-Fi Direct beacon?** | On a wired Linux box on the same LAN, run a minimal `_display._tcp` + TCP 7250 responder (castaway's `proto-miracast` with P2P off, or a 100-line Python script). Open Win+K. If Windows doesn't list it, Miracast on the wired Mini is dead, and on the Mini W it depends on 0b. |
| 0b | (Mini W only) Can the ESP32-C5 send the P2P + WSC vendor-extension IE in beacons and probe responses? | Read the ESP-Hosted-MCU 2.12.3 slave firmware and `esp_wifi_set_vendor_ie`. Probably needs a custom C5 slave image. The C5 image is packaged by `tools/package_c5_hosted_firmware.sh`. |
| 0c | Which codecs do *your* senders offer? | Point Chrome (Win/macOS/Linux/ChromeOS) and an Android phone at castaway or Shanocast on a Linux box and log the OFFER. If H.264 is always there, skip phase 4b. |
| 0d | Will a real Miracast or Cast H.264 stream play through esp_peer in Chrome, Firefox and Safari? | Capture streams in 0a/0c and save them as Annex-B. Add a **debug-only ingest** (phase 1) that feeds the file through the guest API. Check multi-slice frames, High profile, and resolution changes. |
| 0e | Will the firmware fit? | `idf.py size` on both variants. Record the free space in the app partition. |
| 0f | **Mini W airtime:** can the C5 link carry the incoming cast stream *and* the outgoing WebRTC stream? Both cross the same radio. | Use iperf-style UDP in plus the existing WebRTC load (`tools/combined_load`, Wi-Fi bench). Find the highest cast bitrate (target 4-6 Mbit/s at 1080p30, or 720p) that keeps the WebRTC stream clean. Also try **hotspot mode**, where the phone joins the Mini W's own network. Cast discovery should work there, but the viewing browser must also join the hotspot (there is no uplink in that mode). |
| 0g | **Android over USB OTG:** does the phone accept the Mini's HID keyboard and absolute mouse, and does the Mini run when powered from EXT while the phone is the USB host? | Plug a phone in through an OTG adapter, with the Mini on EXT power, and use the normal HDMI-less UI to type and click. Check which `jetkvm_hid_profiles` profile Android handles best. |

**Exit:** a written go/no-go per receiver. Expected result: Cast is a go, and its codec plan depends on 0c. Miracast is deferred.

**Android order of spikes:** 0c (Android's OFFER) → 0d (play a captured Android stream through esp_peer) → 0f → 0g → 0e. Leave 0a/0b until phase 3 is picked up.

### Phase 1: platform, the "external video owner" (no protocols yet)

1. `jetkvm_video`: add `jetkvm_video_present_external(owner)` and `jetkvm_video_restore_physical()`. These park capture and lend buffers **without** EDID or HPD changes. Generalise `guest_owns_display` into an owner enum. Branch points: `guest_display_service` (:3475), the skip check in `h264_pipeline_encode_one` (:2324), the `lend_guest_buffers` precondition (:5839), and the no-signal path in `hdmi_capture_task` (:5588-5643), which must not call `set_refused_mode` while the external owner is active.
2. `jetkvm_cast_source` skeleton: `cast_source_core.c` with AU assembly, SPS/PPS cache, IDR tagging with `sync_idr_generation`, the local clock and gap reporting. Host tests included.
3. **Debug ingest** (Kconfig, off in release builds): raw Annex-B over TCP on a dev port. It serves as the test harness for phase 0d and every later phase.
4. Fix in `third_party/esp_peer/src/core/rtp.c`: set the marker only on the last NAL of the AU. The transport knows the AU boundary, so pass a flag. Also parse FIR (FMT=4) in `rtcp_feedback.c:70`.
5. Video-state plumbing:
   - Add `source:"cast"`, protocol and sender to `rpc_get_video_state` and to the `videoInputState` event (`webrtc_data_channels.c:700, 835-851`).
   - Add an "active source" query next to `jetkvm_video_is_hdmi_connected` for the LCD, MQTT and OS Services readers.
6. Combined load: add `cast_source` to `tools/combined_load/lists.jsonc` and `MEMORY_FEATURES`. Check that turning it off leaks no memory (≤1023 bytes kept).

### Phase 2: mDNS multi-service

- Extend `jetkvm_mdns_plan_t` (`jetkvm_mdns.h:48-56`) and the changes model (`jetkvm_mdns_core.c:26-39`) with a services array: type, port, and TXT entries with values of 64+ bytes.
- Raise `CONFIG_MDNS_MAX_SERVICES` to 3.
- Host tests in `components/jetkvm_mdns/tests`.

### Phase 3: Miracast (MS-MICE) receiver (deferred, Windows senders only; only if 0a/0b is a go)

Android senders cannot use this; see §0. It goes after phase 6.

1. `miracast/mice_core.c`: the 7250 TLV codec and state machine. Test it against the golden fixtures in [MS-MICE] §4 (castaway has them). The session-establishment timer is 30 s. Reject a second source.
2. `miracast/wfd_core.c`: the RTSP client and the `wfd-kv` parameter language. Advertise:
   - `wfd_video_formats`: Constrained Baseline + Constrained High, up to 1080p30 by default. Up to 1080p60 is safe, since the guest path allows it.
   - `wfd_audio_codecs: LPCM 48k/16/2` only. That avoids an AAC decoder.
   - `wfd_content_protection: none`, and `microsoft_rtcp_capability` so we get bitrate back-pressure.
3. `miracast/ts_core.c`: RTP (PT 33) → TS (proper PAT/PMT, with the Android/Windows PIDs as a fast path) → PES (handles `PES_packet_length==0`) → AU. Use the PES PTS, **not** the RTP timestamp. AOSP's RTP timestamp is wall-clock.
4. Map PLI to M13 `wfd_idr_request`, rate-limited. Detect a new SPS in the stream and call `set_guest_mode` with the new size.
5. Audio: LPCM S16BE goes through the existing `esp_opus_enc` into the `jetkvm_audio_pop` queue. Add a source branch at `webrtc_transport.c:2613`.
6. (Mini W) Beacon IE via the custom C5 image from 0b. Keep it in its own PR.

### Phase 4: Google Cast mirroring receiver

1. `gcast/castv2_core.c`: length-prefixed framing, the `CastMessage` and `DeviceAuthMessage` codecs (a hand-written minimal protobuf, or protobuf-c), JSON payloads with the existing cJSON, and the namespace dispatch for connection, heartbeat, receiver (`GET_STATUS`, `LAUNCH` of the mirroring app id, `GET_APP_AVAILABILITY`) and webrtc OFFER/ANSWER.
2. TLS server on 8009 with mbedTLS directly (not httpd), under a `reserve_tls` owner. The cert is ECDSA P-256 like `jetkvm_tls.c:149-200`, with `notAfter` ≤ 4 days, rotated, and it needs a set clock. **The cert may need to be the identity's own (RSA) cert** instead (see 4.3).
3. **Device-auth provider interface** (`gcast/identity.h`): `get_tls_identity(window)` plus `sign_or_lookup(window)`.
   - No identity material goes in the repo.
   - The default provider is *none*: Cast is advertised but auth fails, which is honest.
   - A user loads an identity bundle onto the TF card (precomputed per-window signatures, as in Shanocast and castaway).
   - The source tree contains only the interface. This keeps the fork clean and upstreamable apart from the identity, and keeps the legal grey area out of the codebase.
4. `gcast/offer_core.c`: pick **h264** (Constrained Baseline or Main/High without B-frames), otherwise VP8 if phase 4b exists, otherwise decline politely. Pick **Opus** audio. Set `maxBitRate` from `webrtc_transport_guest_bitrate`. Choose the resolution and fps limits (1080p30).
5. `gcast/rtp_core.c`: frame reassembly by frame ID, AES-128-CTR decryption using the P4's no-allocation hardware AES CTR pattern (copy `patches/esp_libsrtp-1.0.0-mbedtls-aes-icm.patch`), RTCP receiver reports, and PLI on gaps or browser PLI.
6. Audio: Opus passes straight into the audio queue. Watch frame duration and channel count against `opus/48000/2`.
7. Phase 4b (only if 0c shows it is needed): VP8 in esp_peer, meaning RFC 7741 packetization, SDP, and keyframe detection. The transport's `starts_with_annexb` and `inspect_annexb` checks (`webrtc_transport.c:491-540`) need a per-codec path. It's medium-sized work and would touch upstream esp_peer.

### Phase 5: UI and LCD

- Capability flags `cast_source`, `miracast` and `google_cast`: one line in `rpc_video.c:65-110`, the `Capability` union in `stores.ts:785-810`, and a row in `frontend/UPSTREAM.md`.
- Settings section in `devices.$id.settings.video.tsx`, modelled on the OS Services video-source control (`devices.$id.settings.os-services.tsx:103-133, 320-337`). Add strings in `localization/messages`.
- Waiting overlay, diagnosis skip, and the LCD label and state hash (`jetkvm_screen.c:770-778, 1737`).
- e2e specs under `frontend/jetkvm-ui/e2e/mini/`, plus screenshots for the PR (repo rule).

### Phase 6: hardening

- Integration tests in `tools/integration/tests/cast_source.test.mjs`, driving the debug ingest and a scripted MICE source.
- A full `tools/combined_load` run with both receivers on.
- A per-sender interop matrix: Win10, Win11, Android 13+ via Play Services, and Chrome on Windows, macOS and ChromeOS.
- Watchdog-safe teardown, and recovery when the network changes or DHCP renews.

## 6. Resource budget (to confirm in phase 0e and phase 1)

| Resource | Miracast | Cast | Note |
|---|---|---|---|
| Sockets | 7250 listen and connection, RTSP, RTP (+ RTCP) ≈ 5 | 8009 listen and connection, RTP + RTCP ≈ 4 | Raise `LWIP_MAX_SOCKETS` if both are on with remote access in use |
| Tasks | 1 control (core 0, priority 3-4) + 1 RTP reader (priority 5, PSRAM stack) | same | Keep core 1 for `direct_h264` and `webrtc_peer` |
| TLS owners | 0 (v1, no DTLS) | 1 (the last free slot) | |
| PSRAM | TS and AU reassembly ≈ 1-2 MB, using the parked capture buffers | same, plus the identity table (a few hundred KB, on the TF card) | 4 MiB admission floor |
| Flash | estimate 60-120 KB | estimate 80-150 KB (protobuf, TLS server path) | Measure; the 6 MiB partition is shared with a 2.5 MiB UI |

## 7. Risks and open questions

1. **Miracast discovery without a radio.** On the wired Mini this is very likely a blocker ([MS-MICE] §3.1.3). Phase 0a decides it. Possible fallbacks:
   - The Mini W with a custom C5 image (0b).
   - A Linux "beacon helper" box near the source (awkward).
   - Accepting "Cast only" for the wired unit.
2. **Cast identity.** It is borrowed, shared and revocable, and the known table expires on 2027-12-06. Keep it pluggable and out of the tree. Don't expect JetKVM to accept it upstream. The rest of the work (platform, mDNS, Miracast) can go upstream on its own.
3. **The codec offer contains no H.264.** Phase 0c decides whether phase 4b (VP8) is needed.
4. **Safari and strict decoders with High profile.** The browser negotiates Baseline/Main and we send High. A mitigation is to ask senders for Constrained Baseline (Miracast lets the sink restrict this; for Cast, pick the h264 stream's profile in the ANSWER).
5. **Latency.** Miracast over a wired LAN is about 100-170 ms, plus WebRTC. Never buffer more than about one frame on the device.
6. **Security.** New listening ports on the LAN. Mitigations: off by default, only one caster at a time, optional on-device confirmation, and the existing access control on the WebRTC side.
7. **USB power.** Casting Android over OTG means the phone may have to power the Mini (5 V, 500 mA). Recommend powering it through the EXT port.

## 8. Decisions

Answered on 2026-12-19; see §0.

Still open, to settle in phase 0:
- Which Android versions and phones to test against: at least one Pixel (stock Play Services) and one Samsung.
- Default cast resolution and bitrate on the Mini W (from 0f).
- If Android's OFFER has no H.264 (0c): add VP8 (phase 4b), or require H.264 and decline the stream.

Fallback if Cast fails for Android (identity revoked, or the codec doesn't fit): **scrcpy over wireless ADB**. It sends plain H.264 and needs no certificates. It would reuse phases 1, 2 and 5 unchanged and only add a different adapter in place of `gcast/`.

## 9. Upstream PR strategy

JetKVM is unlikely to merge code that only works with a borrowed Cast identity. Split the work so the platform parts are useful on their own:

| PR | Content | Upstream? |
|---|---|---|
| 1 | esp_peer marker bit once per access unit, plus RTCP FIR parsing | Yes. A bug fix with a host test. |
| 2 | `jetkvm_video` owner enum, plus "park capture without EDID/HPD" | Yes, refactors OS Services behaviour with no change to it. |
| 3 | `jetkvm_mdns` multi-service support | Yes, with a host test. |
| 4 | External video source core, plus the debug Annex-B ingest (dev builds) | Likely, framed as a test harness and a generic external source. |
| 5 | Video-state `source:"cast"` plumbing, UI overlay, diagnosis skip, LCD label | Together with PR 6, or with PR 4 if it lands. |
| 6 | Google Cast receiver (`gcast/`) with the identity-provider interface, and no identity in the tree | **Offer it, but expect it to stay in the fork.** It's a maintainer decision. |
| 7 | Miracast/MICE receiver | Later. Open spec, so it is upstreamable if the discovery problem is solved. |

**Before each upstream PR:** targeted `integration` and `e2e` runs. For PRs 2, 4 and 6, which touch memory and system resources, also `tools/combined_load/run.sh <bench>` (short), per `CLAUDE.md`. UI PRs need screenshots of every affected state.

## Appendix: reference code consulted

- `jetkvm/mini` (this repo): `components/jetkvm_video`, `webrtc_transport`, `jetkvm_os_services`, `jetkvm_mdns`, `jetkvm_memory_policy`, `third_party/esp_peer`, `frontend/jetkvm-ui`.
- `jetkvm/kvm`: original RV1106/Linux firmware, cloned at `/home/user/kvm` for comparison.
- `schlarpc/castaway` (Rust multi-protocol receiver): `docs/miracast-protocol-notes.md`, `docs/DECISION-LOG.md` (D31, D41), `crates/proto-cast`, `crates/proto-miracast`. Its notes quote [MS-MICE] and AOSP's wifi-display source directly.
- `GNOME/gnome-network-displays`: a MICE/WFD *source*, usable as a test sender from Linux.
