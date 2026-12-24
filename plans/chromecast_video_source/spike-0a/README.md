# Spike 0.a: which codec do the phones offer?

**Goal:** confirm what video codec the Redmi/Samsung phones put in their Cast
*mirroring* OFFER (h264 / vp8 / vp9), so we know whether the H.264-only relay
path is enough or the VP8 relay (plan 3.g) is needed.

Status: **not run.** This file is instructions, not a tool — see "The identity
blocker" for why there is no ready-to-run script here.

## The identity blocker (read first)

A Cast receiver must answer the sender's `AuthChallenge` with a **Google-signed
Cast device certificate**. The phone rejects anything else *before* it sends the
OFFER, so you cannot see the codec without passing device auth. No software
receiver has such a certificate — Cast device keys are fused into licensed
hardware.

Every open-source receiver (castaway, shanocast, AirServer, AirReceiver itself)
gets past this the same way: **replay a borrowed identity.** castaway's build
reconstructs it by reverse-engineering SoftMedia's private Cast device key out of
their proprietary `libAirReceiver.so` (`nix/airreceiver-carve.*`), plus a table of
precomputed signatures. castaway marks that output `license = unfree`,
"SoftMedia's material … not ours to redistribute."

So, honestly:
- There is **no identity in this repo** and there never will be (requirement N3).
- Obtaining one means running one of those projects' own carve/build on your own
  machine. That is your decision. The caveats are real: it is another company's
  private key; extracting it is legally gray (DMCA §1201 circumvention); Google
  can revoke it via the Cast CRL at any time; and it must **never** be committed
  here or included in an upstream PR to `jetkvm/mini`.

## Option A — is the spike even necessary?

For **Android screen mirroring specifically, the answer is almost certainly
H.264.** Android's "Cast my screen" encodes with the device's hardware video
encoder, and H.264/AVC hardware encode is universal on Redmi/Samsung A/C-class
phones; hardware VP8/VP9 *encode* is rare on them. Chrome *desktop* mirroring is
the sender that commonly offers VP8/VP9.

So you can reasonably **proceed on the H.264-only assumption** for the phones and
treat 0.a as confirmation to do later (or only if a device misbehaves). The plan
already designs for H.264 and treats VP8 as a small, deferrable relay add-on
(plan 3.g), so this does not block phases 1–2.

## Option B — the scrcpy fallback avoids the whole problem (Android)

The plan's fallback (design §8) is **scrcpy over wireless ADB**: plain H.264, no
certificates, no borrowed identity. If the point is "get an HDMI-less Android
screen into the JetKVM," scrcpy sidesteps Cast device-auth entirely and reuses
plan phases 1–2, 4–5 — only the `gcast/` adapter is swapped. If the identity
problem feels like a dead end, do the scrcpy spike instead of 0.a.

## Option C — actually capture the OFFER (needs a borrowed identity, your call)

Run **castaway** via its **own Nix build**, on a machine on the phones' Wi-Fi.
That build runs the carve as its authors intend; this repo neither ships nor
automates it. The carve env is in castaway's `commonArgs`, so the lightweight
`castaway-portable` target (protocol stack only, no renderer/browser) gets the
identity too.

**Platform: `x86_64-linux` only.** castaway's flake targets `x86_64-linux`
exclusively (its own comments call Darwin and aarch64-linux "aspirational"), so
it will **not** build on an Intel Mac (`x86_64-darwin`) directly. Two ways to get
an `x86_64-linux` host on the phones' network:

- **A spare x86_64 Linux box** (or a Linux live-USB on any PC on the LAN) —
  simplest, and the platform castaway actually tests on.
- **An x86_64 Linux VM on the Mac with *bridged* networking** (UTM, VirtualBox,
  VMware Fusion). Bridged — not NAT — is essential: the VM needs its own LAN IP so
  Cast's mDNS multicast reaches the phone and back. NAT (the default) hides the VM
  and discovery fails. Docker Desktop on the Mac has the same NAT problem; use a
  bridged VM, not a container.

Steps on that Linux host:

1. Install Nix with flakes enabled (the Determinate Systems installer does both).
   The host needs internet: the carve fetches a pinned AirReceiver build.
2. `nix run github:schlarpc/castaway#castaway-portable` (or clone and
   `nix run .#castaway-portable`). The first build is slow; it compiles castaway
   and runs the carve.
3. Watch the log. Default level is already `info`, which prints:
   - `mirroring OFFER offered=[...]` — **the answer**, e.g. `0:h264 2:vp8`.
   - `Cast mirroring negotiated video=H264 audio=Opus` — what it selected.
   - `CASTv2 sender connected` / startup line naming the identity and its expiry.
   (If a distro's defaults hide it, `RUST_LOG=info`. No `trace` needed.)
4. On the phone: same Wi-Fi (no guest network, no VPN), Google Home →
   *Cast my screen* → pick castaway's name. Repeat for each phone.

shanocast is an alternative (its `shanocast.patch` embeds the AirReceiver
signatures, so its Nix build is self-contained), but it also builds Google's
Openscreen and is heavier; castaway-portable is the lighter path.

### Recording the result

Whichever option, write the finding into the plan at `0.a`: for each phone, the
list of offered video codecs and the chosen one, and whether auth passed. If any
OFFER lacks H.264, that is the signal to scope plan 3.g (VP8 relay) or switch to
scrcpy.

Any capture of a live cast is a picture of the phone's screen — keep it off this
repo and off any share.
