# Vivecraft port status (audit vs Vivecraft_118)

First audited 2026-12-10 at `d578a4cf0e`. Updated 2026-12-12 on branch `vivecraft-hnmod` at `5284d317c2` plus the
uncommitted Climb Claws / menu button / single-player batch (see the end of `Chatgptedits.md`). The source is
`github.com/jrbudda/Vivecraft_118` (clone in `C:\Users\Just_\Projects\vivecraft-ref`: `src/VR/org/vivecraft/**` and the
vanilla patches in `patches/VR/net/minecraft/**`). "Done" means the Rust exists and the game calls it (`src/game/*.rs`
through the mixins in `horizon-mod.toml`) and `vr_check.py` type-checks it. It does not mean it was tested in the headset;
most of the 2026-12-10..12 work has not been.

States:
- **Done**: ported and wired into the game.
- **Ported-not-wired**: the Rust exists, but nothing calls it, or it gets constant or fake input.
- **Partial**: wired, but a meaningful part is missing or a Starling stand-in behaves differently.
- **Missing**: no Rust equivalent.
- **N/A**: no meaning on a standalone Quest (desktop mirror, OpenVR/Oculus SDK backends, Forge/OptiFine plumbing).

Paths are relative to `mods/vivecraft/` unless they start with `crates/`.

How the pieces fit: `crates/horizon-xr` is the VR runtime (OpenXR session, poses, the controller-to-pad mapping, snap and
smooth turn, the room anchor, the menu laser, the title-screen window and menu room). The mod reaches it through
`horizon_xr::ext::Extension` (`src/game/xr.rs`), which gets the buttons on menus and in the world. `crates/horizon-client-render`
draws the eyes at the headset's eye size, the GUI and radial quads (`gfx/xr_gui.rs`), the hands on the controllers
(`gfx/xr_hand.rs`), the crosshair/shadow/blackout/post effects (`gfx/xr_marks.rs`) and the spyglass lenses (`gfx/xr_scope.rs`).
Single player has no server connection in Starling: its integrated server runs inside the window's `Game`. `src/game/network.rs`
loops the host's `vivecraft:data` packets to that server's handler, so single player is a Vivecraft server as in Vivecraft.

### The real Vive wand on the menus (copy it yourself)

The controllers on the menus can be SteamVR's own HTC Vive wand model (`crates/horizon-xr/src/vive.rs`), with its trigger,
grips, trackpad and buttons moving with the Quest controller. Valve's model is not included in the repo or the APK, for
licensing reasons: copy it from your own SteamVR install. Without it the built-in original wand (`wand.rs`) is drawn, and
the log says `Starling VR: no Vive controller model at <path>, drawing the built-in wand`.

1. On the PC, find `C:\Program Files (x86)\Steam\steamapps\common\SteamVR\resources\rendermodels\vr_controller_vive_1_5`
   (the `.obj`, `.mtl`, `.png` and `.json` files in it are what is read; the older `vive_controller` folder is accepted too).
2. Push the folder to the Quest's Starling folder:
   `adb push "C:\Program Files (x86)\Steam\steamapps\common\SteamVR\resources\rendermodels\vr_controller_vive_1_5" /sdcard/Starling/controllers/vr_controller_vive_1_5`
   (if `adb push` nests it as `.../vr_controller_vive_1_5/vr_controller_vive_1_5`, move the files up one level; `body.obj`
   must be at `/sdcard/Starling/controllers/vr_controller_vive_1_5/body.obj`). Also looked for under the game folder in use
   and the app's own files (`controllers/vr_controller_vive_1_5` or `controllers/vive_controller`).
3. Restart Starling. The log says `Starling VR: Vive controller model from <path>` when it is drawn.

---

## 1. Gameplay trackers (`org.vivecraft.gameplay.trackers`, `VRPlayer`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Tracker base / tick order | `Tracker`, `VRPlayer.tick/trackers` | Done | `src/gameplay/trackers/mod.rs`, `src/game/trackers.rs`, mixin `tick` | Trackers run once a client tick just before the move instead of at the end of `aiStep` (same one-tick lag). |
| Climbing (ladders/vines by hand, Climb Claws) | `ClimbTracker` | Done | `climb_tracker.rs`, `src/game/body.rs` | Claws recognised from the item's `custom_name`/`unbreakable` (Guess: 1.21's components for 1.18's `display.Name`/`Unbreakable`). `keyClimbeyGrab` = trigger or grip per hand. No-gravity is an attribute modifier. Claws need `serverAllowsClimbey` (single player: yes; other servers: their CLIMBING). |
| Roomscale jump, Jump Boots | `JumpTracker` | Partial | `jump_tracker.rs`, `body.rs` | Boots recognised (`armor[3]`), `keyClimbeyJump` = both grips. `snapRoomOriginToPlayerEntity`/`setRoomOrigin` are no-ops (the room origin is horizon-xr's). The grips still also step the hotbar while the jump binding is enabled (no action-set priority there). |
| Run in place | `RunTracker` | Done | `run_tracker.rs`, `body.rs` | n/a |
| Roomscale sneak | `SneakTracker` | Done | `sneak_tracker.rs`, `body.rs` | horizon-xr's own detector is off while the mod is set. |
| Roomscale swim | `SwimTracker` | Done | `swim_tracker.rs`, `body.rs` | n/a |
| Roomscale crawl | `CrawlTracker` | Done | `crawl_tracker.rs`, `body.rs`, `network.rs` | `serverAllowsCrawling` and CRAWL come from the server. |
| Swing attack / mining by hand | `SwingTracker` | Done | `swing_tracker.rs`, `src/game/hands.rs` | On a server through the `remote_*` calls; in single player (no connection) through local twins (`local_start_destroy_block`/`local_continue_attack`/`local_set_destroy_delay` in `items/hand.rs`, `attack_mob` for hits). `blockDust` and the dig-sound reset are no-ops, as in 1.18. |
| Held trigger keeps the break (standing) | `Minecraft.continueAttack` patch | Done | `interaction_actions.rs` (`KEEP_BREAK_ON_RELEASE`), `first_person.rs` (`keep_destroy_on_release`) | Both paths: server (`remote_continue_attack`) and single player (`Clicks::continue_attack`). |
| Interact by touch | `InteractTracker` | Done | `interact_tracker.rs`, `hands.rs` | The usable block/item lists are guessed by name. The bucket aim override is not wired. |
| Hotbar touch on wrist/hand | `MCVR.processHotbar`, `Gui` patch | Done | `hands.rs::hotbar_touch`, `events.rs` | Honours `vrTouchHotbar`, seated, claw climbing; the touched slot is framed on the HUD. |
| Roomscale bow | `BowTracker` | Done | `bow_tracker.rs`, `hands.rs`, mixin `look` | DRAW goes to the server (single player too). |
| Eat/drink by mouth | `EatingTracker` | Done | `eating_tracker.rs`, `hands.rs` | n/a |
| Backpack | `BackpackTracker` | Done | `backpack_tracker.rs`, `hands.rs` | Claws check wired. |
| Teleport (arc, limits, fallback, toggle) | `TeleportTracker`, `VRMovementStyle` | Done | `teleport_tracker.rs`, `src/game/teleport.rs`, mixin `arc` | The server's limits/overrides apply. Single player supports teleport again (the loopback answers VERSION). The arc ignores interaction shapes and the world border. |
| Rowing / horse / vehicle rotation | `RowTracker`, `HorseTracker`, `VehicleTracker` | Done | `src/game/vehicles.rs` | `HorseTracker` is inactive in Vivecraft too. |
| Spyglass at the eye | `TelescopeTracker` + SCOPEL/SCOPER | Done | `vehicles.rs`, `crates/horizon-client-render/src/gfx/xr_scope.rs` | n/a |
| Handheld screenshot camera | `CameraTracker`, `VRHotkeys` | Ported-not-wired | `camera_tracker.rs` | No camera model, render pass or screenshot; the radial items only log. |
| VRPlayer room/world bookkeeping | `VRPlayer` (worldScale, room origin) | Done | `xr.rs` (`world_scale`, `camera_y`), horizon-xr anchor | worldScale follows a server's override. |

## 2. Screen handlers and GUI (`gameplay.screenhandlers`, `gui`, `gui.framework`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| GUI quad placement per screen kind | `GuiHandler.onScreenChanged/applyGUIModelView` | Done | `gui_handler.rs`, `xr.rs`, `crates/horizon-xr/src/ext.rs` (`set_screen`) | Chat, book/sign, a block's container over its block, credits; title screens use the same placement. |
| HUD on wrist / hand / head, occlusion | `GuiHandler` HUDLock, `hudOcclusion` | Done | `gui_handler.rs`, `xr.rs`, `xr_gui.rs` | `seatedHudAltMode` unverified. |
| Laser and the GUI action set | `GuiHandler.processGui`, `/actions/gui` | Done | `xr.rs::gui_cursor`, `crates/horizon-xr/src/input.rs` | Right trigger click, A right click, right grip middle, left grip Shift, right stick discrete scroll; only the main hand points (QuestCraft). |
| Menu button on screens (Escape) | `MCVR.processBindings` `keyMenuButton` with `mc.screen != null` | Done | `src/game/radial.rs::vivecraft_menu_escape` | Y's short press (B reversed) presses Escape, then hides the keyboard. Guess: SteamVR's long press taken as 0.5 s. |
| Radial menu | `RadialHandler`, `GuiRadial`, `TwoHandedScreen` | Done | `radial_handler.rs`, `gui_radial.rs`, `radial.rs` | rotateLeft/Right, togglePlayerList, quickTorch, toggleMovement work; the camera items only log. |
| Flat VR keyboard | `KeyboardHandler`, `GuiKeyboard` | Done | `radial.rs` | n/a |
| 3D physical keyboard (default) | `PhysicalKeyboard` | Done | `physical_keyboard.rs`, `view.rs` | Drawn as world triangles; unverified in the headset. |
| VR Settings screens | `GuiMainVRSettings` + `gui.settings.*` | Done | `src/gui/settings/mod.rs`, `settings_page.rs` | Radial configuration and quick-command editors included. Profiles missing (§6). |
| VR pause menu | `PauseScreen` patch | Done | `src/game/pause.rs`, mixin `pause` | Profiler greyed. |
| Chat notifications | `ClientPacketListener` patch | Done | `events.rs` | Only on a server connection's chat (single player's own chat lines don't notify). |
| HUD icons (movement-mode indicator) | `Gui.renderViveHudIcons` | Missing | n/a | n/a |
| Container screens | `AbstractContainerScreen` patches | Partial | GUI Shift via `gui_shift` | X closing an open inventory unverified. |

## 3. Rendering

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Stereo eyes at the headset's eye size | `VRRenderer`, `renderScaleFactor` | Done (Starling-native) | `crates/horizon-client-render/src/gfx.rs`, `crates/horizon-xr/src/lib.rs` | Per-eye TAA and pack history (other worker). `useFsaa`, `vrUseStencil` (hidden-area mesh), `monoFov` unused. |
| Hands/arms on the controllers, item offsets, arm fade, menu hand | `VRArmRenderer`, `ItemInHandRenderer`, `VivecraftItemRendering`, `renderMainMenuHand`, `getItemFade` | Done | `frame_geometry.rs`, `xr_hand.rs`, `xr_view.rs` | `thirdPersonItems` not read. Per-hand swing animations unverified. |
| In-world crosshair, block outline mode, shadow | `renderCrosshairAtDepth`, `renderBlockOutlineMode`, `renderVrShadow` | Done | `xr_view.rs`, `xr_marks.rs`, `view.rs` | n/a |
| Head in block, per-eye post effects, FOV reduction | `renderFaceInBlock`, `postprocesseye`, `fovreduction.fsh` | Done | `xr_marks.rs`, `xr_view.rs` | Fire around the view unverified. |
| Teleport arc | `renderTeleportArc` | Done | `teleport.rs`, mixin `arc` | n/a |
| No view bob / hurt tilt / nausea spin | `GameRenderer` patch | Done | `crates/horizon-client/src/game.rs` camera | n/a |
| Self body / other VR players' bodies | `VRPlayerModel(_WithArms)`, `VRPlayerRenderer`, `PlayerModelController`, `render.ik` | Missing | n/a | Other players' poses arrive (UBERPACKET) but nothing draws them. |
| Menu world | `menuworlds.*` | Partial (stand-in) | `crates/horizon-xr/src/backdrop.rs` | Vivecraft's dirt menu room is drawn; no 3D menu world, export or download. |
| Desktop mirror, mixed reality | `copyToMirror`, `VRShaders` | N/A | n/a | n/a |
| Trident charge haptic | `VivecraftItemRendering` Spear case | Done | `events.rs::vivecraft_trident_charge_haptic` | Guess: partial tick taken as 0. |

## 4. Provider, bindings, haptics

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Poses, histories | `MCVR.updatePose`, histories | Done | `src/provider/mcvr.rs`, `xr.rs`, `body.rs` | Aim pose stands in for the grip pose; histories sampled at 20 Hz. |
| Bindings (`oculus_defaults.json`, reversed) | `VRInputActionSet`, `VRInputAction` | Partial (hard-coded) | `crates/horizon-xr/src/input.rs`, `movement.rs::vivecraft_reversed_pad`, `radial.rs` | Defaults and reversed defaults hard-coded, no rebinding. Contextual action-set priority is emulated per action (interact, claw grab); the grips' hotbar step isn't suppressed by `keyClimbeyJump`. A short menu press that only closes the radial or the keyboard in the world still also pauses (the VR layer's Start). |
| Key mappings | `MCVR.keyXxx`, `processBindings` | Partial | `radial.rs`, `teleport.rs`, `movement.rs` | Missing: walkabout, rotateFree grab-turn, moveThirdPersonCam, swapMirrorView, exportWorld, the camera keys. |
| Snap / smooth turn, keyhole (seated) | `processBindings` rotate | Done | `crates/horizon-xr/src/lib.rs`, `xr.rs` | n/a |
| Haptics | `triggerHapticPulse` | Done | `trackers.rs`, `events.rs` | `HapticMusicPlayer` missing (unused by default). |
| Reset origin, reverse hands | `resetPosition`, `reverseHands` | Done | `xr.rs`, mixins `aim`/`pad` | n/a |
| InputSimulator | `InputSimulator` | Done (stand-in) | `radial.rs` | n/a |

## 5. Locomotion and play modes

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Free move per `vrFreeMoveMode`, analog, auto-sprint, inertia, walk-up-blocks | `VivecraftMovementInput`, `LocalPlayer` patch | Done | `movement.rs`, mixins `move`/`face` | Guesses noted in the code (friction, step modifier). |
| Roomscale walking, real height, world scale | `doPlayerMoveInRoom`, room origin at the feet | Done | horizon-xr anchor, `xr.rs` (`camera_y`), `body.rs` (`vivecraft_move_in_room`, `room` mixin) | `setPosRaw` and the 0.1 m step-up ported (the game's own collision move cleared `on_ground`); `roomScaleMovementDelay` and `getHeadPivot`'s offset left out. |
| Seated mode | `seated`, keyhole, `seatedFreeMove` | Done | `xr.rs`, horizon-xr `apply_seated` | Guesses on keyhole source. |
| Height calibration | `AutoCalibration.calibrateManual` | Done | `xr.rs::vivecraft_calibrate_height`, pause page | n/a |
| Standing origin offset, fly direction | `allowStandingOriginOffset`, `vrFreeMoveFlyMode` | Missing | n/a | n/a |

## 6. Settings

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Options, defaults, `optionsvr.txt` | `VRSettings` | Done | `src/settings/*` | Still unread: `rightclickDelay`, `shouldRenderSelf`, `thirdPersonItems`, `menuWorldSelection`, `monoFov`, `allowStandingOriginOffset`, `insideBlockSolidColor`, `hrtfSelection`, mirror options (N/A). |
| Profiles | `settings.profile.*` | Missing | n/a | Only one `optionsvr.txt`. |
| Language | `LangHelper` | Done | `src/settings/lang.rs` | en_us only. |

## 7. Network and server support

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| `vivecraft:data` 1.18 protocol (client) | `NetworkHelper`, `ClientPacketListener` patch | Done | `src/network/mod.rs`, `src/game/network.rs`, mixins `net_receive`/`net_send`/`net_tick` | VERSION, REQUESTDATA, poses, WORLDSCALE, HEIGHT, ACTIVEHAND, DRAW, TELEPORT, CLIMBING, CRAWL, SETTING_OVERRIDE; the serverplugin / noserverplugin / calibrateheight chat lines. Modern (1.20+) Vivecraft servers speak a newer protocol (§10). |
| Single player as a Vivecraft server | integrated server + local channel | Done | `network.rs` (`LOCAL` loopback) | The host's packets reach the server's handler directly; handshake on each new world/dimension. |
| Server side: `ServerVivePlayer`, projectiles from the hand | `ServerGamePacketListenerImpl`, `AbstractArrow`, `ThrowableProjectile`, `Projectile.shootFromRotation`, `CrossbowItem` patches | Done | `server_vive_player.rs`, `network.rs`, mixins `vive_server`/`vive_aim`/`vive_trident` | Host and LAN guests: arrows, crossbow bolts, throwables, tridents. |
| `AimFixHandler` (uses from controller 0) | `AimFixHandler` | Partial | `movement.rs::vivecraft_aim_fix_look` | Single player host: placements face controller 0's look. Not the position/eye-height swap; LAN guests' packets have no restore hook after `lan_guest_packet`, so they get none. |
| Trident return to the hand (loyalty) | `ThrownTrident` patch | Missing | n/a | Returns to the eyes. |
| Other server patches | `FishingHook`, `EnderMan` (HMD gaze), `ServerPlayer`, `Boat` | Missing | n/a | Fishing bobber cast from the hand, enderman stare by the headset. |
| Other players' VR data on the client | `PlayerModelController` | Ported-not-wired | `network/mod.rs` (UBERPACKET decode) | Nothing renders it. |

## 8. Vanilla behaviour changes

| Behaviour | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Crosshair ray from the main controller | `MCVR.updateAim`, `GameRenderer.pick` patch | Done | `game.rs::xr_aim`, mixin `aim` | n/a |
| Item use along the hand | `startUseItem` patch, `getRightClickLookOverride` | Done | mixins `look`/`use_look`, `movement.rs` | `rightclickDelay` not read. Bucket override left out. |
| Release-use held for bow/eating | `handleKeybinds` patch | Done | `hands.rs` | n/a |
| Clear block-hit delay | `SwingTracker` | Done | `hands.rs` → `remote_set_destroy_delay` / `local_set_destroy_delay` | n/a |
| Death haptic, fishing bite, door/anvil haptics | `LocalPlayer.die`, `FishingHook`, `LevelRenderer.levelEvent` | Done | `events.rs`, mixins `level_event`/`level_sound` | n/a |
| Sleeping / bed realign | `LocalPlayer`, `GameRenderer` patches | Missing | n/a | Unverified. |
| Screenshot | `grabScreenShot`, `CameraTracker` | Partial | pause page Screenshot | No camera. |
| Sound listener at the HMD, HRTF | `Library` patch | Unverified | n/a | Check the listener follows the head. |
| Fishing line / guardian beam / item pickup to the hand | renderer patches | Missing | n/a | Cosmetic. |
| Tutorial suppression | `Tutorial` patches | Missing | n/a | Cosmetic. |

## 9. Not applicable

`tweaker.*`, `reflection.*`, `utils.lwjgl.*`, OptiFine reflector patches, `provider.openvr_jna.*`/`ovr_lwjgl.*`,
`main.VivecraftMain`, `physicalinventory.*` (unfinished in 1.18), `RenderConfigException`, `GLUtils`, the window/framebuffer
patches, the desktop mirror and mixed reality. Math utils are `glam` + `src/utils/math.rs`.

## 10. Only in the newer multi-loader Vivecraft (VivecraftMod 1.20/1.21)

From knowledge, not checked against that repo: mixin structure and VR hot-switching, dual wielding, the split-arm/full-body
player model with IK and FBT, the newer network protocol (network versions, `IS_VR_ACTIVE`, `DUAL_WIELDING`, server config
sync) and server config, the public API, reorganised settings. A 1.21 Vivecraft server expects that protocol, not 1.18's.

---

## Still missing, ranked (what a player notices in the headset first)

1. **Nothing tested in the headset since `d578a4cf0e`.** Every batch since (turning, height, movement, crosshair, network,
   eye size, this batch) is type-checked only. A build + scrcpy pass is the most valuable next step.
2. **Self body and other VR players' bodies** (`VRPlayerModel_WithArms`, `PlayerModelController`, `shouldRenderSelf`):
   the UBERPACKET data arrives but nobody draws it; your own body isn't drawn either.
3. **Handheld camera** (`CameraTracker`, `VRHotkeys`, the camera radial items, screenshot from it).
4. **Action-set priority leftovers**: the grips step the hotbar while `keyClimbeyJump` is enabled; a short menu press that
   only closes the radial or keyboard in the world also pauses (horizon-xr's Start pulse). A small `ext` way for the mod to
   veto the pause pulse and the grips' bumpers would fix both.
5. **AimFix for LAN guests and the position swap**; **trident loyalty return to the hand**; **fishing bobber from the hand**;
   **enderman stare by the HMD** (server patches).
6. **Newer Vivecraft protocol** for 1.20+/1.21 servers (only 1.18's is spoken).
7. **Profiles**, **HUD icons**, `rightclickDelay`, `thirdPersonItems`, `allowStandingOriginOffset`, fly direction.
8. **Menu world** (a real 3D world behind menus; the dirt room is in).
9. Cosmetics: fishing line / guardian beam / pickup particles to the hand, tutorial suppression, `HapticMusicPlayer`.
