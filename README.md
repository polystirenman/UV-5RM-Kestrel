# Kestrel: custom firmware for the Baofeng UV-5RM

Open-source firmware written in Rust for the Baofeng UV-5RM (AT32F421 processor, BK4829 RF chip),
plus nine add-on apps: a spectrum view, band sweep, scanner, satellite tracking, a two-radio range
check and more.

It is built on [UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) by
jakegarrett13-afk. See [Credits](#credits).

**[User manual](docs/MANUAL.md):** every key, screen, setting and app, with screenshots.

> **Flashing can't be undone.** No copy of the factory firmware is known for this hardware, so
> there's no way back to stock, and CHIRP stops working with the radio. A bad flash could brick it.
> It has been tested on one radio. Use it at your own risk.

<table>
<tr>
<td align="center"><img src="docs/screenshots/main-single.png" width="240" alt="Main screen, receiving"><br>Main screen, receiving</td>
<td align="center"><img src="docs/screenshots/spectrum.png" width="240" alt="Spectrum with waterfall"><br>Spectrum with waterfall</td>
<td align="center"><img src="docs/screenshots/satellite-track.png" width="240" alt="Tracking a satellite pass"><br>Tracking a satellite pass</td>
</tr>
</table>

The screenshots are the release firmware and apps running in an emulator with made-up demo data
([tools/screenshots.py](tools/screenshots.py)), so they show exactly what the radio draws.

## Check your radio first

This firmware fits only one hardware version. Radios that look the same can have a different chip.

1. Turn the radio off, then hold **8** while turning it on.
2. Read the screen, then turn the radio off without pressing anything else.

| Screen says | What to do |
|---|---|
| `5RHNRFB-YP07` | Right hardware, carry on |
| Anything else | **Don't flash it.** It may boot but not transmit or receive |

## Main screen

- **Two watch cards**, A (blue) and B (amber), with tall frequency digits on the right, big channel
  names, and chips for mode, width, power and tones. The active card is highlighted.
- **S-meter** in S-units and dBm, corrected per band.
- **FM, AM or USB per channel.** AM uses the RF chip's own AM demodulator, with AGC set for airband.
- **Narrow channels at 12.5 kHz or 6.25 kHz** (Settings → All channels → Narrow).
- **Squelch tail removal:** the tail tone at the end of a transmission is muted, not heard as a burst.
- **Quick settings:** hold **MENU** for tiles: mode, width, power, step, squelch and TX lock.
- **Hold a digit** to change one setting right away:

  | Hold | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
  |---|---|---|---|---|---|---|---|---|---|---|
  | Sets | Squelch (live signal and noise readout) | Step | Power | Battery saver | VOX | Wide / narrow | Backlight | Dual watch | Mode | TX time limit |

- **`#` then a digit:** 1 swap A and B · 2 copy the active side to the other · 3 reverse ·
  4 next colour theme · 5 scan range = A to B · 6 frequency history · 7 Spectrum on that range ·
  8 tone search · 9 priority channel · 0 monitor.
- **Tone search:** `#` `8` while a repeater talks finds its CTCSS tone or DCS code and sets it on
  the channel.
- **Scan:** hold **#**. **Band** picks a set of channels or a custom range to use and scan. Side 1
  skips a channel for this scan, Side 2 takes it out of the scan list. Dual watch waits on a side
  after its signal ends, so you hear the reply.
- **Six colour themes**, a UTC clock with your time zone in the status bar, a TX time-out bar,
  per-channel TX lock, a low-battery TX guard and power saving while idle.
- **Other keys:** VM switches VFO / channel, A/B switches side, **\*** dials DTMF, hold **\*** locks the
  keys. The side keys are set in Settings → Keys.

<table>
<tr>
<td align="center"><img src="docs/screenshots/main-dual.png" width="240" alt="Dual watch, B receiving"><br>Dual watch, B receiving</td>
<td align="center"><img src="docs/screenshots/squelch.png" width="240" alt="Hold 0: live squelch readout"><br>Hold 0: live squelch readout</td>
<td align="center"><img src="docs/screenshots/theme.png" width="240" alt="One of the six themes"><br>One of the six themes</td>
</tr>
</table>

## Apps

Press **MENU** on the main screen to open the app list. Details and keys are in
[docs/APPS.md](docs/APPS.md) and, in full, in the [user manual](docs/MANUAL.md#13-apps).

<table>
<tr>
<td align="center"><img src="docs/screenshots/app-list.png" width="240" alt="App list"><br>App list</td>
<td align="center"><img src="docs/screenshots/settings.png" width="240" alt="Settings"><br>Settings</td>
<td align="center"><img src="docs/screenshots/channels.png" width="240" alt="Channels"><br>Channels</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/locator.png" width="240" alt="Locator"><br>Locator</td>
<td align="center"><img src="docs/screenshots/bandsweep.png" width="240" alt="Band sweep"><br>Band sweep</td>
<td align="center"><img src="docs/screenshots/rangecheck.png" width="240" alt="Range check"><br>Range check</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/satellite.png" width="240" alt="Satellite passes"><br>Satellite passes</td>
<td align="center"><img src="docs/screenshots/scanner.png" width="240" alt="Scanner, stopped on a signal"><br>Scanner, stopped on a signal</td>
<td align="center"><img src="docs/screenshots/fm.png" width="240" alt="FM radio"><br>FM radio</td>
</tr>
</table>

| Slot | App | What it does |
|---|---|---|
| 0 | Settings | Every setting, grouped: this channel, all channels, audio, display, keys, ANI, system |
| 1 | Channels | Browse, edit, name, move, sort and delete channels, in zones |
| 2 | Locator | Maidenhead square, distance, bearing and a compass to another station |
| 3 | Spectrum | Live spectrum with waterfall, cursor, peak list and listening |
| 4 | Band sweep | Repeated sweeps over a whole band, with a list of signals found and their tones |
| 5 | Range check | Two-radio link test: each radio reports how strongly it heard the other |
| 6 | Satellite | Pass predictions and Doppler-corrected tracking for amateur satellites |
| 7 | Scanner | Band scanner with built-in and user bands, hit and skip lists |
| 8 | FM radio | FM broadcast (87.5–108 MHz) with memories, seek and a sleep timer |

## Install

You need Python 3 with pyserial (`pip install pyserial`), a Baofeng programming cable and a charged
battery. In short:

1. Back up the radio.
2. Flash `release/firmware.BF` in flash mode: hold **both side buttons** while turning it on.
3. Install the apps from `release/apps` with the radio on its main screen.

Step-by-step commands: [docs/INSTALL.md](docs/INSTALL.md). Building from source:
[docs/BUILDING.md](docs/BUILDING.md).

## On the air

You alone are responsible for what this radio transmits. Transmit only on frequencies you're
licensed for, and identify as your licence requires. Settings → System → Band lock limits transmit
to one plan's bands (for example FCC ham, CE ham, PMR446 or GMRS/FRS). If the radio won't transmit
after flashing, check Settings → All channels → No TX.

## Credits

- [UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) by
  jakegarrett13-afk: the project this one is built on. It provided the firmware core, the app
  system, the programming protocol, the flashing and backup tools, and the first versions of
  several apps. Its own credits apply to everything taken from it.
- [bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open) by sophiel-meow: the
  open firmware that UV-5RM-Radio-Mod is built on, which grew from
  [bf-k61-firmware-aura](https://github.com/sophiel-meow/bf-k61-firmware-aura).
- [Baofeng-UV-5RM-5RH-RE](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE) by amoxu: reverse
  engineering of the radio and the `.BF` file format used by `tools/wrap_bf.py`.
- [embedded-graphics](https://github.com/embedded-graphics/embedded-graphics) (MIT / Apache-2.0)
  and its X11 misc-fixed fonts (public domain).
- `firmware/at32f421-pac`: peripheral access crate for the AT32F421, Apache-2.0, with its own
  `LICENSE`.

## Donations

Kestrel is free and always will be. If it's useful to you and you'd like to support more work on
it, donations are welcome by PayPal:

1. Open **[PayPal: Send money](https://www.paypal.com/myaccount/transfer/homepage/pay)** and log in.
2. Send to `uvb76@icloud.com`.

Thank you!

## License

GPL-3.0, the same as the firmware it's built on. See [LICENSE](LICENSE). Provided as is, with no
warranty.
