# CHIRP driver for the Baofeng UV-5RM with the Kestrel firmware.
# https://github.com/polystirenman/UV-5RM-Kestrel
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
"""Channels of a UV-5RM running Kestrel, read and written over the cable.

In CHIRP: Help > Developer Mode, restart CHIRP, File > Load Module, this file.
Then Radio > Download from radio, Baofeng, UV-5RM Kestrel.

Only the channel list is touched: settings, apps and calibration stay as they
are. Airband channels are always TX locked.
"""

import logging
import struct
import time

from chirp import chirp_common, directory, errors, memmap
from chirp.settings import (
    InvalidValueError, RadioSetting, RadioSettingGroup,
    RadioSettingValueBoolean, RadioSettingValueList, RadioSettingValueString)

LOG = logging.getLogger(__name__)

RECORD = 32
CHANNELS = 1000
# Slots 1001-1016 hold the names of the radio's band groups, not channels.
SLOTS = 1016
TABLE = SLOTS * RECORD
# The radio erases 128 slots at the first write to any of them.
SECTOR = 128 * RECORD
BLANK = b"\xff" * RECORD

HANDSHAKE = b"PROGRAMBF-5RH"
ACK = b"\x06"
HEADER = 0xA6
CMD_READ, CMD_WRITE, CMD_END, CMD_ERROR = 0x52, 0x57, 0x45, 0xEE
SETTINGS_ADDR, SETTINGS_SIZE = 0x9000, 168

# Record byte 15.
TX_LOCK, NARROW, BUSY_LOCK, SCAN = 0x80, 0x40, 0x08, 0x04
# Record byte 19; anything else follows the band (AM on the airband).
MODE_FM, MODE_AM, MODE_USB, MODE_AUTO = 1, 2, 3, 0xFF

DTCS_CODES = tuple(sorted(chirp_common.DTCS_CODES + (645,)))
POWER_LEVELS = [chirp_common.PowerLevel("High", watts=8.0),
                chirp_common.PowerLevel("Medium", watts=5.0),
                chirp_common.PowerLevel("Low", watts=1.0)]
POWER_RAW = [0, 2, 1]
NO_TONE = ("", None, None)


class NoReply(errors.RadioError):
    """The radio stopped answering, or what arrived was damaged."""


# --- The link -------------------------------------------------------------

def _crc16(data):
    crc = 0
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = (crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1
        crc &= 0xFFFF
    return crc


class Link:
    """One programming session. The radio leaves it after 2 s of silence."""

    def __init__(self, pipe):
        self.pipe = pipe
        self.pipe.timeout = 1
        for attempt in range(6):
            if attempt == 3:
                # It may still be in a session that was cut off, which each
                # greeting prolongs. Left alone, it restarts after 2 s.
                time.sleep(4)
            self.pipe.reset_input_buffer()
            self.pipe.write(HANDSHAKE)
            if self.pipe.read(1) == ACK:
                break
        else:
            raise errors.RadioNoResponse(
                "The radio didn't answer. Turn it on, leave it on its main "
                "screen and check that the cable is pushed in fully.")
        # The settings record has this size on Kestrel only.
        if len(self.send(CMD_READ, SETTINGS_ADDR)) != SETTINGS_SIZE:
            raise errors.RadioError("This radio doesn't run Kestrel.")

    def _read(self, count, deadline):
        data = b""
        while len(data) < count:
            if time.monotonic() > deadline:
                return None
            data += self.pipe.read(count - len(data))
        return data

    def _reply(self, deadline):
        """-> (command, address, data), or None if nothing usable came."""
        while True:
            start = self._read(1, deadline)
            if start is None:
                return None
            if start[0] == HEADER:
                break
        head = self._read(5, deadline)
        if head is None:
            return None
        cmd, addr, size = struct.unpack(">BHH", head)
        rest = self._read(size + 2, deadline) if size <= 512 else None
        if rest is None or _crc16(head + rest[:-2]) != \
                struct.unpack(">H", rest[-2:])[0]:
            return None
        return cmd, addr, rest[:-2]

    def send(self, cmd, addr, data=b""):
        body = struct.pack(">BHH", cmd, addr, len(data)) + data
        frame = bytes([HEADER]) + body + struct.pack(">H", _crc16(body))
        for _ in range(4):
            self.pipe.reset_input_buffer()
            self.pipe.write(frame)
            self.pipe.timeout = 0.1
            reply = self._reply(time.monotonic() + 1.2)
            if reply is None or reply[1] != addr:
                continue
            if reply[0] == cmd:
                return reply[2]
            if reply[0] == CMD_ERROR and reply[2][:1] != b"\x01":
                raise errors.RadioError(
                    "The radio refused the request at 0x%04x." % addr)
        raise NoReply("The radio stopped answering.")

    def read_slot(self, slot):
        data = self.send(CMD_READ, slot * RECORD)
        if len(data) != RECORD:
            raise errors.RadioError("Channel %i came back with the wrong "
                                    "size." % (slot + 1))
        return data

    def end(self):
        """Restarts the radio. By now everything is done, so no reply is
        no failure: it restarts by itself after 2 s."""
        try:
            self.send(CMD_END, 0)
        except errors.RadioError as e:
            LOG.warning("No reply to the end of the session: %s", e)


# --- Channel records ------------------------------------------------------

def _rec(table, slot):
    return table[slot * RECORD:(slot + 1) * RECORD]


def _is_airband(freq):
    return freq is not None and 108000000 <= freq < 137000000


def _freq(raw):
    """Hz, or None if this isn't a frequency (a blank one is all 0xFF)."""
    digits = raw[::-1].hex()
    return int(digits) * 10 if digits.isdigit() else None


def _raw_freq(freq):
    return bytes.fromhex("%08d" % ((freq + 5) // 10))[::-1]


def _true_freq(freq):
    """8.33 kHz channels lose their last digit in the radio's 10 Hz units."""
    if _is_airband(freq):
        try:
            exact = chirp_common.fix_rounded_step(freq)
        except errors.InvalidDataError:
            return freq
        if abs(exact - freq) < 10:
            return exact
    return freq


def _tone(raw):
    value = struct.unpack("<H", raw)[0]
    if 1 <= value <= 210:
        return ("DTCS", DTCS_CODES[(value - 1) % 105],
                "N" if value <= 105 else "R")
    if chirp_common.VALIDTONE(value / 10):
        return "Tone", value / 10, None
    return NO_TONE


def _raw_tone(tone):
    mode, value, polarity = tone
    if mode == "Tone":
        number = int(round(value * 10))
    elif mode == "DTCS":
        number = DTCS_CODES.index(value) + 1 + (105 if polarity == "R" else 0)
    else:
        number = 0
    return struct.pack("<H", number)


def _mode(rec, freq):
    kind = rec[19]
    if kind == MODE_USB:
        return "USB"
    am = kind == MODE_AM or (kind != MODE_FM and
                             108000000 <= freq < 137000000)
    return ("N" if rec[15] & NARROW else "") + ("AM" if am else "FM")


def _bands_text(mask):
    if mask == 0xFFFF:
        return "all"
    return ",".join(str(i + 1) for i in range(16) if mask >> i & 1)


def _bands_mask(text):
    text = text.strip().lower()
    if text == "all":
        return 0xFFFF
    mask = 0
    for part in text.replace(" ", ",").split(","):
        if part:
            if not part.isdigit() or not 1 <= int(part) <= 16:
                raise InvalidValueError(
                    "Type \"all\" or band group numbers from 1 to 16, "
                    "such as 1,3")
            mask |= 1 << (int(part) - 1)
    return mask


def _bands_check(text):
    _bands_mask(text)
    return text


def _lock_airband(table):
    """Listen only there, whatever an older image says."""
    out = bytearray(table)
    for slot in range(CHANNELS):
        rec = _rec(table, slot)
        if _is_airband(_freq(rec[0:4])) or _is_airband(_freq(rec[4:8])):
            out[slot * RECORD + 15] |= TX_LOCK
    return bytes(out)


def _keep_band_names(want, now):
    """An upload doesn't change the band group names, unless the radio has
    none."""
    out = bytearray(want)
    for slot in range(CHANNELS, SLOTS):
        old = _rec(now, slot)
        if old[0] != 0xFF:
            out[slot * RECORD:(slot + 1) * RECORD] = old
    return bytes(out)


def _writes(new, old):
    """The records to send, in order, for one channel to end up as @new.

    The radio puts the TX lock back on a channel written with the same low
    frequency digits as before. So to take it off, the channel first goes
    without those digits, which stores it unlocked, and then complete: until
    the next erase the memory only turns ones into zeros, so the lock bit
    stays off and the digits are filled in."""
    if not new[15] & TX_LOCK and old[0] != 0xFF and old[15] & TX_LOCK and \
            new[:2] == old[:2]:
        return [b"\xff\xff" + new[2:], new]
    return [new]


# --- The driver -----------------------------------------------------------

@directory.register
class UV5RMKestrel(chirp_common.CloneModeRadio):
    """Baofeng UV-5RM with the Kestrel firmware"""
    VENDOR = "Baofeng"
    MODEL = "UV-5RM Kestrel"
    BAUD_RATE = 115200
    _memsize = TABLE

    @classmethod
    def get_prompts(cls):
        rp = chirp_common.RadioPrompts()
        rp.info = (
            "For a UV-5RM that runs the Kestrel firmware. It reads and "
            "writes the channels only: settings and apps stay as they are.\n\n"
            "An upload makes the radio's channels the same as the list, TX "
            "locks included. Airband channels are always TX locked.")
        rp.pre_download = rp.pre_upload = (
            "1. Turn the radio off and connect the cable.\n"
            "2. Turn it on and leave it on its main screen.\n"
            "3. Click OK. The radio restarts when it's done.")
        return rp

    def get_features(self):
        rf = chirp_common.RadioFeatures()
        rf.memory_bounds = (1, CHANNELS)
        rf.has_bank = False
        rf.has_settings = False
        rf.has_tuning_step = False
        rf.has_nostep_tuning = True
        rf.has_ctone = True
        rf.has_cross = True
        rf.has_rx_dtcs = True
        rf.can_odd_split = True
        rf.valid_modes = ["FM", "NFM", "AM", "NAM", "USB"]
        rf.valid_tmodes = ["", "Tone", "TSQL", "DTCS", "Cross"]
        rf.valid_cross_modes = ["Tone->Tone", "Tone->DTCS", "DTCS->Tone",
                                "DTCS->DTCS", "->Tone", "->DTCS", "DTCS->"]
        rf.valid_dtcs_codes = list(DTCS_CODES)
        rf.valid_duplexes = ["", "+", "-", "split", "off"]
        rf.valid_skips = ["", "S"]
        rf.valid_power_levels = POWER_LEVELS
        rf.valid_tuning_steps = [2.5, 5.0, 6.25, 8.33, 10.0, 12.5, 20.0,
                                 25.0, 50.0, 100.0]
        rf.valid_bands = [(16000000, 560000000), (740000000, 1000000000)]
        rf.valid_characters = chirp_common.CHARSET_ASCII
        rf.valid_name_length = 12
        return rf

    def process_mmap(self):
        if len(self._mmap) != TABLE:
            raise errors.InvalidDataError(
                "This isn't a Kestrel channel image: %i bytes instead of %i."
                % (len(self._mmap), TABLE))

    # Transfers

    def _progress(self, msg, cur, top):
        status = chirp_common.Status()
        status.msg, status.cur, status.max = msg, cur, top
        self.status_fn(status)

    def _read_table(self, link, msg, slots=None):
        slots = range(SLOTS) if slots is None else slots
        out = {}
        for done, slot in enumerate(slots):
            out[slot] = link.read_slot(slot)
            if done % 8 == 0:
                self._progress(msg, done, len(slots))
        return out

    def _session(self, work):
        """Runs work(link), and again from the start if the link fails."""
        for attempts_left in (2, 1, 0):
            try:
                link = Link(self.pipe)
                result = work(link)
                link.end()
                return result
            except NoReply as e:
                if not attempts_left:
                    raise
                LOG.warning("%s Trying again.", e)
                time.sleep(4)  # the radio leaves the session and restarts
            except errors.RadioError:
                raise
            except Exception as e:  # the port itself failed
                raise errors.RadioError(
                    "The connection to the radio broke: %s" % e) from e

    def sync_in(self):
        slots = self._session(
            lambda link: self._read_table(link, "Reading channels"))
        table = b"".join(slots[i] for i in range(SLOTS))
        self._mmap = memmap.MemoryMapBytes(table)
        self.process_mmap()

    def sync_out(self):
        self._wrote = False
        self._want = _lock_airband(self._mmap.get_packed())
        try:
            self._session(self._upload)
        except Exception as e:
            LOG.exception("Upload failed")
            if self._wrote:
                raise errors.RadioError(
                    "The upload stopped halfway, so channels may be missing "
                    "on the radio. Don't close this list: upload it again. "
                    "(%s)" % e) from e
            raise
        self._mmap = memmap.MemoryMapBytes(self._want)

    def _upload(self, link):
        slots = self._read_table(link, "Reading the radio's channels")
        now = b"".join(slots[i] for i in range(SLOTS))
        self._want = want = _keep_band_names(self._want, now)

        jobs, touched = [], []
        for start in range(0, TABLE, SECTOR):
            if want[start:start + SECTOR] == now[start:start + SECTOR]:
                continue
            sector = range(start // RECORD,
                           min(start + SECTOR, TABLE) // RECORD)
            touched += sector
            # An empty record still makes the radio erase the sector.
            jobs += [i for i in sector if _rec(want, i)[0] != 0xFF] or \
                [sector[0]]

        for done, slot in enumerate(jobs):
            self._wrote = True
            for data in _writes(_rec(want, slot), _rec(now, slot)):
                link.send(CMD_WRITE, slot * RECORD, data)
            if done % 8 == 0:
                self._progress("Writing channels", done, len(jobs))

        back = self._read_table(link, "Checking", touched)
        for slot in touched:
            wanted = _rec(want, slot)
            if back[slot] != (wanted if wanted[0] != 0xFF else BLANK):
                raise NoReply("Channel %i didn't store correctly."
                              % (slot + 1))

    # Channels

    def get_raw_memory(self, number):
        return _rec(self._mmap.get_packed(), number - 1).hex(" ")

    def get_memory(self, number):
        rec = self._mmap.get((number - 1) * RECORD, RECORD)
        mem = chirp_common.Memory(number)
        rx = _freq(rec[0:4])
        if rx is None:
            mem.empty = True
            return mem

        tx = _freq(rec[4:8])
        mem.freq = _true_freq(rx)
        mem.offset = 0
        if tx is None:
            mem.duplex = "off"
        elif tx != rx:
            chirp_common.split_to_offset(mem, mem.freq, _true_freq(tx))
        chirp_common.split_tone_decode(mem, _tone(rec[10:12]),
                                       _tone(rec[8:10]))
        mem.mode = _mode(rec, rx)
        mem.power = POWER_LEVELS[
            POWER_RAW.index(rec[14]) if rec[14] in POWER_RAW else 0]
        mem.skip = "" if rec[15] & SCAN else "S"
        mem.name = "".join(
            chr(c) if 32 <= c < 127 else "?"
            for c in rec[20:32].split(b"\xff")[0].split(b"\0")[0]).rstrip()

        lock = RadioSetting("tx_lock", "TX lock", RadioSettingValueBoolean(
            bool(rec[15] & TX_LOCK)))
        lock.set_doc("Receive only. Airband channels (108-137 MHz) go back "
                     "to locked by themselves.")
        busy = RadioSetting("busy_lock", "Busy lock", RadioSettingValueBoolean(
            bool(rec[15] & BUSY_LOCK)))
        busy.set_doc("No transmitting while the channel is busy")
        scramble = RadioSetting("scramble", "Scramble", RadioSettingValueList(
            ["Off"] + [str(i) for i in range(1, 9)],
            current_index=rec[16] if rec[16] <= 8 else 0))
        scramble.set_doc("Voice scrambler; both radios need the same value")
        bands = RadioSettingValueString(
            0, 40, _bands_text(struct.unpack("<H", rec[17:19])[0]), False)
        bands.set_validate_callback(_bands_check)
        bands = RadioSetting("bands", "Band groups", bands)
        bands.set_doc("The BAND key's groups this channel is in: all, or "
                      "numbers from 1 to 16 such as 1,3")
        mem.extra = RadioSettingGroup("Extra", "extra", lock, busy, scramble,
                                      bands)
        # Not made immutable for airband: one such channel in a selection would
        # stop CHIRP from changing the others. set_memory() keeps it locked.
        return mem

    def set_memory(self, mem):
        slot = mem.number - 1
        if mem.empty:
            self._mmap.set(slot * RECORD, BLANK)
            return

        old = self.get_memory(mem.number)
        rec = bytearray(self._mmap.get(slot * RECORD, RECORD))
        # A channel from elsewhere over another one takes nothing from it.
        fresh = old.empty or (not mem.extra and old.freq != mem.freq)
        if fresh:
            rec = bytearray(BLANK)
            rec[12] = rec[13] = rec[15] = 0

        # Only what changed is stored, so a value CHIRP can't show survives.
        if fresh or mem.freq != old.freq:
            rec[0:4] = _raw_freq(mem.freq)
        if fresh or (mem.freq, mem.duplex, mem.offset) != \
                (old.freq, old.duplex, old.offset):
            if mem.duplex == "off":
                rec[4:8] = b"\xff" * 4
            elif mem.duplex == "split":
                rec[4:8] = _raw_freq(mem.offset)
            elif mem.duplex:
                rec[4:8] = _raw_freq(mem.freq + mem.offset *
                                     (1 if mem.duplex == "+" else -1))
            else:
                rec[4:8] = rec[0:4]

        for at, tone in zip((10, 8), chirp_common.split_tone_encode(mem)):
            if fresh or tone != _tone(bytes(rec[at:at + 2])):
                rec[at:at + 2] = _raw_tone(tone)

        if mem.mode == "Auto":
            rec[15] &= ~NARROW
            rec[19] = MODE_AUTO
        else:
            if mem.mode != "USB":
                rec[15] = rec[15] & ~NARROW | \
                    (NARROW if mem.mode.startswith("N") else 0)
            if fresh or _mode(rec, mem.freq) != mem.mode:
                rec[19] = MODE_USB if mem.mode == "USB" else \
                    MODE_AM if mem.mode.endswith("AM") else MODE_FM

        if fresh or mem.power != old.power:
            # Without a level, the lowest.
            level = min(POWER_LEVELS, key=lambda p: abs(
                float(p) - float(mem.power))) if mem.power else \
                POWER_LEVELS[-1]
            rec[14] = POWER_RAW[POWER_LEVELS.index(level)]

        rec[15] = rec[15] & ~SCAN | (0 if mem.skip else SCAN)
        if fresh or mem.name.rstrip() != old.name:
            name = mem.name.rstrip()[:12].encode("ascii", "replace")
            rec[20:32] = name.ljust(12, b"\xff")

        extra = {s.get_name(): s.value for s in mem.extra}
        for key, bit in (("tx_lock", TX_LOCK), ("busy_lock", BUSY_LOCK)):
            if key in extra:
                rec[15] = rec[15] & ~bit | (bit if bool(extra[key]) else 0)
        if "scramble" in extra and (fresh or int(extra["scramble"]) !=
                                    (rec[16] if rec[16] <= 8 else 0)):
            rec[16] = int(extra["scramble"])
        if "bands" in extra:
            rec[17:19] = struct.pack("<H", _bands_mask(str(extra["bands"])))
        if _is_airband(_freq(rec[0:4])) or _is_airband(_freq(rec[4:8])):
            rec[15] |= TX_LOCK

        self._mmap.set(slot * RECORD, bytes(rec))
