# Apps

Press **MENU** on the main screen for the app list, then the app's number: **1–9**, **0** for 10,
or two digits for 10–24 (a **1** or **2** on its own opens that app after a moment). Most apps show
their keys on screen. **EXIT** goes back or leaves. Apps that keep settings save them on the radio between uses.

This page is a summary. The [user manual](MANUAL.md#13-apps) covers every app screen and key.

## 0. Settings

<img src="screenshots/settings.png" width="240" alt="Settings">

Every setting, in groups: **This channel** (saved with the channel), **All channels**, **Audio**,
**Display**, **Keys**, **ANI** and **System**. A help line explains the selected item. Among them:
narrow width (12.5 or 6.25 kHz), squelch tail removal (STE), colour theme, screen brightness, time zone, transmit
band lock, your latitude and longitude, and what the side keys do.

## 1. Channels

<img src="screenshots/channels.png" width="240" alt="Channels">

A list of the radio's channels, grouped in zones. Add (`+ NEW`), edit, name (multi-tap letters on
the keypad), copy and delete channels; **2** / **8** move the picked channel up or down. Hold **5**
in a zone to sort its channels by frequency. Deleting asks first.

## 2. Locator

<img src="screenshots/locator.png" width="240" alt="Locator">

Shows the other station (TO) and you (MY), each as a Maidenhead square and latitude / longitude,
with the distance and bearing between you and a compass needle. North is up: the radio has no
compass sensor, so turn it until N faces north.

- **#** pick TO or MY, **MENU** edit it
- In the editor: **#** switch between grid and lat/lon, **0–9** type, **UP / DOWN** change the
  character or N/S, E/W, **\*** delete, hold **\*** clear, **MENU** save

MY follows your position from Settings until you set it here.

## 3. Spectrum

<img src="screenshots/spectrum.png" width="240" alt="Spectrum">

A live spectrum: bars per step with a dBm scale, the strongest signal's frequency on top, a squelch
line and a waterfall.

- **MENU** setup (range, step, mode, presets), **7** peak list, hold **7** sets the squelch line
  6 dB over the noise
- **UP / DOWN** move the squelch line
- **4 / 6** cursor (past an edge the range slides), **2 / 8** zoom in / out, **5** tune the VFO there
  and leave, hold **5** listen
- **1** peak hold, **3** auto scale, **9** averaging, **0** grid, **#** waterfall
- **\*** listening: a signal over the squelch line stops the sweep and plays
- **Side 1** hides the strongest step (a birdie)

On the main screen, `#` `5` sets a range from A to B and `#` `7` opens Spectrum on it.

## 4. Band sweep

<img src="screenshots/bandsweep.png" width="240" alt="Band sweep">

Repeated passes over a whole band, much wider than Spectrum. It keeps a list of the signals it
finds, how often each was heard and its CTCSS / DCS tone.

- **UP / DOWN** pick a signal, **MENU** listen to it (its tone is shown), hold **MENU** tune the VFO
  there with the tone and leave
- **\* / #** trigger line up / down, **A/B** next band, **9** auto listen (a new signal plays until
  it's quiet, then the sweep goes on)
- **Side 1** ignore the picked signal
- **5** setup (step, dwell, listening, hang time), **7** full list; hold **\*** save the picked
  signal to a channel

## 5. Range check

<img src="screenshots/rangecheck.png" width="240" alt="Range check">

A link test between two radios running this app on the same frequency. **MENU** sends a ping; the
other radio measures it and answers with its reading, noise floor, battery and callsign. You see
both directions: how the other radio heard you (Up) and how you heard it (Down).

- **UP / DOWN** pages: main, graph, statistics, setup
- **MENU** ping, **\*** auto ping (off, 1, 3, 5, 10 s), **1** tone pitch follows the signal,
  **2** silent reply, **3** mute, **5** TX power, **0** clear

Pings and replies are short data bursts. Send them only where you're allowed to transmit data.

## 6. Satellite

<img src="screenshots/satellite.png" width="240" alt="Satellite"> <img src="screenshots/satellite-track.png" width="240" alt="Satellite">

Upcoming passes for the satellites stored on the radio, sorted by start time, with a countdown. Pick
one to track it: azimuth, elevation and the uplink and downlink frequencies corrected for Doppler as
it passes. It needs the UTC time and your position (Settings). Loading and refreshing satellites:
see [INSTALL.md](INSTALL.md#satellites).

## 7. Scanner

<img src="screenshots/scanner.png" width="240" alt="Scanner">

Scans a band step by step. A quick look skips quiet steps; a step near the squelch gets a longer
look before it counts as a hit. On a hit the audio opens and the tone is shown.

- **MENU** start / pause (paused, **UP / DOWN** step by hand)
- **UP / DOWN** scan direction, **1 / 4** next / previous band, **2 / 8** squelch
- **6** monitor, **\*** skip this frequency from now on
- **0** setup (your own bands, step, speed), **7** hits and skips
- hold **5** save the frequency to the first free channel, **#** tune the VFO there and leave

The band list includes common bands, the `#` `5` range, and four bands of your own.

## 8. FM radio

<img src="screenshots/fm.png" width="240" alt="FM radio">

FM broadcast, 87.5–108 MHz.

- **UP / DOWN** 0.1 MHz (or the next memory), hold **UP / DOWN** seek
- **0–9** type a frequency (`1015` = 101.5) or a memory number, **VM** frequency / memories
- **MENU** save to a memory, hold **MENU** auto store (seeks the band and fills the memories)
- **\*** station list, **#** sleep timer (off, 15, 30, 60, 90 minutes)

It opens on the last station played.

## 9. Freq copy

<img src="screenshots/freq-copy.png" width="240" alt="Freq copy">

Copies another radio: key it a metre or two away and the app reads its frequency with the RF
chip's frequency counter, trying VHF and UHF in turn, then listens for its CTCSS or DCS tone.
**MENU** saves both to the VFO, **0** starts again. Receive only.

## 10. Fox hunt

<img src="screenshots/fox-hunt.png" width="240" alt="Fox hunt">

A big signal meter for finding a hidden transmitter on one frequency (**5** types it): the level,
its peak, and whether you're getting closer or farther. Stand a known distance from the
transmitter and press **MENU** to type that distance (`1` `0` = 1.0 km); from then on it shows a
rough distance. **1** audio on / off, **0** reset. Receive only.

## 11. Repeater finder

<img src="screenshots/repeater-finder.png" width="240" alt="Repeater finder">

Tune the VFO to a repeater's output and open it. While someone talks through the repeater, it
listens on the usual input frequencies for that band (±600 kHz on 2 m, −7.6 or +1.6 MHz on 70 cm)
for the same traffic and reads the tone it carries. **MENU** saves the repeater, with its shift
and tone, to a channel you type. Receive only.

## 12. Band scan

<img src="screenshots/band-scan.png" width="240" alt="Band scan">

Ready-made lists to scan without programming channels: PMR446, LPD433, marine VHF, airband (AM),
2 m and 70 cm simplex, and 70 cm repeaters. It stops on a signal above the squelch level and plays
it until two seconds after it ends.

- **MENU** pause / resume; paused, **UP / DOWN** step by hand and **Side 1** listens there
- **\*** / **#** squelch level; scanning, **Side 1** skips this channel until you leave the list
- **EXIT** back to the lists, hold **EXIT** leaves

## 13. Activity log

<img src="screenshots/activity-log.png" width="240" alt="Activity log">

Leave it running on a range or on your memory channels (the first 160) and it records every
signal heard: time, frequency, strength and how long. It keeps about 20,000 entries; the oldest go
first. In setup, **MENU** next field, **UP / DOWN** change it, digits type the range or the time;
**#** starts and stops logging. **\*** shows the log, **0** the busiest frequencies. In the lists,
**MENU** tunes the VFO there and hold **MENU** saves it to a free channel.

## 14. Messages

<img src="screenshots/messages.png" width="240" alt="Messages">

Short texts (up to 36 characters) to every radio listening on the VFO frequency with the same
kind of messenger. The other radio answers each text with a receipt (`Delivered`). The first time,
it asks for your callsign (the one Range check sends too). Texts arrive only while the app is
open; they are kept on the radio.

- **MENU** write; letters by multi-tap on the keypad, **\*** ABC / abc / 123, **MENU** sends
- **UP / DOWN** scroll, **#** change your callsign, **0** **0** clear all

## 15. Signal chart

<img src="screenshots/signal-chart.png" width="240" alt="Signal chart">

The signal strength on one frequency over time: each column a stretch of 0.5 s to 5 minutes,
with a bar to its strongest reading, a dot at its average, and blue where the squelch opened.
Below: now, maximum, average and how much of the time the squelch was open. It starts on the
main screen's frequency; **5** types another. **UP / DOWN** time per column, **MENU** pause,
**1** audio, **0** clear.

## 16. PMR446

<img src="screenshots/pmr446.png" width="240" alt="PMR446">

The 16 analogue PMR446 channels on one screen, with a bar for each channel's last level; it turns blue once
somebody was heard there. It reads the tone of what it hears. Receive only: this radio isn't a PMR446 set, so PTT
does nothing here.

- **UP / DOWN** or **1–16** channel, **\*** scan
- **MENU** the channel's tone, **#** takes the tone just heard, **0** squelch open

## 17. CW trainer

<img src="screenshots/cw-trainer.png" width="240" alt="CW trainer">

Morse practice through the speaker; nothing is transmitted. **0** changes the mode: **Listen** plays a group of
letters to write down, **Send** decodes your own keying, **Echo** plays a group and compares what you key back.

- **PTT** is a straight key; **Side 1** (dots) and **Side 2** (dashes) are a paddle
- **MENU** new group, **#** again, **\*** the answer
- **1–5** pick a setting, **UP / DOWN** change it: speed, tone, gap, group length, how many characters

## 18. Tone call

<img src="screenshots/tone-call.png" width="240" alt="Tone call">

Sends a selective call of up to eight tones (ZVEI-1, ZVEI-2, CCIR-1 or CCIR-2) on the channel in use. You store up
to four; none is built in. **It transmits when you press MENU**, once each time. TX lock, the band lock and the
airband block are respected.

- **UP / DOWN** or **1–4** pick, **MENU** send, **#** edit, **PTT** talk
- Editing: digits, **\*** the kind, **EXIT** delete, **MENU** save

## 19. Calculator

<img src="screenshots/calculator.png" width="240" alt="Calculator">

\+ − × ÷ with the usual order (× and ÷ first), percent and square root, 12 digits, with the last three sums above.

- **UP** +, **DOWN** −, **A/B** ×, **VM** ÷, **MENU** =
- **\*** point, **#** sign, **BAND** percent, **Side 1** square root, **EXIT** deletes, then leaves

## 20. Radio calc

<img src="screenshots/radio-calc.png" width="240" alt="Radio calc">

Works out while you type: antenna lengths for a frequency, watts and dBm, SWR from forward and reflected power, the
radio horizon for two antenna heights, and free-space path loss. **UP / DOWN** choose the sum, **MENU** the next
number, digits and **\*** (point) type it.

## 21. Timer

<img src="screenshots/timer.png" width="240" alt="Timer">

A stopwatch with laps and a countdown that beeps at the end, once or again and again. **A/B** switches between
them, **MENU** starts and stops, **\*** resets. Stopwatch: **#** lap. Countdown: digits set it, **UP / DOWN** a
minute, **#** repeat. Both can run at once, but only while the app is open.

## 22. Radio guide

<img src="screenshots/radio-guide.png" width="240" alt="Radio guide">

A pocket reference: Q codes, the spelling alphabet, Morse, signal reports, CW words, frequencies worth knowing
(Europe), how to call for help, and this radio's hidden keys. **1–8** topic, **UP / DOWN** page.

## 23. Snake

<img src="screenshots/snake.png" width="240" alt="Snake">

**2 4 6 8** (or **UP / DOWN**) steer, **MENU** starts and pauses, **A/B** the speed, **0** walls or none, **\***
game sound or the radio. The best score of each kind of game is kept.

---

Calculator, Radio calc, Timer and Radio guide keep receiving on the main screen's frequency while they're open.
Snake does too when its sound is off.
