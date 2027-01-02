# Installing

> **Read this first.** Once a stock radio is flashed it can't go back. CHIRP then needs
> [Kestrel's own driver](CHIRP.md). Only flash a radio whose ID screen (turn it on while holding **8**) says `5RHNRF B` and
> `V0.07`, or `5RHNRFB-YP07`: see the [README](../README.md#check-your-radio-first).

## The easy way: your browser

**[Open the web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/)** in Chrome or Edge on a computer. It takes
you through the check, the backup, the firmware and the apps, and it can edit channels. The Settings app is
installed with the firmware; you choose the others. It needs only a
Baofeng programming cable and a charged battery. The page is new and has so far only been tested with a
simulated radio.

The rest of this guide does the same with the Python tools.

## What you need

- This repository, from the [latest release](https://github.com/polystirenman/UV-5RM-Kestrel/releases/latest):
  download **Source code (zip)** and unzip it. It has the tools (`tools/`) and the release files
  (`release/`) together. Use a fresh copy for each update: the tools change with the firmware,
  and an older `tools/cps_tool.py` can't install all the apps.
- Python 3 with pyserial: `pip install pyserial` (Windows: `py -m pip install pyserial`)
- A Baofeng programming cable, pushed **all the way** into the radio's jack
- A charged battery

Run every command from the top folder of this repository. The examples use `PORT` for the serial
port:

| System | Port looks like | Python command |
|---|---|---|
| Windows | `COM3` (Device Manager → Ports) | `py` |
| macOS | `/dev/cu.usbserial-XXXX` | `python3` |
| Linux | `/dev/ttyUSB0` | `python3` |

To list the ports: `python3 -m serial.tools.list_ports`.

## 1. Back up the radio

Flash mode can't read the radio, so back it up first, with the radio on at its main screen.

**Stock radio (first flash):**

```
mkdir my-backup
python3 tools/radio_read.py PORT my-backup/factory_memory.img
```

**Radio already running this firmware (or UV-5RM-Radio-Mod):**

```
python3 tools/backup_radio.py PORT my-backup
```

This saves the channels, the settings and the list of installed apps, then restarts the radio.
If either one doesn't answer, turn the radio off and on and try again.

## 2. Enter flash mode

1. Turn the radio **off**.
2. Hold **both small side buttons** next to PTT (not PTT itself).
3. Turn the radio **on**. The screen stays **black**: that's flash mode. Let go.

Check that the bootloader answers. This only sends a handshake and writes nothing:

```
python3 tools/bootloader_probe.py PORT
```

You want `BOOTLOADER ANSWERED`.

## 3. Flash the firmware

```
python3 tools/flash_bf.py release/firmware.BF PORT 38e344f321d65940
```

The last argument is the start of the file's SHA-256 (see `release/SHA256SUMS`); the tool refuses a
file that doesn't match. Wait for `FLASH COMPLETE`. The radio then starts the new firmware.

The bootloader and the radio's calibration area are never written.

## 4. Install the apps

Turn the radio on normally and leave it on its main screen. Then install all 24 apps in one
go (on Windows, put it all on one line without the `\`):

```
python3 tools/cps_tool.py PORT app \
  0 release/apps/0-settings.app 1 release/apps/1-channels.app \
  2 release/apps/2-locator.app 3 release/apps/3-spectrum.app \
  4 release/apps/4-band-sweep.app 5 release/apps/5-range-check.app \
  6 release/apps/6-satellite.app 7 release/apps/7-scanner.app \
  8 release/apps/8-fm-radio.app 9 release/apps/9-freq-copy.app \
  10 release/apps/10-fox-hunt.app 11 release/apps/11-repeater-finder.app \
  12 release/apps/12-band-scan.app 13 release/apps/13-activity-log.app \
  14 release/apps/14-messages.app 15 release/apps/15-signal-chart.app \
  16 release/apps/16-pmr446.app 17 release/apps/17-cw-trainer.app \
  18 release/apps/18-tone-call.app 19 release/apps/19-calculator.app \
  20 release/apps/20-radio-calc.app 21 release/apps/21-timer.app \
  22 release/apps/22-radio-guide.app 23 release/apps/23-snake.app
```

Each app is read back and checked after it's written. Flash the firmware first: slots 16–31 need v2.0 or
later, slots 9–15 v1.1 or later. Older firmware refuses them (`RADIO REFUSED … error 02`) and changes nothing.

**Slots 16–31 replace the factory's Chinese font.** They're in the part of the memory chip where the factory
firmware kept that font. Kestrel doesn't use it, and there's no factory firmware to go back to, so nothing is
missing afterwards. If you'd still like to keep a copy, save it before you install an app there (it only reads,
and takes a few minutes):

```
python3 tools/cps_tool.py PORT dump 10000 80000 my-backup/factory-font.bin
```

**Updating:** flash the new firmware, then install the apps that are new or changed since your version. Installing all 24 again is fine too.

| From | Slots to install |
|---|---|
| v2.0.2 or v2.0.1 | 1, 3, 4, 7 and 8 |
| v2.0 | 1, 3–8, 14 and 18–23 |
| v1.1.7 | 1, 3–8, 14 and 16–23 |
| v1.1.6 or v1.1.5 | 1, 3–8, 10 and 14–23 |
| v1.1.4 | 1 and 3–23 |
| Anything older | All 24 |

If you changed the order of your apps, use your own slot numbers. Channels and settings stay on the radio.

**Another order:** any app works in any slot; give the slot number you want in the command. Up to v1.1.2,
keep Spectrum in slot 3 and Scanner in slot 7, because `#` `7` and a side key set to Text open those slots.
Later firmware finds the two apps wherever they are.

**Settings goes first:** whatever order you choose, install `0-settings.app` first and in slot 0, the first
place in the radio's app list. You need it right after flashing (No TX, time zone, side keys), and
**MENU**, **1** then opens it, as the manual describes. The web flasher does this by itself. The command counts slots from 0 and the radio's
list counts from 1, so slot 1 in the command is the second place.

## 5. After flashing

How to use the radio from here on: the [user manual](MANUAL.md).

- **Transmit:** if the radio won't transmit, open Settings → All channels → No TX and set it off.
- **Clock and position:** set the time zone, and your latitude and longitude for Satellite and
  Locator, in Settings. Satellite asks for the UTC date and time when the clock isn't set.

## Channels with CHIRP

CHIRP can read and write the radio's channels directly once you load Kestrel's driver,
[`chirp/kestrel_chirp.py`](../chirp/kestrel_chirp.py). The [CHIRP guide](CHIRP.md) shows how.

## Channels from a CHIRP CSV

You can also load channels from a CSV file, such as one exported from CHIRP:

```
python3 tools/csv2channels.py my-channels.csv channels.bin
python3 tools/write_channels.py PORT channels.bin
```

Columns can be in any order, and common names from other programs work too, such as `RX Freq` and `TX Freq`.
To lock a channel's transmitter, write `TX lock` in its Comment, or add a `TX Lock` column with `Yes`.
Airband channels (108 to 137 MHz) are always TX locked, whatever the file says.
If the file doesn't make clear where or whether a channel may transmit, the channel becomes receive only or
TX locked. `csv2channels.py` lists these, and anything it left out: read its report before you write.

`write_channels.py` **replaces the whole channel list**; channels missing from the CSV end up empty. The
band groups stay. The radio must be on at its main screen.

## Satellites

The Satellite app predicts passes from orbital elements (TLEs) stored on the radio. TLEs go stale
in a week or two, so refresh them before use:

1. Edit `firmware/tools/satpack/sats.txt`. Each line is
   `NAME|RX MHz|TX MHz|RX tone|TX tone|TLE line 1|TLE line 2`. Tones are in tenths of Hz (670 =
   67.0 Hz), 0 means none, and TX 0 means receive only. Current TLEs are on
   [CelesTrak](https://celestrak.org/NORAD/elements/gp.php?GROUP=amateur&FORMAT=tle).
2. With the radio on its main screen (this needs Rust, see [BUILDING.md](BUILDING.md)):

   ```
   python3 firmware/tools/push_sat.py firmware/tools/satpack/sats.txt PORT
   ```

## Troubleshooting

| Problem | Try |
|---|---|
| `NO BOOTLOADER RESPONSE` | The screen must be black, not booted normally. Power off, hold **both** side buttons firmly, power on. Push the cable in harder. Check the port. |
| `could not open port` | Something else has the port: close CHIRP or other terminals, then unplug and replug the cable. |
| An app or backup command gets no answer | The radio must be on at its main screen, not in a menu or app. Turn it off and on and retry. |
| `file hash ... != ...` | The `.BF` file isn't the release file. Download it again. |
