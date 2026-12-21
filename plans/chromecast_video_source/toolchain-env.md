# Known-good toolchain / environment (S.g)

Recorded 2026-12-21 from the Claude cloud session where Phase **S.a–S.c + S.e**
were proven green. This is the setup every later phase starts from; if a build
or test breaks, compare against this before suspecting feature code.

## Versions proven here

| Tool | Version |
|---|---|
| ESP-IDF | **v6.0.2** (tag `v6.0.2`; `idf.py --version` prints `v6.0.2-dirty` only because the project's component patches touch the IDF tree) |
| RISC-V cross-gcc | `riscv32-esp-elf-gcc` 15.2.0 (crosstool-NG `esp-15.2.0_20251204`) |
| Target SoC | `esp32p4` (forced in `CMakeLists.txt`) |
| IDF Python venv | Python 3.13.18 at `~/.espressif/python_env/idf6.0_py3.13_env/` |
| Host C compiler (host tests) | `cc` = gcc 13.3.0 (Ubuntu 24.04) |
| CMake / Ninja | 3.28.3 / 1.11.1 |
| Node / npm | **v22.23.5** / 10.9.9 (CI pins Node 22.21.1; any 22.x works) |
| jq | 1.7 |
| Host OS | Ubuntu 24.04.5 LTS, kernel 6.18 |

Board variants: `-DJETKVM_BOARD_VARIANT=ethernet` (wired Mini, IP101) and
`-DJETKVM_BOARD_VARIANT=wifi` (Mini W, ESP32-C5 over SDIO). Develop on **wifi**.

## Reproducing the setup

On a normal developer machine with unrestricted internet this is just the
stock ESP-IDF flow — none of the cloud workarounds below are needed:

```sh
git clone https://github.com/espressif/esp-idf -b v6.0.2 ~/esp/esp-idf
cd ~/esp/esp-idf && ./install.sh esp32p4 && . ./export.sh
cd <repo> && idf.py -B build-wifi -DJETKVM_BOARD_VARIANT=wifi build
```

### Cloud-session specifics (this environment only)

- **Network.** Managed components + IDF Python constraints come from
  `components.espressif.com`, `components-file.espressif.com`,
  `dl.espressif.com`, which the default session network blocks. This session
  runs in a dedicated environment (`jetkvm-mini build`) that allowlists those
  three plus the github/raw hosts; pip wheels + toolchain binaries use
  pypi.org / github.com (already allowed).
- `export IDF_TOOLS_PATH=/home/user/.espressif` and
  `export IDF_PYTHON_CHECK_CONSTRAINTS=0` before sourcing `export.sh`
  (skips the `dl.espressif.com` constraints fetch).
- `python3 -m pip install jinja2` **inside the sourced IDF venv** —
  `jetkvm_mqtt`'s host test imports it and IDF 6.0 doesn't ship it.

## Running the host tests the CI way (`.github/workflows/tests.yml`)

```sh
cd ~/esp/esp-idf && export IDF_TOOLS_PATH=~/.espressif IDF_PYTHON_CHECK_CONSTRAINTS=0
source ./export.sh
cd <repo>
# web_app refuses to configure without a built UI:
mkdir -p frontend/jetkvm-ui/dist-p4 && echo '<!doctype html><title>t</title>' > frontend/jetkvm-ui/dist-p4/index.html
idf.py -B build-ci reconfigure            # downloads + patches managed components, writes sdkconfig
export SDKCONFIG="$(ls build-ci/sdkconfig.jetkvm-*)"
export JETKVM_TEST_TOOLCHAIN_BIN="$(dirname "$(command -v riscv32-esp-elf-objcopy)")"
tools/run_all_tests.sh all                # => OVERALL: ALL TESTS PASS
```

- The generated config is named `sdkconfig.jetkvm-lwip-*` inside the build dir,
  **not** `sdkconfig` at the repo root; the `SDKCONFIG` export points the
  firmware-group tests at it (the `jetkvm_memory_policy` static test reads it).
- **`jetkvm_screen`:** `check_ui_contract.sh` does a `diff -qr` of its `ui/`
  against a sibling `../kvm` checkout *only if that directory exists*. CI has no
  such sibling, so it's skipped. A `../kvm` clone at a different revision will
  make this suite fail on the diff — the mini's own UI contract
  (`ui.sha256` + grep assertions) still passes. Move/omit `../kvm` for a clean
  run.

## Firmware size baseline (N5)

6 MiB app partition (`ota_0`/`ota_1`). Stock tree, ESP-IDF 6.0.2:

| Variant | App image | Free in partition |
|---|---|---|
| ethernet | 4,651,584 B | 1,639,872 B (26 %) |
| **wifi (Mini W)** | 5,796,688 B | **494,768 B (8 %)** |

The Mini W's ~483 KiB is the hard flash budget for the whole Cast feature.

## Flashing / recovery (hardware, not runnable from the cloud session)

No secure boot, no flash encryption (`SECURITY.md`) → a bad flash is a reflash,
not a brick; ESP32-P4 download mode is in mask ROM.

- Flash: `idf.py -B build-wifi -p <port> flash monitor`.
- Recover, easiest → most robust: (1) jetkvm.com **recovery page** over USB Web
  Serial (needs *Menu ▸ Advanced ▸ USB Debugging: On* + EXT cable; keeps
  settings); (2) `tools/e2e/serial_flash.sh <bench> <dir>` — works even when the
  Mini won't boot; (3) forced **ROM download mode** via the BOOT strap.
- **Back up first:** `esptool --chip esp32p4 read-flash 0 ALL flash-backup.bin`
  (restore with `write-flash 0 flash-backup.bin`), and copy the TF card.
- **Never run `espefuse burn-*`** — the only irreversible action; our flashing
  never burns fuses.
