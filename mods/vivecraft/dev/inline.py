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
    "crates/horizon-client/src/game/interface/pad/mod.rs",
    "crates/horizon-client/src/game/interface/level_sounds.rs",
    "crates/horizon-client/src/game/network/remote/use_item.rs",
    "crates/horizon-client/src/game/network/lan_actions/packets.rs",
    "crates/horizon-client/src/game/items/projectile_spawned.rs",
    "crates/horizon-client/src/game/items/trident.rs",
]
# The mixins of horizon-mod.toml, as the tool leaves them: after this line, this.
AFTER = {
    "hud": ("crates/horizon-client/src/game.rs", "        self.draw_imports(&mut batch);\n",
            "        self.vivecraft_publish_screen();\n"
            "        self.draw_vivecraft_radial(&mut batch, size);\n"),
    "tick": ("crates/horizon-client/src/game/network/remote/mod.rs", "        self.sync_player_body();\n",
             "        self.vivecraft_trackers_tick();\n"),
    "register": ("crates/horizon-client/src/game/interface/player_hooks.rs", "pub(crate) fn register() {\n",
                 "    crate::game::fnr_vivecraft_xr::register();\n"),
    "arc": ("crates/horizon-client/src/game.rs",
            "            &mut world_geometry,\n            &mut entities,\n        );\n",
            "        self.draw_vivecraft_teleport_arc(&mut world_geometry, title);\n"),
    # RETURN, written as a return at the top: the same look.
    "use_look": ("crates/horizon-client/src/game/network/remote/use_item.rs",
                 "    fn use_rotation(&self, hand: Hand) -> (f32, f32) {\n",
                 "        if let Some(look) = self.vivecraft_right_click_look(matches!(hand, Hand::Off)) {\n"
                 "            return look;\n        }\n"),
    "look": ("crates/horizon-client/src/game.rs", "    fn interaction_rotation(&self) -> (f32, f32) {\n",
             "        if let Some(look) = self.vivecraft_look() {\n            return look;\n        }\n"),
    # RETURN, written as a return at the top (Some only with reverseHands).
    "aim": ("crates/horizon-client/src/game.rs", "    fn xr_aim(&self) -> Option<([f64; 3], [f64; 3])> {\n",
            "        if let Some(aim) = self.vivecraft_main_aim() {\n            return aim;\n        }\n"),
    "face": ("crates/horizon-client/src/game/interface/pad/mod.rs",
             "    pub(super) fn pad_look(&mut self, seconds: f32) {\n",
             "        if self.vivecraft_face_look() {\n            return;\n        }\n"),
    # RETURN on mod_movement_keys, written at its one caller.
    "move": ("crates/horizon-client/src/game/network/remote/mod.rs",
             "        let keys = self.mod_movement_keys(keys);\n",
             "        let keys = self.vivecraft_movement_keys(keys);\n"),
    "pad": ("crates/horizon-client/src/game/interface/pad/mod.rs",
            "            PadState::default()\n        };\n",
            "        let hardware = self.vivecraft_reversed_pad(hardware);\n"),
    "pause": ("crates/horizon-client/src/game/interface/player_hooks.rs", "pub(crate) fn register() {\n",
              "    crate::game::fnr_vivecraft_pause::register();\n"),
    "level_event": ("crates/horizon-client/src/game.rs", "        self.lan_record_events(&events);\n",
                    "        self.vivecraft_level_events(&events);\n"),
    "level_sound": ("crates/horizon-client/src/game/interface/level_sounds.rs",
                    "    pub(super) fn play_client_level_sound(&mut self, mut sound: LevelSound<'_>, seed: i64) {\n",
                    "        self.vivecraft_level_sound(sound.name, sound.at);\n"),
    "local_sound": ("crates/horizon-client/src/game/interface/level_sounds.rs",
                    "    pub(super) fn play_client_local_sound(&mut self, sound: LevelSound<'_>) {\n",
                    "        self.vivecraft_level_sound(sound.name, sound.at);\n"),
    "net_receive": ("crates/horizon-client/src/game/network/remote/mod.rs",
                    "    pub(in crate::game) fn apply_packet(&mut self, packet: C) -> Result<()> {\n",
                    "        self.vivecraft_client_packet(&packet);\n"),
    "net_send": ("crates/horizon-client/src/game/network/remote/mod.rs",
                 "    pub(super) fn send_play(&self, packet: S) -> bool {\n",
                 "        self.vivecraft_packet_sending(&packet);\n"),
    "net_tick": ("crates/horizon-client/src/game/network/remote/mod.rs",
                 "        let result = self.tick_local_player(entity_collisions, pushed, sprint_window);\n",
                 "        self.vivecraft_network_tick();\n"),
    "vive_server": ("crates/horizon-client/src/game/network/lan_actions/packets.rs",
                    "    pub(in crate::game) fn lan_guest_packet(&mut self, conn: u32, packet: S) {\n",
                    "        self.vivecraft_guest_packet(conn, &packet);\n"),
    # MODIFY_ARG on add_projectile's argument, written as a rebinding at the top.
    "vive_aim": ("crates/horizon-client/src/game/items/projectile_spawned.rs",
                 "    pub(super) fn spawn_projectile(&mut self, projectile: Projectile, stack: &ItemStack) -> u32 {\n",
                 "        let projectile = self.vivecraft_aim_projectile(projectile);\n"),
    # MODIFY_VARIABLE on the game's roomscale offset (declared only for the Quest's VR build).
    "room": ("crates/horizon-client/src/game/network/remote/mod.rs",
             "            .filter(|[x, z]| x * x + z * z > 1e-6 && !self.keys.held(Action::Sneak));\n",
             "        #[cfg(all(target_os = \"android\", feature = \"xr\"))]\n"
             "        let room = self.vivecraft_game_room_move(room);\n"),
    # AFTER_CALL on the push of the thrown trident (the next line follows it at once).
    "vive_trident": ("crates/horizon-client/src/game/items/trident.rs",
                     "        self.player_projectile_shot();\n",
                     "        self.vivecraft_aim_trident();\n"),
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
