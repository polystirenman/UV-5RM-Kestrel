# Kestrel: custom firmware for the Baofeng UV-5RM

Open-source firmware written in Rust for the Baofeng UV-5RM (AT32F421 processor, BK4829 RF chip),
plus 24 add-on apps: a spectrum view, band sweep, scanner, satellite tracking, short text messages,
a fox-hunt meter, a two-radio range check, a Morse trainer, calculators and more, with room for 32.
**[You can program the channels with CHIRP](#program-it-with-chirp)**, using Kestrel's own driver.

It is built on [UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) by
jakegarrett13-afk. See [Credits](#credits).

## [▶ Open the web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/)

**Install Kestrel from your browser**, with no Python and no command line. The page takes you through
checking, backing up and flashing the radio and installing the apps, and it can edit channels. You need Chrome
or Edge on a computer, and a Baofeng programming cable.

> **Flashing can't be undone.** No copy of the factory firmware is known for this hardware, so
> there's no way back to stock. A bad flash could brick it. Each release is tested on one radio. Use it at
> your own risk. To use CHIRP afterwards, load [Kestrel's own driver](#program-it-with-chirp).

<a href="https://polystirenman.github.io/UV-5RM-Kestrel/web/"><img src="docs/screenshots/web-flasher.png" width="700" alt="The web flasher's first step: checking that Kestrel fits your radio"></a>

The page is new and has so far only been tested with a simulated radio, so please
[report anything odd](https://github.com/polystirenman/UV-5RM-Kestrel/issues). The
[Python tools](docs/INSTALL.md) do the same jobs from the command line.

**[User manual](docs/MANUAL.md):** every key, screen, setting and app, with screenshots.

<table>
<tr>
<td align="center"><img src="docs/screenshots/main-single.png" width="240" alt="Main screen, receiving"><br>Main screen, receiving</td>
<td align="center"><img src="docs/screenshots/spectrum.png" width="240" alt="Spectrum with waterfall"><br>Spectrum with waterfall</td>
<td align="center"><img src="docs/screenshots/satellite-track.png" width="240" alt="Tracking a satellite pass"><br>Tracking a satellite pass</td>
</tr>
</table>

The radio screenshots are the release firmware and apps running in an emulator with made-up demo data
([tools/screenshots.py](tools/screenshots.py)), so they show exactly what the radio draws.

## Check your radio first

This firmware fits only one hardware version. Radios that look the same can have a different chip.

1. Turn the radio off, then hold **8** while turning it on.
2. Read the screen, then turn the radio off without pressing anything else.

| Screen says | What to do |
|---|---|
| `5RHNRF B` (or `5RHNRF-B`), then `V0.07`, then `FACTORY`; or `5RHNRFB-YP07` on one line | Right hardware, carry on. Kestrel is developed on a radio that shows the first form. An owner also reports it working on a UV-5RM Plus without GPS |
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
- **DTMF caller ID:** a code heard on receive (three digits or more) pops up on the main screen.
- **Six colour themes** and four **screen brightness** levels, a UTC clock with your time zone in
  the status bar, a TX time-out bar, per-channel TX lock, a low-battery TX guard and power saving
  while idle.
- **Battery icon** with four bars, steady while you transmit; it fills up in blue while charging.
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

Press **MENU** on the main screen to open the app list, then the app's number: 1–9, 0 for 10, or
two digits for 10–24. Details and keys are in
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
<tr>
<td align="center"><img src="docs/screenshots/freq-copy.png" width="240" alt="Freq copy"><br>Freq copy</td>
<td align="center"><img src="docs/screenshots/fox-hunt.png" width="240" alt="Fox hunt"><br>Fox hunt</td>
<td align="center"><img src="docs/screenshots/repeater-finder.png" width="240" alt="Repeater finder"><br>Repeater finder</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/band-scan.png" width="240" alt="Band scan on PMR446"><br>Band scan on PMR446</td>
<td align="center"><img src="docs/screenshots/activity-log.png" width="240" alt="Activity log"><br>Activity log</td>
<td align="center"><img src="docs/screenshots/messages.png" width="240" alt="Messages"><br>Messages</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/signal-chart.png" width="240" alt="Signal chart"><br>Signal chart</td>
<td align="center"><img src="docs/screenshots/pmr446.png" width="240" alt="PMR446"><br>PMR446</td>
<td align="center"><img src="docs/screenshots/cw-trainer.png" width="240" alt="CW trainer"><br>CW trainer</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/tone-call.png" width="240" alt="Tone call"><br>Tone call</td>
<td align="center"><img src="docs/screenshots/calculator.png" width="240" alt="Calculator"><br>Calculator</td>
<td align="center"><img src="docs/screenshots/radio-calc.png" width="240" alt="Radio calc"><br>Radio calc</td>
</tr>
<tr>
<td align="center"><img src="docs/screenshots/timer.png" width="240" alt="Timer"><br>Timer</td>
<td align="center"><img src="docs/screenshots/radio-guide.png" width="240" alt="Radio guide"><br>Radio guide</td>
<td align="center"><img src="docs/screenshots/snake.png" width="240" alt="Snake"><br>Snake</td>
</tr>
</table>

| Slot | Key | App | What it does |
|---|---|---|---|
| 0 | 1 | Settings | Every setting, grouped: this channel, all channels, audio, display, keys, ANI, system |
| 1 | 2 | Channels | Browse, edit, name, move, sort and delete channels, in zones |
| 2 | 3 | Locator | Maidenhead square, distance, bearing and a compass to another station |
| 3 | 4 | Spectrum | Live spectrum with waterfall, cursor, peak list and listening |
| 4 | 5 | Band sweep | Repeated sweeps over a whole band, with a list of signals found and their tones |
| 5 | 6 | Range check | Two-radio link test: each radio reports how strongly it heard the other |
| 6 | 7 | Satellite | Pass predictions and Doppler-corrected tracking for amateur satellites |
| 7 | 8 | Scanner | Band scanner with built-in and user bands, hit and skip lists |
| 8 | 9 | FM radio | FM broadcast (87.5–108 MHz) with memories, seek and a sleep timer |
| 9 | 0 | Freq copy | Key another radio close by: finds its frequency and tone, MENU saves them to the VFO |
| 10 | 1 1 | Fox hunt | Big signal meter for finding a transmitter, with a rough distance once calibrated |
| 11 | 1 2 | Repeater finder | On a repeater's output, finds its input and the tone it needs |
| 12 | 1 3 | Band scan | Ready-made lists to scan without channels: PMR446, LPD433, marine, airband, 2 m, 70 cm |
| 13 | 1 4 | Activity log | Logs every signal on a range or your channels: time, frequency, strength, length |
| 14 | 1 5 | Messages | Short texts to other radios on the VFO frequency, with delivery receipts |
| 15 | 1 6 | Signal chart | Signal strength on one frequency over time, as a chart |
| 16 | 1 7 | PMR446 | The 16 PMR446 channels on one screen: levels, scan, tones. Receive only |
| 17 | 1 8 | CW trainer | Morse practice through the speaker: copy groups, key your own, or both |
| 18 | 1 9 | Tone call | Sends five-tone selective calls (ZVEI, CCIR) you store yourself |
| 19 | 2 0 | Calculator | + − × ÷, percent and square root, 12 digits |
| 20 | 2 1 | Radio calc | Antenna lengths, watts and dBm, SWR, radio horizon, path loss |
| 21 | 2 2 | Timer | A stopwatch with laps and a countdown, once or repeating |
| 22 | 2 3 | Radio guide | Q codes, spelling alphabet, Morse, signal reports, useful frequencies, this radio's keys |
| 23 | 2 4 | Snake | The game |

**Settings always goes first** (slot 0): you need it to set up the radio, and **MENU**, **1** opens it. The web
flasher installs it there by itself. The other apps can go in any order. There are 32 places, so eight are free for apps
of your own.

## Install

**In your browser:** open the **[web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/)** in Chrome or
Edge on a computer and follow its steps.

**From the command line:** you need Python 3 with pyserial (`pip install pyserial`), a Baofeng programming
cable and a charged battery. In short:

1. Back up the radio.
2. Flash `release/firmware.BF` in flash mode: hold **both side buttons** while turning it on.
3. Install the apps from `release/apps` with the radio on its main screen.

Step-by-step commands: [docs/INSTALL.md](docs/INSTALL.md). Building from source:
[docs/BUILDING.md](docs/BUILDING.md).

## Program it with CHIRP

Kestrel works with [CHIRP](https://chirpmyradio.com): download the channels, edit them and upload them again,
over the same programming cable. CHIRP's built-in UV-5RM entry is for the factory firmware, so load Kestrel's
driver first:

1. Download the driver, **[chirp/kestrel_chirp.py](chirp/kestrel_chirp.py)** (the **Download raw file** button
   on that page).
2. In CHIRP, turn on **Help → Developer Mode** and restart CHIRP. You do this once.
3. Choose **File → Load Module…**, accept the warning and pick the file. Do this each time you start CHIRP.
4. With the radio on its main screen, choose **Radio → Download from radio…**, then **Baofeng** and
   **UV-5RM Kestrel**.
5. Edit the channels, then choose **Radio → Upload to radio…**

It covers names, frequencies, tones, modes, power, the scan list and TX lock. Settings and apps aren't changed.

**[Full CHIRP guide](docs/CHIRP.md):** every step, what the columns mean, and what to try if something doesn't work.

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
- Open-source firmwares for other radios with the same RF chip family: the Messages
  and Range check packet formats, so this radio can talk to them, and the AM AGC values. Facts
  only; the code here is written for this radio.
- [embedded-graphics](https://github.com/embedded-graphics/embedded-graphics) (MIT / Apache-2.0)
  and its X11 misc-fixed fonts (public domain).
- `firmware/at32f421-pac`: peripheral access crate for the AT32F421, Apache-2.0, with its own
  `LICENSE`.

## Buy me a coffee

Kestrel is free and always will be. If it made your radio more fun, you can buy me a coffee. It keeps the
late-night flashing going!

<a href="https://www.paypal.com/myaccount/transfer/homepage/pay"><img src="docs/coffee.svg" width="260" alt="Buy me a coffee"></a>

The button opens PayPal. Send your coffee to `uvb76@icloud.com`. Thank you, and 73!

## License

GPL-3.0, the same as the firmware it's built on. See [LICENSE](LICENSE). Provided as is, with no
warranty.
