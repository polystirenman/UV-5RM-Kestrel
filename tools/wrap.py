"""Wrap a raw image as a one-region .BF with wrap_bf.py's crypt; first proves the
crypt by re-wrapping existing .BF files and getting them back byte for byte.
  wrap.py IMAGE.bin OUT.BF REFERENCE.BF [...]"""
import struct, sys
import os
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "wrap_bf.py")).read()
exec(src[:src.index("image_path, out_path")])
image_path, out_path, *refs = sys.argv[1:]
for r in refs:
    raw = open(r, "rb").read()
    _, n, _ = struct.unpack(">BLL", raw[:9])
    img = crypt(raw[16:16 + n])
    rewrap = struct.pack(">BLL", 1, len(img), 0) + b"\0" * 7 + crypt(img)
    assert rewrap == raw, r
print("crypt verified on", len(refs), "existing .BF files")
image = open(image_path, "rb").read()
assert len(image) <= 60 * 1024, len(image)
sp, reset = struct.unpack("<II", image[:8])
assert 0x20000000 < sp <= 0x20004000 and 0x08001000 < reset < 0x08010000 and reset & 1
open(out_path, "wb").write(struct.pack(">BLL", 1, len(image), 0) + b"\0" * 7 + crypt(image))
print(f"wrote {out_path}: image {len(image)} bytes")
