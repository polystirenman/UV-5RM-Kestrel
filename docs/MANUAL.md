# Kestrel user manual

For Kestrel v2.0.3 on the Baofeng UV-5RM. This manual covers everything you do on the radio itself:
the main screen, the keys, scanning, every setting and all 24 apps. To install the
firmware, use the [web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/) in your browser, or the Python tools
in [INSTALL.md](INSTALL.md).

Every screenshot is the real firmware drawing its screen in an emulator with made-up demo
channels and signals ([tools/screenshots.py](../tools/screenshots.py)). Your radio shows the same
screens with your own channels.

## Contents

1. [Keys and conventions](#1-keys-and-conventions)
2. [Quick reference](#2-quick-reference)
3. [The main screen](#3-the-main-screen)
4. [Receiving](#4-receiving)
5. [VFO and channels](#5-vfo-and-channels)
6. [Transmitting](#6-transmitting)
7. [Quick settings: tiles and held digits](#7-quick-settings-tiles-and-held-digits)
8. [The # shortcuts](#8-the--shortcuts)
9. [Band selection and custom ranges](#9-band-selection-and-custom-ranges)
10. [Scanning](#10-scanning)
11. [More features](#11-more-features)
12. [Settings](#12-settings)
13. [Apps](#13-apps)
14. [Working with a computer](#14-working-with-a-computer)
15. [Troubleshooting](#15-troubleshooting)
16. [Reference tables](#16-reference-tables)

## 1. Keys and conventions

| Key | In this manual |
|---|---|
| **MENU**, **EXIT** | Confirm / open, and back / cancel |
| **UP**, **DOWN** | The two arrow keys |
| **VM** | The VFO/MR key: switches between VFO and channels |
| **A/B** | Switches the active side |
| **BAND** | Opens the band selection |
| **0**–**9**, **\***, **#** | The keypad |
| **PTT** | The large side key: transmit |
| **Side 1**, **Side 2** | The two small keys next to PTT. With the default settings, Side 2 turns the flashlight on and off, which tells you which one it is |

- **Press** means a short press. **Hold** means keep the key down for about a second.
- A key name in a screenshot's bottom bar (such as `MENU ok`) is a hint for that screen.
- **Hold EXIT** goes straight back to the main screen from the radio's own lists (apps, bands,
  history), and leaves most apps at once.
- Frequencies are typed in **kHz**, without a decimal point: `145500` is 145.500 MHz.

## 2. Quick reference

**Main screen**

| Press | Does | Hold | Does |
|---|---|---|---|
| 0–9 | Type a frequency or channel number | 0 | Squelch level, with a live readout |
| UP / DOWN | Step the frequency, or next / previous channel | 1 | Tuning step |
| VM | VFO ↔ channels | 2 | Transmit power |
| A/B | Switch side A ↔ B | 3 | Battery saver |
| MENU | App list (or confirm a channel number) | 4 | VOX on / off |
| BAND | Band selection | 5 | Wide / narrow |
| \* | Dial DTMF | 6 | Backlight time |
| # | Shortcut, then a digit (see below) | 7 | Dual watch on / off |
| EXIT | Clear a half-typed number | 8 | Mode: FM → AM → USB |
| Side 1 / 2 | Your choice (Settings → Keys) | 9 | Transmit time limit |
| | | MENU | Settings tiles (dual watch off) |
| | | # | Start scanning |
| | | \* | Lock / unlock the keys |

**`#` then:** 1 swap A and B · 2 copy active side to the other · 3 reverse · 4 next colour theme ·
5 scan range from A to B · 6 frequency history · 7 Spectrum · 8 tone search · 9 priority channel ·
0 monitor.

## 3. The main screen

<table>
<tr>
<td align="center"><img src="screenshots/main-single.png" width="320" alt="Main screen"><br>Dual watch off: one card and the settings tiles</td>
<td align="center"><img src="screenshots/main-dual.png" width="320" alt="Dual watch"><br>Dual watch on: cards A and B</td>
</tr>
</table>

### Status bar (top line)

From left to right:

- **What the radio is doing:** `CH` (on a channel), `VFO` (on the VFO), `Scan` or `Edit` (settings
  tiles open). Then the active side, **A** (blue) or **B** (amber).
- **Flags**, when they're on: a padlock (keys locked), `VOX`, `DWR` (dual watch), `PS` (battery
  saver asleep).
- **Band selection:** `ALL`, `RANGE` (a custom range) or the short name of a band
  ([section 9](#9-band-selection-and-custom-ranges)).
- **Clock:** local time, once something has set it (the FM radio's RDS, or Satellite's UTC page).
- **Battery** icon: four bars. While charging, the bars fill up in blue one after another
  ([section 11](#battery-and-power-saving)).

While you transmit, the left end shows the time on air (`00:12`), and in the last ten seconds
before the transmit time limit a countdown (`END 9`).

### Watch cards

Each side, A and B, has a card. The active one has a bright border; a card that is receiving turns
green.

- **Header:** the side's badge (A or B), then the channel number and band (`001 · 2m`) or
  `VFO · 70cm`. A padlock here means the channel can't transmit (TX lock, or no transmit
  frequency); a mark after it means it is the priority channel. On the right: `idle`, `RX`, the
  signal strength (`S7`, `S9+5`), `scan up` / `scan dn`, or how long ago something was last heard
  (`3m ago`).
- **Middle:** the channel name (big) or the frequency (tall digits, right-aligned). Settings →
  Display → Channels picks name, frequency, or name with the frequency small on the left.
- **Chips:** mode (`FM`, `AM`, `USB`), width (`WIDE`, `NAR`, or `N6.25` for 6.25 kHz narrow),
  power (`LOW`, `MID`, `HIGH`), tones and offset:

  | Chip | Means |
  |---|---|
  | `T88.5` | Sends an 88.5 Hz tone, receives without one |
  | `TS88.5` | Same tone both ways (tone squelch) |
  | `R88.5` | Receives only with the tone, sends none |
  | `D023N` | DCS code 023, normal polarity |
  | `Cross` | Different tones or codes each way |
  | `-600k`, `+5M` | Repeater shift and offset |
  | `Rev` | Reverse is on: TX and RX frequencies swapped |

### Settings tiles and the S-meter

With dual watch off, side B's place shows six **tiles**: Mode, BW (width), Power, Step, Squelch
and TX lock, each with its current value. Hold **MENU** to change them
([section 7](#7-quick-settings-tiles-and-held-digits)).

The bottom line is the **S-meter**: the signal in dBm and S-units (`-88dBm +5` means S9 + 5 dB),
and bars from S1 to S9 + 20 dB. The reading is corrected per band. When nothing is being received
it shows `Last` and the last signal heard, or `--`. With dual watch on it shows which side the
reading belongs to (`B -102dBm S7`).

While the speaker is on, the meter moves in calmer steps, because every redraw of the screen can be heard
faintly in the audio: changes of up to 4 dB are left out, larger ones show about twice a second, and a
jump of more than 12 dB shows at once.

### Messages

Changes made with a key show a one-line message for three seconds at the bottom, such as
`Step 10k`, `Power LOW` or `Locked`. The value shown is what is set now.

<img src="screenshots/toast.png" width="240" alt="A message at the bottom of the screen">

## 4. Receiving

- **Volume** is the knob on top.
- **Squelch** keeps the speaker quiet until a signal is strong enough. Levels run from 0 (always
  open) to 9. Hold **0** to see the level with a live readout and change it with UP / DOWN
  ([section 7](#7-quick-settings-tiles-and-held-digits)).
- **Monitor** opens the squelch so you hear everything: `#` `0`, or a side key set to Monitor.
  Again turns it off.
- **Tones:** a channel with a receive tone (CTCSS) or code (DCS) stays quiet unless the signal
  carries that tone.
- **Tone search:** `#` `8` while a signal is coming in, for example a repeater talking. The radio
  listens for its tone or DCS code for up to 4 seconds and, when it hears one, makes it the active
  side's tone both ways (`Tone TS88.5`; saved to the channel or the VFO). `Tone not found` means it
  heard none and changed nothing. Any key stops the search.

  <img src="screenshots/tone-search.png" width="240" alt="Tone search found 88.5 Hz">
- **Squelch tail removal (STE):** the burst of noise at the end of a transmission is muted. It works
  with radios that send a tail tone; set it in Settings → Audio → STE.
- **FM, AM and USB** are chosen per channel (hold **8**, or the Mode tile). AM uses the RF chip's
  AM demodulator, set up for airband. The VFO switches to AM by itself between 108 and 137 MHz.
- **Narrow** is 12.5 kHz, or 6.25 kHz if you set Settings → All channels → Narrow to 6.25k. It
  applies to receive and transmit. (Up to v1.1.6 a channel showed `NAR` but was wide on the air.)
  A station that sounds distorted on a narrow channel is probably wide: hold **5**.

## 5. VFO and channels

Each side is either on its **VFO** (you tune any frequency) or on a **channel** (a stored memory).
**VM** switches between them. The radio holds up to 1000 channels; the side remembers its own
channel and VFO.

### Typing a frequency (VFO)

Type six digits in kHz. The frequency is set when the sixth digit goes in:

| Type | Frequency |
|---|---|
| `145500` | 145.500 MHz |
| `446006` | 446.006 MHz (then UP / DOWN for 446.00625 with a 6.25 kHz step) |
| `027185` | 27.185 MHz |

While you type, the card shows the digits so far (`145.2--`). **EXIT** clears them.

<table>
<tr>
<td align="center"><img src="screenshots/freq-entry.png" width="240" alt="Typing a frequency"><br>Typing 145.2…</td>
<td align="center"><img src="screenshots/vfo.png" width="240" alt="VFO receiving"><br>VFO on 145.600, receiving</td>
</tr>
</table>

### Choosing a channel

Type the channel number: three digits pick it at once (`012`), or one or two digits and then
**MENU** (`12` MENU). Numbers count from 1. Empty channels, and channels outside the current band
selection, are skipped.

### UP and DOWN

On the VFO, UP / DOWN move by the tuning step; hold to keep going. On a channel they go to the next
or previous programmed channel in the band selection.

The **tuning step** is one of 2.5, 5, 6.25, 8.33, 10, 12.5, 20, 25, 50 and 100 kHz (hold **1**, or
the Step tile). 8.33 kHz follows the airband channel grid. Each side has its own step. The radio
keeps the steps when it's turned off (up to v1.1.1 they went back to 10 kHz).

### Two sides: A and B

**A/B** makes the other side active. With **dual watch** on (hold **7**), the radio listens to both
sides in turn and stops on the one that has a signal, then stays there about 2 seconds after the
signal ends (and after you transmit) so you hear the reply; card B appears in place of the tiles. The
`DWR` flag shows in the status bar. `#` `1` swaps the two sides, `#` `2` copies the active side
onto the other.

## 6. Transmitting

Hold **PTT** to transmit on the active side. The status bar counts the time on air.

The radio refuses to transmit, and says why, when:

| Message or sign | Why | Change it in |
|---|---|---|
| `TX prohibited` | Transmit is switched off for everything | Settings → All channels → No TX |
| `TX prohibited` | The frequency is outside your band lock | Settings → System → Band lock |
| `TX prohibited` | The frequency is in the airband (108 to 137 MHz), or the mode is not FM | Never in the airband; otherwise hold **8** |
| `TX prohibited` | This channel is TX locked (padlock in its header) | Hold MENU → TX lock tile, or Channels app |
| `Battery low no TX` | The battery is too flat to transmit | Charge it |
| (nothing happens) | Busy lock is on and the channel is busy | Settings → This channel → Busy lock |

- **Power:** LOW, MID or HIGH, per channel (hold **2**, or the Power tile).
- **Transmit time limit:** after the set time (15 s steps up to 3 minutes, or off) the radio stops
  transmitting, shows `TX timeout release PTT` and beeps. The last ten seconds count down in the
  status bar. Set it with hold **9**.
- **Repeaters:** the shift (+ or −) and offset come from the channel. `#` `3` (reverse) swaps the
  transmit and receive frequencies, to listen to the repeater's input.
- **Tone burst:** a side key set to **TX tone** transmits a tone while held (1750 Hz by default),
  for repeaters that need one to open. Settings → Audio → Tone burst picks 1000, 1450, 1750 or
  2100 Hz.
- **VOX** transmits when you speak, without PTT (hold **4**). Sensitivity and hang time are in
  Settings → Audio.
- **Roger beep:** a short sound when you release PTT (Settings → Audio → Roger).
- **Microphone gain:** Settings → All channels → Mic gain. Too high a gain makes your signal wider
  than it should be; leave it at Default unless you have a reason.

You alone are responsible for what you transmit. Transmit only where you are licensed to.

## 7. Quick settings: tiles and held digits

### Settings tiles (hold MENU)

With dual watch off, hold **MENU**. The status bar says `Edit` and the first tile is picked.

- **UP / DOWN** change the picked tile.
- **MENU** picks the next tile; **1**–**6** jump to one (the number is in each tile's corner).
- **EXIT** finishes. Any other key finishes and does its own job.

| Tile | Values |
|---|---|
| 1 Mode | FM, AM, USB |
| 2 BW | Wide, narrow |
| 3 Power | LOW, MID, HIGH |
| 4 Step | 2.5 … 100 kHz |
| 5 Squelch | 0–9 |
| 6 TX lock | Off, on (this channel won't transmit) |

<img src="screenshots/tiles.png" width="240" alt="Settings tiles">

On a channel, Mode, BW, Power and TX lock are saved with that channel.

### Held digits

Hold a digit to change one setting. The keys' blue labels show what each one does.

| Hold | Setting | How |
|---|---|---|
| 0 | Squelch | Shows the level and a live readout; UP / DOWN change it |
| 1 | Tuning step | Shows it; UP / DOWN change it |
| 2 | Power | Changes at once: HIGH → LOW → MID |
| 3 | Battery saver | Shows it (off, 1–4); UP / DOWN change it |
| 4 | VOX | On / off at once |
| 5 | Wide / narrow | Changes at once |
| 6 | Backlight time | Shows it (always, 5, 10, 15, 20 s); UP / DOWN change it |
| 7 | Dual watch | On / off at once |
| 8 | Mode | Changes at once: FM → AM → USB |
| 9 | Transmit time limit | Shows it (off, 15 s … 3 min); UP / DOWN change it |

For the levels, the message stays while you press UP / DOWN; **MENU** or **EXIT** finishes early.

### The squelch readout (hold 0)

<img src="screenshots/squelch.png" width="240" alt="Squelch readout">

The line reads, for example, `SQ3 -78 FLR-128 >-116 N70/43`: squelch level 3, the signal now at
−78 dBm, the noise floor at −128 dBm, the squelch opening above −116 dBm, and the noise reading
against its limit. Use it to pick the lowest level that stays quiet with no signal.

## 8. The # shortcuts

Press **#**: a map of the shortcuts shows at the bottom until the next key. Then press a digit:

<img src="screenshots/shortcuts.png" width="240" alt="Shortcut map">

| `#` then | Does |
|---|---|
| 1 | Swap A and B |
| 2 | Copy the active side onto the other side |
| 3 | Reverse: swap this side's TX and RX frequencies (again to undo) |
| 4 | Next colour theme: normal, red, blue, green, amber, mono |
| 5 | Set the scan range from the A frequency to the B frequency |
| 6 | Frequency history |
| 7 | Open Spectrum (on the `#` `5` range if one is set) |
| 8 | Tone search: find the tone of the signal being received and set it ([section 4](#4-receiving)) |
| 9 | Make this channel the priority channel (again to clear it) |
| 0 | Monitor on / off |

## 9. Band selection and custom ranges

**BAND** opens the band list. What you pick decides which channels UP / DOWN and scanning use,
and which range the VFO scans.

<table>
<tr>
<td align="center"><img src="screenshots/band-menu.png" width="240" alt="Band list"><br>The band list</td>
<td align="center"><img src="screenshots/range-input.png" width="240" alt="Custom range"><br>Typing a custom range</td>
</tr>
</table>

| Row | Means |
|---|---|
| All | Every channel |
| Your bands | Named groups of channels, if any were programmed (the release tools don't make them) |
| Custom | A frequency range you type, for the VFO and scanning |
| 2m, 70cm, PMR446, Airband, Marine, CB 27 | Ready-made ranges, each with a suitable step |

- **UP / DOWN** and **MENU** pick a row; a row's number picks it straight away.
- **Hold MENU** picks the row and starts scanning it.
- **EXIT** or **BAND** closes the list.

The status bar shows the choice: `ALL`, `RANGE`, or the band's short name.

### Custom range

Pick **Custom** (or a ready-made range). Type the start in kHz and press **MENU**, then the stop
and **MENU**: the radio switches the active side to its VFO and scans the range. **UP / DOWN**
change the step; the screen shows the span and the number of steps. **Hold MENU** keeps the range
without scanning. **EXIT** clears what you typed, or leaves.

Quicker: tune A to one end and B to the other, then `#` `5`. `#` `7` opens Spectrum on that range.

## 10. Scanning

**Hold #** to scan (or a side key set to Scan). The status bar says `Scan`.

<img src="screenshots/scan.png" width="240" alt="Scanning, stopped on a signal">

- **On a channel**, the scan goes through the channels in the band selection that have **Scan**
  switched on (Settings → This channel → Scan this one, or the Channels app).
- **On the VFO**, it steps through the custom range, or through the whole tuning range if none is
  set (jumping 560–740 MHz, which the radio can't receive). It only looks at your tuning steps, so
  pick a step that lands on the frequencies you expect.

It checks about ten channels or steps a second.

When it finds a signal it stops, if the audio opens within a second (a signal without the
channel's tone is passed by). What happens next is **Settings → All channels → Scan mode**:

| Setting | On a signal |
|---|---|
| Time | Stays 5 seconds, then moves on |
| Carr | Stays while the signal is there, and 5 seconds after it ends |
| Stop | Stops scanning after a second, on that signal |

While scanning:

- **UP / DOWN** set the direction and move on at once.
- **Side 1** skips this channel until the scan ends (on the VFO, just moves on).
- **Side 2** takes this channel out of the scan list for good (`Scan list Off`); turn its Scan
  setting back on to return it.
- **BAND** stops and opens the band list.
- **EXIT** or **hold #** stops.

**Priority channel:** with one set (`#` `9` on a channel), the scan checks it every ten channels
(about once a second) and goes there when it's active.

For scanning whole bands with hit lists, see the [Scanner](#scanner), [Band sweep](#band-sweep) and
[Spectrum](#spectrum) apps.

## 11. More features

### Frequency history (`#` `6`)

<img src="screenshots/history.png" width="240" alt="Frequency history">

The last ten VFO frequencies where the squelch opened, newest first. **UP / DOWN** pick,
**MENU** tunes the active side's VFO there, **EXIT** goes back. The list is kept until power-off.

### DTMF (`*`)

Press **\*** and type up to 16 digits to send; they show in the active card, in place of the
frequency. Keys other than digits give the other DTMF symbols:
**MENU** A, **UP** B, **DOWN** C, **EXIT** D, **\*** \*, **#** #. Press **PTT**: the digits are
sent at the start of the transmission. **Hold EXIT** cancels.

Exactly three digits are sent as an **ANI call** to that number instead.

**Caller ID:** a DTMF code heard while you listen on the main screen (another radio sending its
ID, for example) pops up at the bottom of the screen. It takes at least three digits, each less than
half a second after the last, so that voices aren't mistaken for a code.

<img src="screenshots/dtmf.png" width="240" alt="DTMF digits">

### Key lock

**Hold \*** locks the keypad (padlock in the status bar); hold it again to unlock. The side keys
and PTT still work, but a side key set to Scan or Scanner does nothing while the keys are locked.
Settings → Display → Auto lock locks the keys by itself after 5, 10 or
15 seconds without a key press.

### Colour themes

`#` `4` cycles through six themes: normal colour, red (for night use), blue, green, amber and
mono. Also Settings → Display → Theme. The theme is kept after power-off.

<img src="screenshots/theme.png" width="240" alt="Amber theme">

### Clock and time zone

The status bar shows local time once the clock is set. Two things set it: the FM radio app,
from a station's RDS clock (it also sets the time zone), and the Satellite app's UTC page. Set
the time zone in Settings → Display → Time zone (UTC−12 to UTC+14, in half hours). The radio has
no clock battery: the clock starts unset at every power-on.

### Battery and power saving

- The battery icon shows the charge in four bars, at about 12, 30, 47 and 65 % (of a 2-cell
  pack: about 6.6, 7.1, 7.4 and 7.7 V). No bars means it's nearly flat. The reading pauses while
  you transmit and for ten seconds after, so the bars don't drop on every over.
- **Charging:** the radio has no charger signal, so it watches for the small voltage step of
  the charger going in. About two seconds later the bars fill up in blue one after another, until the
  charger comes out or the charge ends. It can't tell when the charger was already in at power-on,
  or went in during the first ten seconds after power-on, the first minute after a transmission,
  or while a station plays, the flashlight is on or an app is open.
- If the icon reads wrong, Settings → System → Batt cal: measure the battery with a meter and type
  the voltage.
- **Battery saver** (hold **3**, levels 1–4) lets the receiver sleep in short spells when nothing
  is heard for a while; `PS` shows in the status bar. Higher levels sleep longer and may miss the
  start of a call. With VOX on the radio stays awake, since it has to listen for your voice, so the
  battery runs down faster.
- **Backlight** (hold **6**): always on, or off after 5–20 seconds without a key.

### Flashlight

A side key set to **Light** (Side 2 by default) turns the flashlight on and off.

## 12. Settings

The **Settings** app (slot 0) holds every setting, in seven groups. Open it from the app list
(**MENU**, then **1**).

<img src="screenshots/settings-groups.png" width="240" alt="Settings groups">

**Moving around:** UP / DOWN and **MENU** open a group, or press its number. In a group, the bottom
line explains the picked item.

**Changing a setting:** press the item's number, or move to it and press **MENU**. Change the value
with **UP / DOWN** (or type it, for numbers), then **MENU** saves it, **EXIT** puts it back. While
changing a level, **0** sets its lowest value. **EXIT** goes back to the groups, and from the
groups leaves the app.

### This channel

<img src="screenshots/settings-channel.png" width="240" alt="This channel">

Saved with the channel the active side is on (or with its VFO).

| Item | Values | Notes |
|---|---|---|
| W/N | Wide, Narrow | Channel width |
| Power | HIGH, MID, LOW | |
| RX tone | OFF, CTCSS tones, DCS codes | Receive only signals with this tone |
| TX tone | OFF, CTCSS tones, DCS codes | Send this tone |
| Shift | 0, +, − | Repeater shift direction |
| Offset | MHz, typed (`0.6000`) | Repeater offset |
| Scramble | OFF, 1–8 | Voice scrambler; both radios need the same setting |
| Busy lock | ON, OFF | No transmit while the channel is busy |
| Scan | ON, OFF | Include this channel in scans (N/A on the VFO) |

### All channels

<img src="screenshots/settings.png" width="240" alt="All channels">

| Item | Values | Notes |
|---|---|---|
| SQL | 0–9 | Squelch; 0 = always open |
| Mic gain | Default, 0–127 | Keep Default unless you need it |
| Step | 2.5 … 100 kHz | VFO tuning step |
| TOT | 0 (off), 1–12 | Transmit time limit, in 15 s units (12 = 3 min) |
| TDR | ON, OFF | Dual watch |
| Save | OFF, 1–4 | Battery saver |
| No TX | ON, OFF | ON = never transmit |
| Scan mode | Time, Carr, Stop | What a scan does on a signal ([section 10](#10-scanning)) |
| RIT | −1270 … +1270 Hz | Receive fine tune in USB, 10 Hz steps |
| Narrow | 12.5k, 6.25k | What "narrow" means |

### Audio

<img src="screenshots/settings-audio.png" width="240" alt="Audio">

| Item | Values | Notes |
|---|---|---|
| Beep | ON, OFF | Key beeps |
| VOX | ON, OFF | Transmit by voice |
| VOX level | 1–9 | Sensitivity |
| VOX delay | 0.5–2.0 s | How long VOX keeps transmitting after you stop |
| Tone burst | 1000, 1450, 1750, 2100 Hz | Sent by a side key set to TX tone |
| STE | ON, OFF | Remove the squelch tail |
| Rpt tail | OFF, 100–1000 ms | Remove a repeater's tail |
| Roger | OFF, Roger, MDC1200, Coin, Morse K, Chirp | Sound when you release PTT |

### Display

<img src="screenshots/settings-display.png" width="240" alt="Display">

| Item | Values | Notes |
|---|---|---|
| Backlight | Always, 5S, 10S, 15S, 20S | Time before the backlight goes off, or always on |
| Auto lock | OFF, 5S, 10S, 15S | Lock the keys after this long without a key |
| Theme | Normal, RED, Blue, Green, Amber, Mono | Same as `#` `4` |
| Brightness | 100%, 50%, 25%, 10% | Screen backlight level |
| Time zone | UTC−12 … UTC+14 | Local time = UTC + this |
| Channels | Freq, Name, Name+freq | What a channel card shows |

### Keys

<img src="screenshots/settings-keys.png" width="240" alt="Keys">

What the side keys do for a press and for a hold, and BAND for a hold (a press of BAND always
opens the band list):

| Item | Default |
|---|---|
| S1 short / S1 long | Scanner / None |
| S2 short / S2 long | Light / None |
| Band long | None |

The functions:

| Function | Does |
|---|---|
| None | Nothing |
| Wide/narrow | Switch the width |
| Monitor | Open the squelch (again to close) |
| Mode | FM → AM → USB |
| TX tone | Transmit the tone burst while held |
| Scanner | Open the Scanner app, wherever it is in the app list (up to v1.1.2 it was called Text, and opened the 8th app) |
| Scan | Start scanning |
| Power | HIGH → LOW → MID |
| Light | Flashlight on / off |
| Reverse | Swap TX and RX frequencies |

### ANI

<img src="screenshots/settings-ani.png" width="240" alt="ANI">

| Item | Values | Notes |
|---|---|---|
| ANI TX | ON, OFF | Send your DTMF ID (ANI) when you transmit |
| Call | none, contact number | Which stored contact your ANI calls |

### System

<img src="screenshots/settings-system.png" width="240" alt="System">

| Item | Values | Notes |
|---|---|---|
| Band lock | CE ham, FCC ham, GB ham, 400-430, 400-438, PMR446, GMRS/FRS, CA ham, All lock, Unlock | Where you may transmit ([table](#band-lock-plans)) |
| Lat | `51.4779N`, typed | Your latitude, for Satellite and Locator. UP / DOWN switch N / S |
| Lon | `000.0000E`, typed | Your longitude. UP / DOWN switch E / W |
| Batt cal | `8.12V`, typed | The battery voltage you measured, to correct the battery reading |
| Version | | Firmware name (UP / DOWN shows the other name) |
| Chip ID | `0x4829` | The RF chip; this firmware needs 4829 |
| Reset | | MENU, then MENU again: erases all settings, the VFOs and the FM memories. Keeps the channels |

Latitude and longitude are typed as degrees with four decimals: `5147790` is 51.4779°. Use your
own position; a few kilometres off makes no difference to satellite passes.

## 13. Apps

Press **MENU** on the main screen for the app list. **UP / DOWN** and **MENU**, or the app's
number, open one: **1–9**, **0** for 10, or two digits for 10 and up (press the second digit
within half a second; a **1** or **2** on its own opens that app after that). **EXIT** goes back, from inside an app too; apps show their keys on the bottom
line. Apps that keep settings save them between uses.

<img src="screenshots/app-list.png" width="240" alt="App list">

| # | App | For |
|---|---|---|
| 1 | [Settings](#12-settings) | Every setting |
| 2 | [Channels](#channels) | Browsing and editing channels |
| 3 | [Locator](#locator) | Distance and bearing to another station |
| 4 | [Spectrum](#spectrum) | A live spectrum and waterfall |
| 5 | [Band sweep](#band-sweep) | Finding signals across a whole band |
| 6 | [Range check](#range-check) | Testing a link between two radios |
| 7 | [Satellite](#satellite) | Pass predictions and tracking |
| 8 | [Scanner](#scanner) | Band scanning with hit lists |
| 9 | [FM radio](#fm-radio) | FM broadcast |
| 10 | [Freq copy](#freq-copy) | Copying another radio's frequency and tone |
| 11 | [Fox hunt](#fox-hunt) | Finding a hidden transmitter |
| 12 | [Repeater finder](#repeater-finder) | A repeater's input and tone |
| 13 | [Band scan](#band-scan) | Scanning PMR446, marine, airband and more without channels |
| 14 | [Activity log](#activity-log) | Recording every signal heard |
| 15 | [Messages](#messages-app) | Short texts between radios |
| 16 | [Signal chart](#signal-chart) | One frequency's signal over time |
| 17 | [PMR446](#pmr446) | Listening on the 16 PMR446 channels |
| 18 | [CW trainer](#cw-trainer) | Morse practice |
| 19 | [Tone call](#tone-call) | Five-tone selective calls |
| 20 | [Calculator](#calculator) | Everyday sums |
| 21 | [Radio calc](#radio-calc) | Antennas, power, SWR, range |
| 22 | [Timer](#timer) | Stopwatch and countdown |
| 23 | [Radio guide](#radio-guide) | Q codes, Morse, frequencies and more |
| 24 | [Snake](#snake) | A game |

The number in the list is one more than the app's install slot (Settings is slot 0). Apps work in any slot
and keep their data when moved. **Settings** belongs first in the list (slot 0), so **MENU**, **1** always
opens it. The web flasher puts it there by itself. The radio has room for 32 apps; the list ends at the last one
installed.

### Channels

<table>
<tr>
<td align="center"><img src="screenshots/channels.png" width="240" alt="Channel list"><br>The list</td>
<td align="center"><img src="screenshots/channel-edit.png" width="240" alt="Editing a channel"><br>Editing a channel</td>
</tr>
</table>

**The list** shows your channels by name.

- **UP / DOWN** pick, **MENU** edits the picked channel. **+ New** at the end of the list starts a
  new channel in the first free memory, on the frequency the radio is on.
- **2** / **8** move the picked channel up / down the list.
- **Hold MENU** makes a copy of it in the first free memory.
- **Zones:** channels are grouped by the letters their names start with, so `PMR 1` and `PMR 2` are
  zone PMR. **#** shows the next zone, **\*** all channels again. **Hold 5** in a zone sorts it by
  frequency.
- **EXIT** leaves.

**Editing** a channel (its number at the top, as on the main screen): **UP / DOWN** pick a field, **MENU** changes it, **UP / DOWN** set the value,
**MENU** keeps it, **EXIT** undoes it.

| Field | Notes |
|---|---|
| Freq | Typed in MHz digits (MENU ends, EXIT deletes a digit) |
| Shift, Offset | Repeater shift and offset. Shift **RX only** makes the channel receive only: it has no transmit frequency |
| RX tone, TX tone | CTCSS / DCS; **0** sets OFF |
| Power, W/N | |
| Scan | In the scan list or not |
| BCL | Busy lock |
| TX lock | This channel never transmits |
| Call | ANI contact |
| Name | Up to 12 characters, typed with multi-tap: **2** = A B C a b c 2, … **9** = W X Y Z w x y z 9, **1** = , . ? 1, **0** = space. UP / DOWN move the cursor, EXIT deletes |
| Save | **MENU** writes the channel |
| DEL | **MENU**, then MENU again, deletes it |

Leaving the editor without Save keeps the channel as it was.

### Locator

<table>
<tr>
<td align="center"><img src="screenshots/locator.png" width="240" alt="Locator"><br>Distance, bearing and compass</td>
<td align="center"><img src="screenshots/locator-edit.png" width="240" alt="Locator editor"><br>Setting the other station</td>
</tr>
</table>

Shows the other station (**TO**) and you (**MY**), each as a Maidenhead grid square and as latitude /
longitude, the distance between you, the bearing to it (and the back bearing) and a compass needle.
North is up on the screen: the radio has no compass sensor, so turn it until N points north.

- **#** picks TO or MY, **MENU** edits it, **EXIT** leaves.
- **In the editor**, **#** switches between grid square and latitude / longitude:
  - Grid: letters by multi-tap on **2**–**9**, **1** to the next place, digits where the square has
    digits, **UP / DOWN** change the character under the cursor.
  - Lat / lon: type the digits; **UP / DOWN** switch N / S or E / W.
  - **\*** deletes, **hold \*** clears, **MENU** saves, **EXIT** cancels.

MY follows your position in Settings until you set it here; clear it to follow Settings again.

### Spectrum

<table>
<tr>
<td align="center"><img src="screenshots/spectrum.png" width="240" alt="Spectrum"><br>The sweep and waterfall</td>
<td align="center"><img src="screenshots/spectrum-setup.png" width="240" alt="Spectrum setup"><br>Setup (MENU)</td>
<td align="center"><img src="screenshots/spectrum-peaks.png" width="240" alt="Peak list"><br>Peaks (7)</td>
</tr>
</table>

A live view of a range of frequencies: the strongest signal's frequency, level and S-units on top,
bars for every step with a dBm scale, a green squelch line, and a waterfall below that keeps the
recent history (red and yellow are strong). While you listen to a signal, only its level and its bar are
redrawn, at most twice a second and not for changes of up to 4 dB, to keep the audio clean.

| Key | Does |
|---|---|
| UP / DOWN | Move the squelch line (or the cursor, while it shows) |
| Hold 7 | Put the squelch line 6 dB above the noise |
| 4 / 6 | Show and move the cursor; past an edge, the range slides |
| 2 / 8 | Zoom in / out around the cursor |
| 5 | Tune the VFO to the cursor (or the strongest signal) and leave |
| Hold 5 | Listen to the cursor until the next key |
| \* | Listening: a signal over the squelch line stops the sweep and plays |
| 1 | Peak hold |
| 3 | Auto scale |
| 9 | Averaging |
| 0 | Grid |
| # | Waterfall on / off |
| Side 1 | Hide the strongest step (a "birdie" made inside the radio) |
| MENU | Setup |
| 7 | Peak list |
| EXIT | Hide the cursor, then leave |

**Setup** (MENU): Start and Stop (type kHz), Step, Mode, BW, SQL, then *Clear hidden* (show
hidden steps again), *Around VFO*, *Mode range* (the main screen's custom range), *A to B*, and the
ready-made ranges 2m, 70cm, PMR446, Airband, Marine, CB 27 and FM broadcast. On a value row,
**MENU** or **#** is the next value and **\*** the one before; on a range row MENU sweeps it.
**EXIT** goes back to the sweep.

**Peaks** (7): the strongest signals of the last sweep, strongest first. **UP / DOWN** pick,
**\*** listens (moving the pick retunes), **MENU** or **5** tunes the VFO there and leaves, **#**
saves it to the first free channel, **Side 1** hides it, **1** sorts by frequency (again: by
strength), **EXIT** back to the sweep.

**Which range:** when a custom range is on (BAND → Custom, or `#` `5` on the main screen), Spectrum
sweeps it. Otherwise it sweeps what it swept last time; the first time, a range around the
frequency the radio is on. `#` `7` on the main screen opens Spectrum straight away.

### Band sweep

<table>
<tr>
<td align="center"><img src="screenshots/bandsweep.png" width="240" alt="Band sweep"><br>The sweep</td>
<td align="center"><img src="screenshots/bandsweep-setup.png" width="240" alt="Band sweep setup"><br>Setup (5)</td>
<td align="center"><img src="screenshots/bandsweep-hits.png" width="240" alt="Hit list"><br>All hits (7)</td>
</tr>
</table>

Sweeps a whole band again and again, far wider than Spectrum, and keeps a list of every signal it
finds: its frequency, strength, how many passes heard it, and its CTCSS / DCS tone once you have
listened to it. Bands: VHF (136–174 MHz), UHF (400–520), AIR, 2M, 70cm, Marine, WX, PMR446,
LPD433, FRS, 220 (200–260), 350 (300–390), or a range you type (Custom).

| Key | Does |
|---|---|
| UP / DOWN | Pick a hit |
| MENU | Listen to it (its tone is detected and shown) |
| Hold MENU | Tune the VFO there, with its tone, and leave |
| \* / # | Trigger line up / down |
| A/B | Next band |
| 9 | Auto listen: a new signal plays until quiet for the hang time, then the sweep goes on |
| Side 1 | Ignore the picked signal from now on |
| Hold \* | Save the picked hit to a channel |
| 5 | Setup |
| 7 | All hits |
| EXIT | Leave |

While listening: **UP / DOWN** squelch, **Side 1** ignores that signal, **MENU** or **EXIT** back to
the sweep.

**Setup** (5): Band, Start, Stop, A to B, Step, Dwell, Trigger, Listen as, Squelch, Auto listen,
Auto hang, Clear ignored. **MENU** or **#** next value, **\*** the one before, digits for Start /
Stop.

**All hits** (7): **MENU** listens, **hold MENU** tunes the VFO there and leaves, **\*** saves the
picked hit to a channel, **#** saves every hit, **1** sorts by strength or frequency, **Side 1**
drops it and ignores its frequency. Saved channels are named `BS` and the frequency (zone BS in the
Channels app), TX locked, low power, with the tone that was heard.

### Range check

<table>
<tr>
<td align="center"><img src="screenshots/rangecheck.png" width="240" alt="Range check"><br>Main page</td>
<td align="center"><img src="screenshots/rangecheck-stats.png" width="240" alt="Statistics"><br>Statistics</td>
<td align="center"><img src="screenshots/rangecheck-setup.png" width="240" alt="Setup"><br>Setup</td>
</tr>
</table>

Tests the link between **two radios running Range check** on the same VFO frequency. **MENU** sends
a short data burst (a ping); the other radio measures how strongly it heard it and answers with
that reading, its noise floor, battery and callsign. You see both directions: **Up** (how the
other radio heard you) and **Down** (how you heard it).

| Key | Does |
|---|---|
| MENU | Ping |
| UP / DOWN | Pages: main, graph, statistics, setup |
| \* | Auto ping: off, every 1, 3, 5 or 10 s |
| 1 | The tone's pitch follows the signal |
| 2 | Silent reply |
| 3 | Mute |
| 5 | TX power: as the VFO, low, mid, high |
| 0 | Clear |
| EXIT | Leave |

The frequency, shift, power and tone come from the VFO when the app starts. Pings and replies are
transmissions: use the app only where you may transmit data.

### Satellite

<table>
<tr>
<td align="center"><img src="screenshots/satellite-utc.png" width="240" alt="Set UTC"><br>Set UTC</td>
<td align="center"><img src="screenshots/satellite.png" width="240" alt="Passes"><br>Upcoming passes</td>
<td align="center"><img src="screenshots/satellite-track.png" width="240" alt="Tracking"><br>Tracking a pass</td>
</tr>
</table>

Predicts passes of the amateur satellites stored on the radio and tracks one with Doppler
correction.

**Before the first use:** set your position (Settings → System → Lat and Lon). Load fresh orbital
data from a computer every week or two ([INSTALL.md](INSTALL.md#satellites)); the list warns
`TLE 12d old` when it is getting stale.

**Set UTC:** if the clock isn't set, the app asks for the **UTC** date and time (not local time).
Type the date as `DDMMYY` and the time as `HHMMSS`; UP / DOWN switch between the two, **EXIT**
deletes a digit, **MENU** sets the clock. **\*** on the pass list opens this page again.

**Pass list:** the next passes in the coming 24 hours, soonest first: satellite, date and start
time, and the highest elevation (`EL21` = 21°). A pass in progress says `Up now`. **UP /
DOWN** pick, **MENU** tracks it, **EXIT** leaves. Messages: `Set position: Settings`,
`No pass in 24h`, `Orbit decayed`.

**Tracking:** the satellite, receive frequency with its Doppler correction (`DOP +7860`),
azimuth and elevation, a sky map, a countdown to the pass (`T-2:24:16`) or the time since it
began (`T+0:18`), the uplink frequency (or `RX only`) and a signal meter.

On the **sky map**, north is up, the outer ring is the horizon and the centre is straight overhead; the
inner rings are 30° and 60° up. The pass runs from the green dot (rise) to the red dot (set), the
part already flown dimmed, and the yellow dot is the satellite.

| Key | Does |
|---|---|
| UP / DOWN | Squelch (below 0: open) |
| MENU | Receiver gains: LNAs, LNA, PGA, IF, in turn (UP / DOWN change, EXIT closes) |
| BAND | Wide / narrow |
| PTT | Transmit on the corrected uplink (not on receive-only satellites) |
| EXIT | Leave |

### Scanner

<table>
<tr>
<td align="center"><img src="screenshots/scanner.png" width="240" alt="Scanner"><br>Stopped on a hit</td>
<td align="center"><img src="screenshots/scanner-setup.png" width="240" alt="Scanner setup"><br>Setup</td>
<td align="center"><img src="screenshots/scanner-hits.png" width="240" alt="Scanner hits"><br>Hits</td>
</tr>
</table>

Scans a band step by step, quickly: a quiet step is skipped after a short look, a step near the
squelch gets a longer look before it counts as a hit. On a hit the audio opens and the tone
(CTCSS / DCS) is shown.

| Key | Does |
|---|---|
| MENU | Start / pause. Paused, UP / DOWN step by hand |
| UP / DOWN | Scan direction |
| 1 / 4 | Next / previous band |
| 2 / 8 | Squelch |
| 6 | Monitor |
| \* | Skip this frequency from now on |
| Hold 5 | Save the frequency to the first free channel |
| # | Tune the VFO there and leave |
| 0 / 7 | Setup / hits |
| EXIT | Leave |

**Bands:** 2m ham, 2m repeater outputs, 2m satellite, 70cm ham, 70cm repeater outputs, 70cm
satellite, PMR 446, LPD 433, airband (25 kHz and 8.33 kHz), airband VFR, military air, marine,
weather satellites at 137 MHz, VHF and UHF business and work bands, UHF government, 470–560 MHz,
Freenet, radiosondes at 400 MHz, satcom, VHF low, 4m, 6m FM, 10m FM, CB, the main screen's custom
range, and four bands of your own.

**Setup:** Band, Step, Mode, BW, Squelch, Resume, Hang time, then **My 1**–**My 4**: type the
start and stop in kHz (12 digits; MENU ends early) and MENU scans it. On a value row **MENU** or
**#** is the next value, **\*** the one before. **EXIT** back to the scan.

**Hits** lists recent hits, newest first, with how often and when they were heard. **MENU** goes
there and holds, **5** saves it to a channel, **\*** skips it from now on, **1** sorts by how often
heard. **#** switches to the **skips** list: **MENU** or **\*** lets the picked one back in, **hold
\*** clears them all.

### FM radio

<table>
<tr>
<td align="center"><img src="screenshots/fm.png" width="240" alt="FM radio"><br>Playing a station</td>
<td align="center"><img src="screenshots/fm-list.png" width="240" alt="Station list"><br>Station list (*)</td>
</tr>
</table>

FM broadcast from 87.5 to 108 MHz, through the radio's separate FM receiver.

| Key | Does |
|---|---|
| UP / DOWN | 0.1 MHz up / down (or the next memory, on memories) |
| Hold UP / DOWN | Seek the next station |
| 0–9 | Type a frequency (`1015` = 101.5 MHz) or a memory number |
| VM | Frequency ↔ memories |
| MENU | Save the station to a memory |
| Hold MENU | Auto store: seek the whole band and fill the memories |
| \* | Station list: MENU plays, # deletes |
| # | Sleep timer: off, 15, 30, 60, 90 minutes |
| EXIT | Leave |

The meter shows the signal strength; `Station` means a real station is tuned. With RDS, the
station name appears beside it and the radio text below, and the station's clock sets the radio's
clock and time zone. When the sleep timer runs out, the radio goes quiet and the app closes.

There are 29 memories. The app opens on the last station played, also after power-off.

### Freq copy

<img src="screenshots/freq-copy.png" width="240" alt="Freq copy">

Copies another radio's frequency and tone. Put the other radio a metre or two away and key it.
The app reads the strongest carrier with the RF chip's frequency counter, trying the VHF and UHF
front ends in turn until three readings agree, and rounds it to the nearest 2.5 or 6.25 kHz
step. Then it listens for a CTCSS tone or DCS code until it reads the same one twice.

| Key | Does |
|---|---|
| MENU | Save the frequency and tone to the active side's VFO (once found) |
| 0 | Start again |
| EXIT | Leave |

It never transmits. A strong signal from elsewhere can be read instead, so keep the other radio
close and on low power.

### Fox hunt

<img src="screenshots/fox-hunt.png" width="240" alt="Fox hunt">

A large signal meter for finding a hidden transmitter. It shows the level in dBm, a bar, the peak
so far, and `Closer +`, `Farther -` or `Same` as the signal changes.

| Key | Does |
|---|---|
| 5 | Type the frequency (MHz, `44600625` = 446.00625) |
| MENU | Calibrate: type how far you are from the transmitter now (`1` `0` = 1.0 km) |
| 1 | Audio on / off |
| 0 | Reset the peak and the calibration |
| EXIT | Leave |

After calibrating it shows a rough distance (`About 0.6 km`). It's an estimate from the signal
level: buildings, hills and your body change it a lot. It never transmits.

### Repeater finder

<img src="screenshots/repeater-finder.png" width="240" alt="Repeater finder">

Finds a repeater's input and the tone it needs, from its output. Tune the VFO to the repeater's
output first, then open the app. While someone talks through the repeater, it checks the usual
input frequencies for that band for the same traffic and reads the tone on them:

| Band | Inputs checked |
|---|---|
| 2 m (144–146 MHz) | −600 kHz and +600 kHz |
| 70 cm (420–450 MHz) | −7.6 MHz and +1.6 MHz |

Each candidate shows how often it was seen and its tone. **UP / DOWN** pick one, **MENU** saves the
repeater (output, shift and tone) to a channel number you type, **EXIT** leaves. It never
transmits.

### Band scan

<img src="screenshots/band-scan.png" width="240" alt="Band scan">

Ready-made frequency lists to scan without programming channels (European allocations): PMR446,
LPD433, marine VHF, airband (AM), 2 m simplex and repeaters, 70 cm simplex, 70 cm repeaters.
**UP / DOWN** and **MENU** pick a list. The scan stops on a signal above the squelch level and
plays it until two seconds after it ends, then carries on.

| Key | Scanning | Paused |
|---|---|---|
| MENU | Pause | Resume |
| UP / DOWN | Next / previous channel | Next / previous channel |
| \* / # | Squelch level up / down | Squelch level up / down |
| Side 1 | Skip this channel until you leave the list | Listen here |
| EXIT | Back to the lists (hold: leave) | Back to the lists (hold: leave) |

### Activity log

<img src="screenshots/activity-log.png" width="240" alt="Activity log">

Leave it running and it records every signal it hears, on a frequency range or on your memory
channels (the first 160): the time, frequency, peak strength and how long. The log keeps about
20,000 entries; when it's full, the oldest go first. It stays on the radio after power-off.

**Setup:** **MENU** next field, **UP / DOWN** change it, digits type the START and STOP
frequencies (MHz) or the TIME (HHMM, sets the radio's clock). **#** starts logging.

**Logging:** **#** stops, **\*** opens the log, **0** the busiest frequencies (logging pauses and
carries on as a new session when you come back), **EXIT** stops and leaves.

**Log and busiest list:** **UP / DOWN** scroll, **MENU** tunes the VFO there, hold **MENU** saves it
to a free memory channel (named `LOG` and the frequency, TX locked), **EXIT** back. In the log,
hold **0** then **MENU** clears it. Without the clock set, times count from the start of the
session.

### Messages app

<img src="screenshots/messages.png" width="240" alt="Messages">

Short texts, up to 36 characters, on the VFO frequency (its shift, power, tone and TX lock apply).
They go to every radio listening there with a compatible messenger; each one that receives a text
answers with a receipt, and the text shows `Delivered`. With no receipt in 6 seconds it's sent
once more, then marked `No ACK`.

The first time, it asks for your **callsign** (up to 8 characters, sent with every message and
by Range check): digits type letters (press again within a second for the next one), **\***
switches letters / digits, **EXIT** deletes, **MENU** saves.

| Key | Does |
|---|---|
| MENU | Write a text: multi-tap letters, **\*** ABC / abc / 123, **EXIT** deletes, **MENU** sends |
| UP / DOWN | Scroll |
| # | Change your callsign |
| 0 0 | Clear all texts |
| EXIT | Leave |

Texts arrive only while the app is open. The last 256 are kept on the radio. Transmitting needs
the VFO frequency to be allowed (band lock, No TX, TX lock). The app also answers Range check
pings from other radios.

### Signal chart

<img src="screenshots/signal-chart.png" width="240" alt="Signal chart">

The signal strength on one frequency over time. Each of the 140 columns covers a stretch of time
(0.5 s to 5 minutes): a bar up to its strongest reading, a dot at its average, the bar blue when
the squelch opened. Below: now, maximum, average, and how much of the time the squelch was open.

| Key | Does |
|---|---|
| 5 | Type another frequency (it starts on the main screen's) |
| UP / DOWN | Time per column (clears the chart) |
| MENU | Pause / resume |
| 1 | Audio on / off |
| 0 | Clear |
| EXIT | Leave |

The time per column and audio setting are kept.

### PMR446

<img src="screenshots/pmr446.png" width="240" alt="PMR446">

The 16 analogue PMR446 channels on one screen, always narrow. Each has a bar with the level it had last; the bar
turns blue once somebody was heard on it. `Heard` is the CTCSS tone or DCS code of the last signal, with the number
PMR446 radios call it by (`08 88.5`).

| Key | Does |
|---|---|
| UP / DOWN, 1–16 | Channel |
| \* | Scan all 16; it stays on a signal and goes on 3 seconds after it ends. \* or EXIT ends the scan |
| UP / DOWN while scanning | Leave this channel |
| MENU | Tone squelch of this channel: UP / DOWN choose, 0 off, MENU done |
| # | Use the tone just heard as this channel's tone squelch |
| 0 | Squelch open / normal |
| EXIT | Leave |

It never transmits: a PMR446 radio needs a fixed antenna and at most 0.5 W, so this radio isn't one. The channel and
the tones are kept.

### CW trainer

<img src="screenshots/cw-trainer.png" width="240" alt="CW trainer">

Morse practice through the speaker. Nothing is transmitted. **0** goes to the next mode:

- **Listen:** **MENU** plays a group of random characters. Write it down, then **\*** shows it. **#** plays it again.
- **Send:** key what you like; it's heard, decoded and shown with your speed. **MENU** clears it.
- **Echo:** a group is played, you key it back, and right and wrong characters turn green and red, with the score.

**Keys:** **PTT** is a straight key. **Side 1** (dots) and **Side 2** (dashes) are a paddle; both together alternate.

**1**–**5** pick a setting and **UP / DOWN** change it:

| | Setting | Range |
|---|---|---|
| 1 | Speed | 5–40 words a minute |
| 2 | Tone | 400–1000 Hz |
| 3 | Gap between letters | x1 to x4 |
| 4 | Characters in a group | 1–8 |
| 5 | Characters to learn | 2–40, in the usual Koch order |

The mode and settings are kept. **EXIT** stops the playing, then leaves. You don't hear the radio while the app is open.

### Tone call

<img src="screenshots/tone-call.png" width="240" alt="Tone call">

Sends a selective call: a row of tones, one per digit, that opens a radio set to that number. **It transmits**, once
for each press of **MENU**, on the channel or VFO in use with its shift, power and tone: 0.3 seconds of carrier, then
the tones.

| Key | Does |
|---|---|
| UP / DOWN, 1–4 | Pick a call |
| MENU | Send it (an empty one opens for filling in) |
| # | Edit it |
| PTT | Talk |
| EXIT | Leave |

**Editing:** digits (up to 8), **\*** ZVEI-1 / ZVEI-2 / CCIR-1 / CCIR-2, **EXIT** deletes a digit, **MENU** saves. A
digit the same as the one before is sent as the standard's repeat tone.

A channel with TX lock on isn't transmitted on, nor is anything the band lock or No TX forbids. After a call the app
listens on the channel with its tone squelch off, so you hear any answer.

### Calculator

<img src="screenshots/calculator.png" width="240" alt="Calculator">

12 digits, × and ÷ before + and −. The last three sums stay above. The radio goes on receiving.

| Key | | Key | |
|---|---|---|---|
| UP | + | \* | Decimal point |
| DOWN | − | # | Sign |
| A/B | × | BAND | Percent (200 + 10 % = 220) |
| VM | ÷ | Side 1 | Square root |
| MENU | = | EXIT | Delete, then clear, then leave (hold: leave) |

After **=** the result is the next sum's first number.

### Radio calc

<img src="screenshots/radio-calc.png" width="240" alt="Radio calc">

Sums for the hobby, worked out while you type. The radio goes on receiving.

| Page | You give | You get |
|---|---|---|
| Antenna | Frequency | Wavelength, 1/4 whip, 1/2 dipole, 5/8 whip, full loop. The antennas are 5 % shorter than the wave in free space |
| Power | Watts, or dBm | The other one, and the voltage at 50 ohm |
| SWR | Forward and reflected watts | SWR, how much comes back, return loss |
| Horizon | The height of two antennas | How far they reach over flat ground |
| Path loss | Frequency, distance, power | Loss in free space and the level received |

**UP / DOWN** page, **MENU** next number, digits and **\*** (point) type it, **#** changes the sign of a dBm value,
**EXIT** deletes, then leaves. Frequencies are in MHz here. It starts with the main screen's frequency.

### Timer

<img src="screenshots/timer.png" width="240" alt="Timer">

A stopwatch and a countdown; **A/B** goes from one to the other, and both can run at once. The radio goes on
receiving, except while it beeps.

| Key | Stopwatch | Countdown |
|---|---|---|
| MENU | Start / stop | Start / stop |
| \* | Back to zero (stopped) | Back to the time set (stopped) |
| # | Lap | Repeat on / off |
| 0–9 | | Set the time: hours, minutes, seconds, from the right (`130` = 1 min 30 s) |
| UP / DOWN | | A minute more / less |

At the end the countdown beeps for a minute; any key stops it. With repeat on, it beeps for 3 seconds and starts again,
for example as a reminder to give your callsign. **EXIT** leaves; while something runs, hold it. Leaving ends the
timing. The countdown's time and repeat are kept.

### Radio guide

<img src="screenshots/radio-guide.png" width="240" alt="Radio guide">

A pocket reference on eight topics: Q codes, the spelling alphabet, Morse, signal reports, CW words, frequencies worth
knowing (Europe), how to call for help, and this radio's hidden keys. **1**–**8** pick a topic, **MENU** the next one,
**UP / DOWN** a page, **EXIT** leaves. The radio goes on receiving.

### Snake

<img src="screenshots/snake.png" width="240" alt="Snake">

Eat, grow, and don't bite yourself.

| Key | Does |
|---|---|
| 2 4 6 8, or UP / DOWN | Steer |
| MENU | Start, pause, go on; a new game after one ends |
| A/B | Speed: slow, normal, fast (between games) |
| 0 | With or without walls (between games) |
| \* | Game sound, or the radio instead |
| EXIT | Pause, then leave |

The best score is kept for each speed, with and without walls.

## 14. Working with a computer

The radio talks to a computer through a Baofeng programming cable. The
**[web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/)** does most of these jobs in Chrome or Edge: backup,
firmware, apps, channels (also from a CSV), tuning step and brightness.

The Python tools in `tools/` do them from the command line. Each needs the radio on at its main screen, except
for flashing.

| Job | How |
|---|---|
| Back up channels and settings | `tools/backup_radio.py` ([INSTALL.md](INSTALL.md#1-back-up-the-radio)) |
| Read, edit and write channels in CHIRP | Load `chirp/kestrel_chirp.py` into CHIRP ([CHIRP guide](CHIRP.md)) |
| Load channels from a CHIRP CSV | `tools/csv2channels.py`, then `tools/write_channels.py` ([INSTALL.md](INSTALL.md#channels-from-a-chirp-csv)) |
| Install or update apps | `tools/cps_tool.py` ([INSTALL.md](INSTALL.md#4-install-the-apps)) |
| Load satellite data | `firmware/tools/push_sat.py` ([INSTALL.md](INSTALL.md#satellites)) |
| Update the firmware | Flash mode and `tools/flash_bf.py` ([INSTALL.md](INSTALL.md#3-flash-the-firmware)) |

**CHIRP** works with the radio once you load Kestrel's driver into it; CHIRP's own UV-5RM entry is for the
factory firmware. The [CHIRP guide](CHIRP.md) goes through it step by step. It handles the channels only, not
settings or apps. In CHIRP and in a CSV, the Mode column sets FM, AM or USB per channel.

## 15. Troubleshooting

| Problem | Try |
|---|---|
| Won't transmit | See the table in [section 6](#6-transmitting): No TX, Band lock, TX lock, battery, busy lock |
| No sound | Squelch too high (hold 0); a receive tone on the channel; volume. `#` `0` (monitor) opens the squelch to check |
| Hiss between transmissions | Squelch too low: raise it until quiet |
| UP / DOWN skip channels | They're outside the band selection: BAND → All |
| A channel never comes up in a scan | Its Scan is off (Settings → This channel → Scan) |
| A VFO scan passes a signal | The signal is between two tuning steps: pick another step or start frequency. Or the squelch is too high |
| Scanning the VFO takes forever | No custom range is set, so it scans everything: BAND → Custom, or a ready-made range |
| Keys do nothing | The keys are locked: hold **\*** |
| Hold MENU shows no tiles | Dual watch is on (hold 7 to turn it off) |
| No clock in the status bar | It's lost at power-off. Set it: FM radio on a station with RDS, or Satellite's UTC page |
| Satellite: `Set position: Settings` | Settings → System → Lat and Lon |
| Satellite: `No pass in 24h` or `TLE … old` | Load fresh satellite data |
| Battery reading wrong | Settings → System → Batt cal |
| Charging doesn't show | Unplug the charger and plug it in again on the main screen, with the radio quiet, at least 10 s after power-on and a minute after transmitting: the icon only notices the voltage step |
| Everything is red or one colour | A theme: `#` `4` until normal |
| An app or computer tool gets no answer | The radio must be on at the main screen, not in an app; push the cable in fully |

## 16. Reference tables

### Frequencies

The RF chip tunes 16–560 MHz and 740–1120 MHz. The radio's antenna and filters are made for the 2 m
and 70 cm bands, so reception far from them is weak. Transmit is limited by the band lock.

### Band lock plans

| Plan | Transmit allowed |
|---|---|
| CE ham | 144–146, 430–440 MHz |
| FCC ham | 144–148, 222–225, 420–450 MHz, GMRS (462.550–462.725, 467.550–467.725 MHz) and MURS |
| GB ham | 144–148, 430–440 MHz |
| 400-430 | 137–174, 400–430 MHz |
| 400-438 | 137–174, 400–438 MHz |
| PMR446 | 446.00625–446.19375 MHz |
| GMRS/FRS | 462.550–462.725, 467.550–467.725 MHz and the five MURS channels |
| CA ham | 144–148, 430–450 MHz |
| All lock | Nothing |
| Unlock | Everything the chip can tune, except the airband |

The airband (108 to 137 MHz) is never transmitted on, whatever the plan or the mode.

The band lock is a convenience, not a licence: what you may transmit is set by your licence and
your country's rules.

### Tuning steps

2.5, 5, 6.25, 8.33 (airband grid), 10, 12.5, 20, 25, 50, 100 kHz.

### Memory

- 1000 channels, 32 app slots, two VFOs and 29 FM memories.
- Settings, channels, apps and satellite data live in the radio's memory chip, so flashing new
  firmware keeps them.
