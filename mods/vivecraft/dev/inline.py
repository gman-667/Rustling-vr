#!/usr/bin/env python3
"""Developer builds without horizon-mixins: puts the mod into this checkout as Starling's native build
would (its support modules into the game module, its three mixins at their places, its crate as a
dependency of the game), so `cargo ndk check` or `build_apk.py --vr` builds the game with Vivecraft.
`revert` puts every file back as it was. Never commit while it is applied.

    python mods/vivecraft/dev/inline.py apply|revert
"""
import pathlib
import shutil
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[3]
MOD = ROOT / "mods/vivecraft"
WORK = ROOT / "target/vivecraft-inline"
BACKUP = WORK / "backup"
TOUCHED = [
    "Cargo.lock",
    "crates/horizon-client/Cargo.toml",
    "crates/horizon-client/src/game.rs",
    "crates/horizon-client/src/game/network/remote/mod.rs",
    "crates/horizon-client/src/game/interface/player_hooks.rs",
]
# The mixins of horizon-mod.toml, as the tool leaves them: after this line, this.
AFTER = {
    "hud": ("crates/horizon-client/src/game.rs", "        self.draw_imports(&mut batch);\n",
            "        self.draw_vivecraft_radial(&mut batch, size);\n"),
    "tick": ("crates/horizon-client/src/game/network/remote/mod.rs", "        self.sync_player_body();\n",
             "        self.vivecraft_trackers_tick();\n"),
    "register": ("crates/horizon-client/src/game/interface/player_hooks.rs", "pub(crate) fn register() {\n",
                 "    crate::game::fnr_vivecraft_xr::register();\n"),
    "arc": ("crates/horizon-client/src/game.rs",
            "            &mut world_geometry,\n            &mut entities,\n        );\n",
            "        self.draw_vivecraft_teleport_arc(&mut world_geometry, title);\n"),
    # RETURN, written as a return at the top: the same look.
    "look": ("crates/horizon-client/src/game.rs", "    fn interaction_rotation(&self) -> (f32, f32) {\n",
             "        if let Some(look) = self.vivecraft_bow_look() {\n            return look;\n        }\n"),
}


def apply():
    if BACKUP.exists():
        sys.exit("already applied: run revert first")
    manifest = tomllib.loads((MOD / "horizon-mod.toml").read_text())
    rows = {row["id"] for row in manifest["native"]["mixin"]}
    if rows != set(AFTER):
        sys.exit(f"horizon-mod.toml's mixins changed ({sorted(rows)}): update AFTER")
    BACKUP.mkdir(parents=True)
    for name in TOUCHED:
        (BACKUP / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / name, BACKUP / name)
    # The crate, its SDK dependency pointed at the workspace's own horizon-mod-api.
    crate = WORK / "crate"
    shutil.rmtree(crate, ignore_errors=True)
    shutil.copytree(MOD, crate, ignore=shutil.ignore_patterns("target", ".horizon", "dev", "*.hnmod"))
    cargo = (crate / "Cargo.toml").read_text().replace(
        '{ path = ".horizon/sdk/api/crates/horizon-mod-api" }',
        "{ path = " + repr((ROOT / "crates/horizon-mod-api").as_posix()).replace("'", '"') + " }")
    (crate / "Cargo.toml").write_text(cargo)
    client = ROOT / "crates/horizon-client/Cargo.toml"
    text = client.read_text()
    dep = "mod-vivecraft = { path = " + repr(crate.as_posix()).replace("'", '"') + ", optional = true }\n"
    text = text.replace("[dependencies]\n", "[dependencies]\n" + dep, 1)
    text = text.replace('xr = ["dep:horizon-xr"]', 'xr = ["dep:horizon-xr", "dep:mod-vivecraft"]')
    client.write_text(text)
    game = ROOT / "crates/horizon-client/src/game.rs"
    lines = []
    for module in manifest["native"]["module"]:
        path = (MOD / module["source"]).as_posix()
        lines.append(f'#[path = "{path}"]\npub(crate) mod {module["name"]};\n')
    game.write_text(game.read_text() + "\n// mods/vivecraft/dev/inline.py\n" + "".join(lines))
    for row, (name, at, add) in AFTER.items():
        path = ROOT / name
        text = path.read_text(encoding="utf-8")
        if text.count(at) != 1:
            sys.exit(f"{row}: {name} has {text.count(at)} of {at.strip()!r}")
        path.write_text(text.replace(at, at + add), encoding="utf-8")
    print("applied; run `python mods/vivecraft/dev/inline.py revert` when done")


def revert():
    if not BACKUP.exists():
        sys.exit("not applied")
    for name in TOUCHED:
        shutil.copy2(BACKUP / name, ROOT / name)
    shutil.rmtree(BACKUP)
    print("reverted")


{"apply": apply, "revert": revert}[sys.argv[1]]()
