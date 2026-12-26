# Building from source

## Tools

- [Rust](https://rustup.rs). `firmware/rust-toolchain.toml` picks the stable toolchain and adds
  the `thumbv7em-none-eabi` target.
- Python 3. Nix users can use `firmware/flake.nix` instead.

## Firmware

```
cd firmware
cargo build --release
python3 ../tools/elf2bin.py target/thumbv7em-none-eabi/release/bf5rh-fw image.bin
python3 ../tools/wrap.py image.bin firmware.BF
```

`elf2bin.py` reports how much of the 60 KB firmware area is used. `wrap.py` encrypts the image into
the `.BF` format the bootloader takes. Flash it as in [INSTALL.md](INSTALL.md), with the first 16
characters of `shasum -a 256 firmware.BF` as the last argument.

The firmware build is reproducible: this tree gives the same bytes as `release/firmware.BF`.

## Apps

Each app is one to four parts, built separately. A part must fit the 8 KB app area, or 12 KB
for a part that only computes and then hands over to the next (Satellite's prediction).
`tools/check_app.py` builds the parts, checks the sizes and packs them into one `.app`:

```
cd firmware
python3 tools/check_app.py apps/settings/menu apps/settings/radio apps/settings/system -o settings.app --name Settings
python3 tools/check_app.py apps/chanmgr -o chanmgr.app --name Channels
python3 tools/check_app.py apps/locator/view apps/locator/edit -o locator.app --name Locator
python3 tools/check_app.py apps/spectrum/sweep apps/spectrum/setup apps/spectrum/peaks -o spectrum.app --name Spectrum
python3 tools/check_app.py apps/bandsweep/sweep apps/bandsweep/setup apps/bandsweep/hits -o bandsweep.app --name "Band sweep"
python3 tools/check_app.py apps/rangecheck/init apps/rangecheck/link -o rangecheck.app --name "Range check"
python3 tools/check_app.py apps/satellite/list apps/satellite/predict apps/satellite/track -o satellite.app --name Satellite
python3 tools/check_app.py apps/scanner/scan apps/scanner/setup apps/scanner/hits -o scanner.app --name Scanner
python3 tools/check_app.py apps/fm -o fm.app --name "FM radio"
python3 tools/check_app.py apps/freqcopy -o freq-copy.app --name "Freq copy"
python3 tools/check_app.py apps/foxhunt -o fox-hunt.app --name "Fox hunt"
python3 tools/check_app.py apps/rptfind -o repeater-finder.app --name "Repeater finder"
python3 tools/check_app.py apps/bandscan -o band-scan.app --name "Band scan"
python3 tools/check_app.py apps/actlog apps/actlogview -o activity-log.app --name "Activity log"
python3 tools/check_app.py apps/messages/start apps/messages/inbox -o messages.app --name Messages
python3 tools/check_app.py apps/sigchart -o signal-chart.app --name "Signal chart"
python3 tools/check_app.py apps/pmr446 -o pmr446.app --name PMR446
python3 tools/check_app.py apps/cwtrain -o cw-trainer.app --name "CW trainer"
python3 tools/check_app.py apps/tonecall -o tone-call.app --name "Tone call"
python3 tools/check_app.py apps/calc -o calculator.app --name Calculator
python3 tools/check_app.py apps/radiocalc -o radio-calc.app --name "Radio calc"
python3 tools/check_app.py apps/timer -o timer.app --name Timer
python3 tools/check_app.py apps/guide -o radio-guide.app --name "Radio guide"
python3 tools/check_app.py apps/snake -o snake.app --name Snake
```

The first part listed is the one that starts. Install with `tools/cps_tool.py` (see
[INSTALL.md](INSTALL.md#4-install-the-apps)).

App builds depend on the folder they're built in: Cargo hashes the path into symbol names, which
can change the code layout. Apps built elsewhere work the same, but some may not match the release
files byte for byte.

## Screenshots

`tools/screenshots.py` runs the firmware and apps in an ARM emulator (`tools/screen_emu.py`, built
on [Unicorn](https://www.unicorn-engine.org)) and saves each screen as a PNG. It uses demo
channels, demo signals and a demo position; it never reads a radio.

```sh
python3 -m pip install unicorn
python3 tools/screenshots.py release/firmware.BF release/apps docs/screenshots \
    firmware/tools/satpack/sats.txt
```

It takes about ten minutes. After the satellite list, `readme` takes only the README's pictures,
`manual` only the user manual's, `apps` only those of apps 10–24, and scene names (`main_single`, `spectrum`, ...) only those. The
satellite screens need Rust to build the satellite table; leave the list out to skip them.

## Rules the code keeps to

- `firmware/abi/src/lib.rs` is the interface between firmware and apps. Its CRC-32 is the build hash
  both sides check, so any change to it means rebuilding every app.
- `firmware/memory.x` keeps the firmware at 60 KB; the bootloader and calibration sit around it.
- Apps don't use `core::fmt`: it doesn't fit. The processor has no FPU, so floating point and
  64-bit division are slow and large; only Locator, Satellite's prediction and Radio calc use floats.

## Layout

| Path | What |
|---|---|
| `firmware/src` | The firmware: drivers (`drivers/`), radio control (`device/`), main screen (`ui/`), keys and modes (`app/`) |
| `firmware/apps` | The 24 apps. `kit.rs` and `shown.rs` are code the newer ones share |
| `firmware/abi` | The firmware ↔ app interface |
| `firmware/sgp4mini` | Small SGP4 orbit propagator used by Satellite and `satpack` |
| `firmware/tools` | App packing and the satellite table tools |
| `tools` | Flashing, backup, app install, channel import, image and screenshot tools |
| `docs` | Install, apps, building, and the user manual (`MANUAL.md`) |
| `docs/screenshots` | Screenshots made with `tools/screenshots.py` |
| `release` | Ready-built firmware and apps |
