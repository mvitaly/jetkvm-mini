# Plan: Google Cast video source for the JetKVM Mini

Step-by-step checklist. See [`design.md`](./design.md) for the why, the findings, and the requirements (R*/N*) referenced here.

Status: **Phase S done except the two hardware steps** (S.a/S.b/S.c/S.e/S.g proven in a cloud session, 2026-12-21; see [`toolchain-env.md`](./toolchain-env.md)). Only **S.d (flash)** and **S.f (on-device change)** remain — both need a physical Mini W on USB. Next real milestone: Phase 0 go/no-go Cast spikes on a Linux box + the phones. Check items off as they land. Each top-level phase is one or more small PRs per the repo `CLAUDE.md` (one change per PR, no drive-by refactors). Phases run in order; within a phase, sub-items are roughly ordered too.

---

## Phase S — toolchain bring-up (do this first, before anything else)

Prove the full edit → build → test → flash loop works on a stock checkout, so that later failures are about *our* code, not the setup. No design decisions here. The host-test parts (S.a, S.c, S.e) run anywhere, including a cloud session or CI, with no hardware; the flash parts (S.d, S.f) need a physical Mini on USB.

> **Progress note — S.a + S.b completed in a Claude cloud session, 2026-12-21.** `tools/run_all_tests.sh all` = **OVERALL: ALL TESTS PASS** (both the `tools` and `firmware` groups), run exactly the CI way (`.github/workflows/tests.yml`): `idf.py -B build-ethernet reconfigure` first, then `export SDKCONFIG="$(ls build-ethernet/sdkconfig.jetkvm-*)"` and `export JETKVM_TEST_TOOLCHAIN_BIN="$(dirname "$(command -v riscv32-esp-elf-objcopy)")"` before the firmware group. ESP-IDF **v6.0.2** + RISC-V toolchain (riscv32-esp-elf gcc 15.2.0); web UI built (`npm run build:device -- --outDir dist-p4`, S.b). All 23 managed components fetched and the reconfigure succeeds.
>
> Cloud-session setup notes (none needed on a normal developer machine, which does S.a with the stock `install.sh esp32p4`):
> - **Network.** The managed components and IDF Python constraints come from `components.espressif.com`, `components-file.espressif.com`, `dl.espressif.com`, which the default session network blocks. Fixed by running in a dedicated build environment (`jetkvm-mini build`) that allows those three hosts + the github/raw hosts; toolchain binaries and pip wheels come from github.com / pypi.org (already allowed). Also set `IDF_PYTHON_CHECK_CONSTRAINTS=0`.
> - **jinja2.** `jetkvm_mqtt`'s host test imports `jinja2`; it is not in IDF 6.0's Python venv. `python3 -m pip install jinja2` *inside the sourced IDF env* (venv `idf6.0_py3.13_env`), not the system python.
> - **`jetkvm_screen` cross-repo diff.** `check_ui_contract.sh` runs `diff -qr` of its `ui/` against a sibling `../kvm` checkout *only if that directory exists*. CI checks out only the mini repo, so it is skipped. If you have a `../kvm` clone at a different revision it will report diffs and fail; the mini's own UI contract (its `ui.sha256` + grep assertions) passes on its own. Not a code failure — move/omit `../kvm` for a clean run.

- [x] **S.a. Host build sanity (no hardware).** Clone the fork, install **ESP-IDF 6.0.2** and Node 22. Run `tools/run_all_tests.sh` and confirm the existing host suites pass on a clean tree. This alone validates most of the toolchain. *(Done 2026-12-21: full suite green — see progress note.)*
- [x] **S.b. Build the web UI.** `cd frontend/jetkvm-ui && HUSKY=0 npm ci && npm run build:device -- --outDir dist-p4`. Confirm `dist-p4` is produced. *(Done 2026-12-21.)*
- [x] **S.c. Build the firmware, both variants.** `idf.py -B build-ethernet -DJETKVM_BOARD_VARIANT=ethernet build` and `idf.py -B build-wifi -DJETKVM_BOARD_VARIANT=wifi build`. Then `idf.py -B build-<v> size` and record the free app-partition space (this is also spike 0.e's baseline, N5). *(Done 2026-12-21, both rc=0.)*
  > **N5 baseline (stock tree, ESP-IDF 6.0.2).** App partition is 6 MiB (`ota_0`/`ota_1`, `partitions.csv`). **ethernet:** app 4,651,584 B → **1,639,872 B (26%) free**; DIRAM 57.6 % used. **wifi (Mini W, our dev target):** app 5,796,688 B → **494,768 B (8%) free**; DIRAM 58.0 % used. The Cast feature fits with room to spare: the heavy pieces it needs — mbedTLS (~113 KB), esp_peer/WebRTC (~94 KB), mDNS (~39 KB), esp_libsrtp AES-CTR (~18 KB), cJSON (~9 KB) — are **already linked**, so the only new third-party code is a protobuf runtime for CastV2 framing, **measured ~10 KB** (nanopb @ `-O2` for esp32p4; hand-rolling the few messages is ~2-3 KB). With our own receiver C (~20-50 KB), the whole feature is ~30-60 KB — well inside 483 KiB. **Flash does not gate the codec:** the device only *relays* encoded frames (it never decodes — see design §4), so relaying VP8 (plan 3.g) adds a small RTP packetizer in esp_peer, **not** a decoder — a few KB, no partition change. H.264-only is a *simplification* (no esp_peer change needed), not a flash requirement. The real limits are RAM/PSRAM (§5 of design) and Wi-Fi airtime (0.c). Keep `gcast/` lean regardless (hand-rolled minimal protobuf or protobuf-c; reuse cJSON/mbedTLS/esp_libsrtp; no new heavyweight deps).
- [ ] **S.d. Flash a stock build to the Mini W** (hardware): `idf.py -B build-wifi -p <port> flash monitor`. Confirm it boots, the LCD shows an address, and the web UI loads in a browser.
  > **Recovery / anti-brick (do before the first custom flash).** The Mini has **no secure boot and no flash encryption** (`SECURITY.md`: "its USB and debug ports can flash any firmware"), and the ESP32-P4 download mode lives in mask ROM, so a bad flash is a reflash, not a brick. Three recovery routes, easiest first: (1) the jetkvm.com **recovery page** over USB Web Serial (needs *Menu ▸ Advanced ▸ USB Debugging: On* + EXT cable; keeps settings); (2) **esptool over the USB JTAG/serial debugger** — `tools/e2e/serial_flash.sh <bench> <dir>`, which works "also when the Mini does not boot"; (3) forced **ROM download mode** via the BOOT strap if it won't enumerate. **Never run `espefuse burn-*`** — that is the one irreversible action (our flashing never burns fuses). Precautions: full flash backup `esptool --chip esp32p4 read-flash 0 ALL flash-backup.bin` (restore with `write-flash 0 flash-backup.bin`), back up the TF card, and record the board MAC/serial.
- [x] **S.e. Prove the host edit→test loop.** Make a trivial change to one component's host test (e.g. in `components/jetkvm_mdns/tests`), run `tools/run_all_tests.sh`, see it pick up the change, then revert. This is the loop every later `*_core.c` gets tested through. *(Done 2026-12-21: flipped a `jetkvm_mdns` assertion → `OVERALL: FAILURES` with that suite failing at `test_jetkvm_mdns.c:22`; reverted → `OVERALL: ALL TESTS PASS`. Confirms the runner recompiles live source, no stale binaries.)*
- [ ] **S.f. Prove the device edit→flash loop** (hardware): add one `ESP_LOGI` line near the top of `app_main` (`main/main.c:1142`) — or a temporary LCD string — reflash, confirm it appears in `idf.py monitor` (or on the screen), then revert. Confirms a visible change reaches the device end to end.
- [x] **S.g. Note the environment.** Record IDF version, host OS, Node version, and the serial port/flash procedure in a scratch note, so phase 0 and later work start from a known-good setup. *(Done 2026-12-21: captured durably in [`toolchain-env.md`](./toolchain-env.md) — versions, the CI-way host-test recipe, the N5 size baseline, and the flash/recovery procedure.)*

## Phase 0 — go/no-go spikes (no firmware changes)

Run on a Linux box plus the phones. Goal: prove the borrowed-identity Cast path works with *your* phones before writing firmware. If 0.a fails, switch to the scrcpy fallback (design §8) before going further.

- [ ] **0.a. Prove the identity replay + capture the codec.** See [`spike-0a/README.md`](./spike-0a/README.md). The blocker is device auth: a receiver needs a Google-signed identity, which these tools get by replaying one carved from a vendor binary (out of tree, legally gray — N3), so this repo neither ships nor automates it. Options: (A) proceed on the strong H.264 prior for Android and defer this; (B) do the scrcpy spike instead (design §8), which needs no Cast identity; (C) if you want the real measurement, run castaway/shanocast via their own Nix build on the phones' Wi-Fi and read the `mirroring OFFER` line from the log. → decides whether plan 3.g (VP8) is needed.
- [ ] **0.b. Play a real captured stream through esp_peer.** Save a stream from 0.a as Annex-B; feed it through the debug ingest (1.c) once that exists. Check in Chrome, Firefox and Safari: multi-slice frames, profile acceptance, mid-stream resolution change.
- [ ] **0.c. Mini W airtime.** iperf-style UDP in + the existing WebRTC load (`tools/combined_load`, Wi-Fi bench). Find the highest cast bitrate (target 4-6 Mbit/s @1080p30, else 720p) that keeps the outgoing WebRTC stream clean. Also try hotspot mode (phone and viewing browser both on the Mini W's own network). The wired Mini avoids this limit.
- [ ] **0.d. Android over USB OTG.** Phone via OTG adapter, Mini on EXT power; use the normal HDMI-less UI to type and click. Note which `jetkvm_hid_profiles` profile Android handles best.
- [ ] **0.e. Firmware fit.** `idf.py size` on both variants; record free space in the app partition (N5).
- [ ] **0.f. Write the go/no-go.** One short note per spike; decide Cast vs scrcpy, and the default resolution/bitrate.

## Phase 1 — platform: the external video owner (no protocols yet)

Upstreamable without any Cast code (N6).

- [ ] **1.a. `jetkvm_video` owner enum + park-without-EDID.** Add `jetkvm_video_present_external(owner)` and `jetkvm_video_restore_physical()`; park capture and lend buffers **without** EDID/HPD changes. Generalise `guest_owns_display` into `HDMI | OS_SERVICES | CAST`.
  - [ ] 1.a.i. Branch `guest_display_service` (`jetkvm_video.c:3475`).
  - [ ] 1.a.ii. Branch the skip check in `h264_pipeline_encode_one` (:2324).
  - [ ] 1.a.iii. Relax the `lend_guest_buffers` precondition (:5839).
  - [ ] 1.a.iv. Don't call `set_refused_mode` in the no-signal path (`hdmi_capture_task` :5588-5643) while an external owner is active.
- [ ] **1.b. `jetkvm_cast_source` skeleton.** `cast_source_core.c`: AU assembly, SPS/PPS cache, IDR tagging with `sync_idr_generation`, local 90 kHz clock, gap reporting. Host tests included.
- [ ] **1.c. Debug ingest** (Kconfig, off in release): raw Annex-B over TCP on a dev port. This is the test harness for 0.b and every later phase.
- [ ] **1.d. esp_peer fixes.** Set the RTP marker only on the AU's last NAL (`rtp.c:110,131`); pass an AU-boundary flag from the transport. Parse FIR (FMT=4) in `rtcp_feedback.c:70`.
- [ ] **1.e. Video-state plumbing.**
  - [ ] 1.e.i. Add `source:"cast"` + sender name to `rpc_get_video_state` and the `videoInputState` event (`webrtc_data_channels.c:700, 835-851`).
  - [ ] 1.e.ii. Add an "active source" query next to `jetkvm_video_is_hdmi_connected` for LCD, MQTT and OS Services readers.
- [ ] **1.f. Combined load.** Add `cast_source` to `tools/combined_load/lists.jsonc` and `MEMORY_FEATURES`; confirm no leak when disabled (≤1023 bytes, N4).

## Phase 2 — mDNS multi-service

- [ ] **2.a.** Extend `jetkvm_mdns_plan_t` (`jetkvm_mdns.h:48-56`) and the changes model (`jetkvm_mdns_core.c:26-39`) with a services array: type, port, TXT entries with 64+ byte values.
- [ ] **2.b.** Raise `CONFIG_MDNS_MAX_SERVICES` to 3.
- [ ] **2.c.** Host tests in `components/jetkvm_mdns/tests`.

## Phase 3 — Google Cast receiver

Requires the identity bundle on the TF card (N3); the default build advertises Cast but fails auth honestly.

- [ ] **3.a. `gcast/castv2_core.c`.** Length-prefixed framing; `CastMessage`/`DeviceAuthMessage` codecs (hand-rolled minimal protobuf, or protobuf-c); JSON via the existing cJSON; namespace dispatch for connection, heartbeat, receiver (`GET_STATUS`, `LAUNCH` of the mirroring app id, `GET_APP_AVAILABILITY`) and webrtc OFFER/ANSWER. Host-tested.
- [ ] **3.b. TLS server on 8009** with mbedTLS directly (not httpd), under a `reserve_tls` owner. Cert `notAfter` ≤ 4 days, rotated, clock must be set. (May need to be the identity's own cert — see 3.c.)
- [ ] **3.c. Device-auth provider interface** (`gcast/identity.h`): `get_tls_identity(window)` + `sign_or_lookup(window)`.
  - [ ] 3.c.i. Default provider = *none* (Cast advertised, auth fails).
  - [ ] 3.c.ii. TF-card provider: precomputed per-window signatures (Shanocast/castaway style).
  - [ ] 3.c.iii. `.gitignore` the bundle + a build check that fails if identity material is present in the tree (N3).
- [ ] **3.d. `gcast/offer_core.c` — the codec broker.** From the OFFER's `supportedStreams`, select the stream index whose codec matches the pinned **relay codec** (R4 setting, default h264 — Constrained Baseline, or Main/High without B-frames), echo only that index + the audio index in the ANSWER's `sendIndexes`; else VP8 if 3.g is built; else decline politely. The device never decodes — it just picks the one codec it will relay on both legs and shapes the browser SDP to match. Pick Opus audio. Set `maxBitRate` from `webrtc_transport_guest_bitrate` and the 0.c ceiling. Resolution/fps caps (1080p30, or 720p on Wi-Fi per 0.c).
- [ ] **3.e. `gcast/rtp_core.c`.** Frame reassembly by frame ID; AES-128-CTR decrypt using the P4 no-alloc hardware AES CTR pattern (copy `patches/esp_libsrtp-1.0.0-mbedtls-aes-icm.patch`); RTCP receiver reports; PLI on gaps or on a browser PLI forwarded from `webrtc_transport`.
- [ ] **3.f. Audio.** Opus straight into the audio queue; watch frame duration/channels vs `opus/48000/2`; add the source branch at `webrtc_transport.c:2613`.
- [ ] **3.g. VP8 *relay* in esp_peer** — *only if 0.a shows no H.264*. A packetizer, **not a decoder**: forward the sender's VP8 frames to the browser, which decodes them. RFC 7741 packetization, SDP advertising VP8, keyframe detection; per-codec path for `starts_with_annexb`/`inspect_annexb` (`webrtc_transport.c:491-540`). Medium dev effort, few KB of flash (no libvpx); touches upstream esp_peer.

## Phase 4 — UI and LCD

- [ ] **4.a. Capability flags** `cast_source` and `google_cast`: one line in `rpc_video.c:65-110`, the `Capability` union in `stores.ts:785-810`, a row in `frontend/UPSTREAM.md`.
- [ ] **4.b. Settings section** in `devices.$id.settings.video.tsx`, modelled on the OS Services video-source control (`devices.$id.settings.os-services.tsx:103-133, 320-337`). Strings in `localization/messages`.
- [ ] **4.c.** Waiting overlay, diagnosis skip, LCD label + state hash (`jetkvm_screen.c:770-778, 1737`).
- [ ] **4.d.** e2e specs under `frontend/jetkvm-ui/e2e/mini/`; screenshots for the PR (repo rule).

## Phase 5 — hardening

- [ ] **5.a.** Integration tests in `tools/integration/tests/cast_source.test.mjs`, driving the debug ingest and a scripted Cast sender.
- [ ] **5.b.** Full `tools/combined_load` run with the Cast receiver on.
- [ ] **5.c.** Interop matrix: Redmi and Samsung Galaxy A/C, each over Wi-Fi to the wired Mini and the Mini W, plus Chrome desktop mirroring.
- [ ] **5.d.** Watchdog-safe teardown; recovery on network change / DHCP renew.

## Upstream PR mapping (N6)

Open a design issue per feature first (lesson from `kvm#1329`). Before each PR: targeted `integration` + `e2e`; for PRs touching memory/resources (2, 4, 6), also `tools/combined_load/run.sh <bench>` (short); UI PRs need screenshots.

- [ ] **PR1** — esp_peer marker-per-AU + RTCP FIR parsing (plan 1.d). *Upstream: yes (bug fix + host test).*
- [ ] **PR2** — `jetkvm_video` owner enum + park-without-EDID (plan 1.a). *Upstream: yes.*
- [ ] **PR3** — `jetkvm_mdns` multi-service (phase 2). *Upstream: yes (+ host test).*
- [ ] **PR4** — external video source core + debug ingest (plan 1.b, 1.c, 1.e, 1.f). *Upstream: likely (test harness + generic source).*
- [ ] **PR5** — video-state `cast` plumbing, UI overlay, diagnosis skip, LCD label (phase 4). *With PR6, or PR4 if it lands.*
- [ ] **PR6** — Google Cast receiver `gcast/` + identity-provider interface, no identity in tree (phase 3). *Offer it, but expect it to stay in the fork.*
