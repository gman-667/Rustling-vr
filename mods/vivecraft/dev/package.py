#!/usr/bin/env python3
"""Packs the mod as Starling opens a native mod: `vivecraft.hnmod`, a flat package (horizon-mod.toml,
Cargo.toml, src/, the licence), as `cargo horizon-mod build` would.

    python mods/vivecraft/dev/package.py [OUT]
"""
import pathlib
import sys
import zipfile

MOD = pathlib.Path(__file__).resolve().parents[1]
out = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else MOD / "vivecraft.hnmod"
files = ["horizon-mod.toml", "Cargo.toml", "COPYING.md"]
files += sorted(p.relative_to(MOD).as_posix() for p in (MOD / "src").rglob("*.rs"))
files += sorted(p.relative_to(MOD).as_posix() for p in (MOD / "assets").rglob("*") if p.is_file())
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for name in files:
        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        info.external_attr = 0o100644 << 16
        z.writestr(info, (MOD / name).read_bytes())
print(f"{out} ({len(files)} files, {out.stat().st_size} bytes)")
