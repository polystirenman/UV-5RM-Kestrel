# Apps

Press **MENU** on the main screen for the app list. Most apps show their keys on screen. **EXIT**
goes back or leaves. Apps that keep settings save them on the radio between uses.

This page is a summary. The [user manual](MANUAL.md#13-apps) covers every app screen and key.

## 0. Settings

<img src="screenshots/settings.png" width="240" alt="Settings">

Every setting, in groups: **This channel** (saved with the channel), **All channels**, **Audio**,
**Display**, **Keys**, **ANI** and **System**. A help line explains the selected item. Among them:
narrow width (12.5 or 6.25 kHz), squelch tail removal (STE), colour theme, time zone, transmit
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
