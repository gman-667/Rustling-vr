# VR bug sweep (2026-12-13, no headset)

Base: `191a074ac2` on `vivecraft-hnmod` plus this sweep's uncommitted edits (logged in `Chatgptedits.md`
under "2026-12-13 (Claude: VR bug sweep)"). Sources: the Quest logs `vr-capture/run10.log` and `run11.log`, and a
read of the VR code paths against Vivecraft_118 (`vivecraft-ref`). Type-checked with `vr_check.py`; not built,
not run in the headset.

## What the logs show

run10 (02:41-02:59) and run11 (03:37-03:48) were both taken before `ab498d7106` (menus without controller
mode) and `191a074ac2` (the new layout), so several items are already fixed by those commits.

| # | Log line(s) | What it means | State |
|---|---|---|---|
| L1 | `shader pack ComplementaryReimagined_r5.10.1.zip: 4 programs did not load (gbuffers_line gbuffers_terrain gbuffers_textured gbuffers_basic); terrain draws with none`, with `program/gbuffers_basic.glsl:147: Unknown variable: vaPosition` and `<horizon>:1: Entry point main at Vertex is invalid: Multiple bindings at location 8 are present` (7 for gbuffers_textured) | With Complementary on, terrain, lines, particles/textured and "basic" draws get no pack program: the world draws without the pack's lighting. Both runs, every load. | **Open** (O1). In `crates/horizon-shaders` (the GLSL translator), not the VR code. |
| L2 | `eye size 6192x6624 (... render scale 9.00)` | optionsvr.txt had renderScaleFactor 9. | Fixed (optionsvr.txt reset; eye size follows the runtime's 1680x1760). |
| L3 | `the world draws at 672x704 in each 1680x1760 eye (40% ...)` | Shader pack Auto capped at the phone's 40%. | Fixed in `1cffeada7c` (85% on the headset). |
| L4 | `input mode KeyboardMouse -> Pad` / `Pad -> KeyboardMouse` on every trigger click | The Quest also reports the Touch controllers as an Android pad. | Fixed in `ab498d7106`. |
| L5 | `pointer [Left(false)] (world true ...)` then `attack start from ... remote/mod.rs` in the same 50 ms | The trigger that clicked "Back to Game" attacked in the world. | Fixed in `ab498d7106` (`held_over`). |
| L6 | `attack held: ... on ground false` | Mining at 1/5 speed while standing. | Fixed (setPosRaw room move); confirmed by the user. Its trace logs removed in this sweep. |
| L7 | `WolfyBoi2000 moved wrongly!` x17 (run10 only) | The integrated server rejecting the old roomscale collision move. | Fixed with L6 (none in run11). Re-check on the headset. |
| L8 | `Vivecraft: radial menu: key.chat: NotGameplay { key: "key.chat" }` x3 | The radial menu's default Chat button did nothing. | **Fixed** in this sweep (F2). |
| L9 | `Horizon: resuming the sound output: A backend-specific error has occurred: InvalidState` | Once, after the headset was taken off for 32 s. | **Open** (O6): unknown whether sound came back. |
| L10 | `Horizon: N ms between two movement packets` (1.4 s .. 32 s) | Each one follows a pause screen or the headset off (single player stops ticking): expected. | Not a bug. |
| L11 | `Error while loading the narrator: Unsupported platform android`, `cannot be locked (os error 38)`, wgpu downlevel warnings, `shader defaults or zero: heavyFog ...`, `BIOME_ICE_CAVES names no biome` | Known platform/pack noise. | Not VR bugs. |

No Rust panics, no wgpu validation errors outside the shader pack, no `eye_buffers_off` / out of memory.

## Fixed in this sweep

| # | Bug | File(s) |
|---|---|---|
| F1 | Diagnostic logs for the confirmed on-ground and block-breaking fixes removed: the `GroundTrace` ("on ground: ...", a mutex and a Vec push at five steps of every tick), "attack held" (twice a second, ran `destroy_progress` for the log), "attack start from" (`#[track_caller]`), "startDestroyBlock (hand swing)" and "attack pressed" (each press; same diagnosis). | `mods/vivecraft/src/game/body.rs`, `network.rs`, `trackers.rs`; `crates/horizon-client/src/game/network/remote/interaction_actions.rs` |
| F2 | Radial menu "Chat" (a default radial item) did nothing: `click_mapping` refuses `key.chat` (a multiplayer mapping). Now opens the chat screen as vanilla's key does (`key.command` with "/"). | `mods/vivecraft/src/game/radial.rs` |
| F3 | Single player: touch interaction (InteractTracker: doors, buttons, levers, note blocks, entities by hand), the swing's use on a block, the bow's draw and the food by the mouth never used anything: `vr_hands_use` returned false with no server connection, and single player has none. Now the window's own `use_with_hand` runs at the same target. | `mods/vivecraft/src/game/hands.rs` |
| F4 | Single player: the backpack tracker's and InteractTracker's swap with the off hand did nothing (`remote_swap_pressed` only counts for a server). Now the F key's local swap (`own_swap_hands`, made `pub(in crate::game)`). | `mods/vivecraft/src/game/hands.rs`, `crates/horizon-client/src/game/interface/play_keys.rs` |
| F5 | The physical keyboard (Vivecraft's default keyboard) didn't take the triggers and grips: typing on it in the world also attacked (right trigger), used (left trigger) and stepped the hotbar (grips). Vivecraft's keyboard action set is on for both keyboards; now `overlay_up` and the `pad` mixin's "taken" count it as the flat one. | `mods/vivecraft/src/game/view.rs` (`vivecraft_physical_keyboard_shown`), `xr.rs`, `movement.rs` |
| F6 | One `VRSettings` clone less per frame in the radial frame (the keyboard's copy is the moved one). | `mods/vivecraft/src/game/radial.rs` |

## Still open, ranked by how much a player would notice

1. **O1 Complementary's terrain programs fail on the Quest** (L1). The world draws without the pack on terrain:
   it looks like "shaders half on". Two separate translator errors: `vaPosition` undeclared in
   `gbuffers_basic.glsl:147` (the pack's core-profile path: the translator maps `vaPosition` only where it
   declared it), and two vertex inputs given the same `location` (8, and 7 for textured) in the generated
   preamble. Guess: not VR-specific (check the same pack on the phone). Owner: `crates/horizon-shaders/src/translate`.
2. **O2 Untested new layout** (left trigger use, B teleport, A radial, held-over buttons, menus without pad mode):
   all of `ab498d7106` and `191a074ac2` is type-checked only. See the checklist.
3. **O3 Off-hand interact doesn't take the left grip.** InteractTracker binds both trigger and grip of a hand
   (contextual set); the VR layer's `overlay_up` is one flag and only the main hand's ownership is in it, so with
   the off hand in a door/lever/mob the left grip still steps the hotbar back (the left trigger is let go
   correctly by the `pad` mixin). Fix needs a per-hand `ext` answer (`overlay_up(hand)`) in horizon-xr.
4. **O4 The grips step the hotbar while Jump Boots' `keyClimbeyJump` is on**, and the ≡ menu button still pauses
   when it would only close the radial/keyboard (it is the VR layer's Start, not `keyMenuButton`). Same `ext` gap.
5. **O5 Other players' VR bodies and your own body** are not drawn (UBERPACKET arrives, nothing renders it).
6. **O6 Sound after taking the headset off** (L9): one `InvalidState` on resume. Unknown if audio stays silent.
7. **O7 Server-side Vivecraft patches missing**: trident loyalty returns to the eyes, fishing bobber not from the
   hand, enderman stare by the headset; AimFix for LAN guests.
8. **O8 Handheld camera**: the radial's camera buttons log "not ported".
9. **O9 Small per-frame costs left**: about five `VRSettings` clones a frame (xr.rs `read_settings`, view.rs,
   events.rs, radial.rs), the last chat line cloned each frame (events.rs), the fishing hook's JSON status built
   each frame while fishing (events.rs `hook_status`), `format!` of the interact target each tick (hands.rs). None
   is large next to the eyes' draw; worth a pass if the CPU frame time is tight.
10. **O10 Flat keyboard / physical keyboard on a screen**: the laser's trigger click also reaches the open screen
    while the keyboard has it (Vivecraft gives the keyboard set priority). Guess: rarely matters (the keyboard sits
    under the screen).

Checked and found right (no change): the B teleport / B fallback walk / Y menu / A radial / X inventory indices in
both hand orders (radial.rs `vivecraft_order`, teleport.rs `hands`, movement.rs `button_hand`, horizon-xr
`pause_button`); the reversed `pad` mixin (right trigger use, left attack, A inventory, X radial, Y teleport, B
pause); the left trigger let go for radial/keyboard/interact/claws; buttons held over a menu <-> world change; the
server-side `vivecraft:data` handler (its `unwrap`s are guarded by the same lock's `contains_key`); the teleport
tracker's activity (Vivecraft has no climb check either); indexing in the trackers' glue.

## On-headset test checklist

Single player unless noted; standing, default VR settings.

1. Load a world with Complementary on: does terrain get the pack (shadows, lighting)? Note if `programs did not
   load` is still in the log (O1).
2. Hold the right trigger on dirt: breaks at normal speed; let go and swing the hand at it: keeps breaking.
3. Left trigger at the ground with a block: places; held: places repeatedly; on a door: opens.
4. Touch a door/lever/button with the hand and pull the trigger (F3): it opens/flips. Hit a mob by swinging.
5. Bow: draw and shoot (F3, single player). Eat food by bringing it to the mouth.
6. Reach over the shoulder with the off hand (backpack) holding an item: it swaps to the off hand (F4).
7. B held: arc from the left hand, release teleports. With "force free move" on: B walks forward.
8. A: radial opens; press Chat (F2): the chat opens with the keyboard. Esc via Y closes it.
9. Long-press Y: physical keyboard; type with the triggers: no swing/attack/place while typing, grips don't
   change the hotbar (F5).
10. X: inventory; X again closes it. A on a slot: right click. The trigger that clicked "Back to Game" doesn't
    attack.
11. Y short press in the world: pause menu. With the radial open: Y only closes the radial.
12. Reverse hands on: right trigger uses, left attacks, Y teleports, X radial, A inventory, B pause; the left
    hand points on menus.
13. Seated mode on: stick walks, the trigger keeps breaking only while held.
14. On a server (LAN or a Vivecraft server): steps 2-7 again; "VR: name" line appears.
15. Take the headset off for 30 s and put it back: sound still plays (O6).
