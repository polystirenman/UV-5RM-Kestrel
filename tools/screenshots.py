"""Takes the README screenshots: boots the release firmware with demo data in
the emulator (screen_emu.py) and saves each screen as a PNG.

  screenshots.py FIRMWARE.BF APPS_DIR OUT_DIR [SATS.txt [SCENE ...]]

APPS_DIR holds 0-settings.app ... 8-fm-radio.app. SATS.txt is a satellite
list (firmware/tools/satpack/sats.txt format); without it the Satellite
screens are skipped. Building its table needs Rust (cargo). SCENE names
(main_single, spectrum, ...) take only those; see Scenes.ALL.

All data is made up: demo channels, demo signals, and a public demo position
(the Greenwich observatory). Nothing is read from a radio.
"""
import csv
import datetime
import io
import os
import subprocess
import sys
import tempfile

import screen_emu as emu

HERE = os.path.dirname(os.path.abspath(__file__))
SLOTS = {"settings": 0, "channels": 1, "locator": 2, "spectrum": 3, "bandsweep": 4,
         "rangecheck": 5, "satellite": 6, "scanner": 7, "fm": 8}

# Demo channels: (name, MHz, duplex, offset MHz, tone Hz, mode)
CHANNELS = [
    ("Calling", 145.500, "", 0, "", "FM"),
    ("Repeater", 145.600, "-", 0.6, "88.5", "FM"),
    ("70cm call", 433.500, "", 0, "", "FM"),
    ("PMR 1", 446.00625, "", 0, "", "NFM"),
    ("PMR 2", 446.01875, "", 0, "", "NFM"),
    ("Airband", 118.100, "", 0, "", "AM"),
    ("Marine 16", 156.800, "", 0, "", "FM"),
    ("ISS voice", 145.800, "", 0, "", "FM"),
    ("UHF rpt", 439.050, "-", 7.6, "88.5", "FM"),
    ("Simplex", 145.550, "", 0, "", "FM"),
]

# Demo signals: (Hz, half width Hz, dBm)
SIGNALS = [
    (144_800_000, 6_000, -86), (145_212_500, 5_000, -99), (145_350_000, 6_000, -92),
    (145_500_000, 6_000, -78), (145_600_000, 6_000, -68), (145_800_000, 6_000, -88),
    (146_050_000, 6_000, -95), (151_625_000, 6_000, -90), (156_800_000, 6_000, -76),
    (160_650_000, 6_000, -97), (433_500_000, 6_000, -80), (439_500_000, 6_000, -88),
]

# For the spectrum's waterfall: the same band with traffic that comes and goes.
TRAFFIC = [
    (144_800_000, 6_000, -86, 7, 1.2, 0), (145_212_500, 5_000, -99, 19, 9, 4),
    (145_350_000, 6_000, -92, 17, 7, 6), (145_500_000, 6_000, -78, 11, 6, 0),
    (145_600_000, 6_000, -68, 23, 14, 2), (145_800_000, 6_000, -88, 13, 4, 8),
    (146_050_000, 6_000, -95, 29, 10, 15), (145_975_000, 6_000, -97, 31, 6, 20),
]


def decrypt_bf(path):
    """The firmware image inside a .BF file (wrap_bf.py's cipher)."""
    src = open(os.path.join(HERE, "wrap_bf.py")).read()
    env = {}
    exec(src[:src.index("image_path, out_path")], env)
    raw = open(path, "rb").read()
    n = int.from_bytes(raw[1:5], "big")
    return env["crypt"](raw[16:16 + n])


def channel_records():
    rows = io.StringIO()
    w = csv.writer(rows)
    w.writerow(["Location", "Name", "Frequency", "Duplex", "Offset", "Tone", "rToneFreq",
                "cToneFreq", "DtcsCode", "DtcsPolarity", "Mode", "TStep", "Skip", "Power", "Comment"])
    for i, (name, mhz, dup, off, tone, mode) in enumerate(CHANNELS, 1):
        w.writerow([i, name, f"{mhz:.6f}", dup, f"{off:.6f}", "Tone" if tone else "",
                    tone or "88.5", "88.5", "023", "NN", mode, "12.50", "", "High", ""])
    with tempfile.TemporaryDirectory() as t:
        src, out = os.path.join(t, "demo.csv"), os.path.join(t, "demo.bin")
        open(src, "w").write(rows.getvalue())
        subprocess.run([sys.executable, os.path.join(HERE, "csv2channels.py"), src, out],
                       check=True, capture_output=True)
        return open(out, "rb").read()


def sat_table(sats_txt):
    push = os.path.join(HERE, "..", "firmware", "tools", "push_sat.py")
    with tempfile.TemporaryDirectory() as t:
        out = os.path.join(t, "sats.bin")
        subprocess.run([sys.executable, push, sats_txt, "NONE", "--build-only", out],
                       check=True, capture_output=True)
        return open(out, "rb").read()


def sat_date(sats_txt):
    """Two days after the newest TLE epoch, as DDMMYY."""
    newest = None
    for line in open(sats_txt):
        parts = line.strip().split("|")
        if len(parts) >= 7:
            ep = parts[5][18:32]
            d = datetime.date(2000 + int(ep[:2]), 1, 1) + datetime.timedelta(days=float(ep[2:]) - 1)
            newest = max(newest, d) if newest else d
    return (newest + datetime.timedelta(days=2)).strftime("%d%m%y")


class Scenes:
    def __init__(self, image, apps_dir, sats_txt):
        self.image = image
        self.sats_txt = sats_txt
        self.sats = None
        r = emu.Radio(image)
        r.write_nor(0x0000, channel_records())
        for name in sorted(os.listdir(apps_dir)):
            if name.endswith(".app"):
                r.install_app(int(name.split("-")[0]), os.path.join(apps_dir, name))
        self.sats = sat_table(sats_txt) if sats_txt else None
        r.run_ms(2500)
        # Demo position, typed in as a user would: Settings, System, Lat / Lon.
        self.open_app(r, "settings")
        r.press("7", after_ms=500)
        for item, digits in (("2", "5147790"), ("3", "0000000")):
            r.press(item, after_ms=300)
            r.press("MENU", after_ms=300)
            r.press("MENU", after_ms=400)
            r.keys(digits, after_ms=150)
            r.press("MENU", after_ms=500)
        r.hold("EXIT", after_ms=1500)
        self.nor = bytes(r.nor.mem)

    def boot(self):
        r = emu.Radio(self.image, nor=self.nor)
        if self.sats:
            r.write_nor(0x194000, self.sats)
        r.run_ms(2500)
        # After power-on the receiver is only tuned on the first change, so
        # step the channel up and back.
        r.press("UP", after_ms=300)
        r.press("DOWN", after_ms=1200)
        return r

    @staticmethod
    def open_app(r, name):
        r.press("MENU", after_ms=400)
        for _ in range(SLOTS[name]):
            r.press("DOWN", after_ms=150)
        r.press("MENU", after_ms=1500)

    # --- main screen -------------------------------------------------------

    def main_single(self, r):
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def main_dual(self, r):
        r.press("UP", after_ms=500)          # channel 2, the repeater
        r.hold("7", after_ms=1500)           # dual watch on
        r.run_ms(3000)                       # let the toast go
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def squelch(self, r):
        r.rf.signals = SIGNALS
        r.run_ms(800)
        r.hold("0", after_ms=1500)

    def theme(self, r):
        for _ in range(4):                   # # 4 four times: amber
            r.press("#", after_ms=200)
            r.press("4", after_ms=300)
        r.run_ms(3000)
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def app_list(self, r):
        r.press("MENU", after_ms=800)

    # --- apps --------------------------------------------------------------

    def settings(self, r):
        self.open_app(r, "settings")
        r.press("2", after_ms=300)
        r.press("MENU", after_ms=300)
        r.press("MENU", after_ms=800)

    def channels(self, r):
        self.open_app(r, "channels")
        r.press("DOWN", after_ms=600)

    def locator(self, r):
        self.open_app(r, "locator")
        r.press("MENU", after_ms=800)        # edit TO
        r.press("#", after_ms=400)           # as latitude / longitude
        r.keys("417148" "0727272", after_ms=120)
        r.press("DOWN", after_ms=400)        # west
        r.press("MENU", after_ms=1500)

    def spectrum(self, r):
        r.rf.signals = TRAFFIC
        self.open_app(r, "spectrum")
        r.run_ms(70000)                      # fills the waterfall

    def bandsweep(self, r):
        r.rf.signals = SIGNALS
        self.open_app(r, "bandsweep")
        r.run_ms(25000)

    def rangecheck(self, r):
        self.open_app(r, "rangecheck")
        r.run_ms(1000)

    def satellite(self, r):
        self.open_app(r, "satellite")
        r.keys(sat_date(self.sats_txt), after_ms=150)
        r.press("MENU", after_ms=400)
        r.keys("142600", after_ms=150)       # during a pass
        r.press("MENU", after_ms=12000)

    def satellite_track(self, r):
        self.satellite(r)
        r.press("MENU", after_ms=6000)

    def scanner(self, r):
        r.rf.signals = SIGNALS
        self.open_app(r, "scanner")
        r.press("MENU", after_ms=200)
        held = 0
        for _ in range(150):                 # until it stops on a signal
            r.run_ms(200)
            f = r.rf.freq_hz()
            held = held + 1 if any(abs(f - hz) <= w for hz, w, _ in SIGNALS) else 0
            if held >= 6:
                break

    def fm(self, r):
        self.open_app(r, "fm")
        r.keys("1011", after_ms=200)
        r.run_ms(2500)

    ALL = ["main_single", "main_dual", "squelch", "theme", "app_list", "settings", "channels",
           "locator", "spectrum", "bandsweep", "rangecheck", "satellite", "satellite_track",
           "scanner", "fm"]


def main():
    bf, apps_dir, out = sys.argv[1:4]
    sats = sys.argv[4] if len(sys.argv) > 4 else None
    only = sys.argv[5:] if len(sys.argv) > 5 else None
    os.makedirs(out, exist_ok=True)
    with tempfile.TemporaryDirectory() as t:
        image = os.path.join(t, "image.bin")
        open(image, "wb").write(decrypt_bf(bf))
        sc = Scenes(image, apps_dir, sats)
        for name in only or Scenes.ALL:
            if name.startswith("satellite") and not sats:
                continue
            r = sc.boot()
            getattr(sc, name)(r)
            path = os.path.join(out, name.replace("_", "-") + ".png")
            r.save_png(path)
            print("wrote", path)


if __name__ == "__main__":
    main()
