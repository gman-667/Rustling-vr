# Vivecraft port status (audit vs Vivecraft_118)

Audited 2026-12-10 on branch `vivecraft-hnmod` at `d578a4cf0e`, against `github.com/jrbudda/Vivecraft_118`
(shallow clone in `C:\Users\Just_\Projects\vivecraft-ref`: `src/VR/org/vivecraft/**` plus the vanilla patches in
`patches/VR/net/minecraft/**`). Read-only audit: nothing was built or run, so "Done" means the Rust code exists and
is called from the game (`src/game/*.rs` through the mixins in `horizon-mod.toml`). It does not mean the feature
was tested in the headset.

States:
- **Done**: ported and wired into the game.
- **Ported-not-wired**: the Rust exists, but nothing calls it, it is fed constant or fake input, or the game side is a no-op.
- **Partial**: wired, but a meaningful part is missing or replaced by a Starling stand-in that behaves differently.
- **Missing**: no Rust equivalent.
- **N/A**: has no meaning on a standalone Quest (desktop mirror, OpenVR/Oculus SDK backends, Forge/OptiFine plumbing).

Paths are relative to `mods/vivecraft/` unless they start with `crates/`.

How the pieces fit: `crates/horizon-xr` is the VR runtime and owns the controller-to-pad mapping, snap turn,
roomscale anchor, free-move steering and the menu laser. The mod reaches it through `horizon_xr::ext::Extension`
(`src/game/xr.rs`). `crates/horizon-client-render` draws the eyes, the GUI and radial quads (`gfx/xr_gui.rs`) and the
hands on the controllers (`gfx/xr_hand.rs`). `crates/horizon-client/src/game.rs` (`xr_aim`) makes the right
controller's ray the crosshair ray.

---

## 1. Gameplay trackers (`org.vivecraft.gameplay.trackers`, `VRPlayer`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Tracker base / tick order | `Tracker`, `VRPlayer.tick/trackers` | Done | `src/gameplay/trackers/mod.rs`, `src/game/trackers.rs`, mixin `tick` | Trackers run once per client tick before the move, not at the end of `aiStep`. The comments document this, and the effect is the same one-tick lag. |
| Climbing (ladders/vines by hand) | `ClimbTracker` | Partial | `src/gameplay/trackers/climb_tracker.rs`, `src/game/body.rs` | Climb Claws and `climbeyGrab` need a Vivecraft server (`serverAllowsClimbey` is always false). No-gravity is emulated with an attribute modifier. |
| Roomscale jump | `JumpTracker` | Partial | `jump_tracker.rs`, `body.rs` | Jump Boots (server). `snapRoomOriginToPlayerEntity`/`setRoomOrigin` are no-ops because the room origin belongs to horizon-xr. |
| Run in place | `RunTracker` | Done | `run_tracker.rs`, `body.rs::vivecraft_run_in_place` | Only reachable if `vrFreeMoveMode = RUN_IN_PLACE`. horizon-xr still steers the stick as if the mode were CONTROLLER (see §5). |
| Roomscale sneak | `SneakTracker` | Done | `sneak_tracker.rs`, `body.rs` | `horizon-xr/src/body.rs` keeps its own jump/sneak detector. Check that only one of the two is live. |
| Roomscale swim | `SwimTracker` | Done | `swim_tracker.rs`, `body.rs` | n/a |
| Roomscale crawl | `CrawlTracker` | Partial | `crawl_tracker.rs`, `body.rs` | `serverAllowsCrawling` is guessed (singleplayer only). No `CRAWL` packet. |
| Swing attack / mining by hand | `SwingTracker` | Done | `swing_tracker.rs`, `src/game/hands.rs` | `blockDust` and the dig-sound reset are no-ops, as in 1.18. |
| Interact by touch (doors, buttons, levers, mobs) | `InteractTracker` | Done | `interact_tracker.rs`, `hands.rs` | The "usable block" list is guessed by name, and the "usable item" list by id. The bucket aim override is not wired. |
| Hotbar touch on wrist/hand | `MCVR.processHotbar` | Done | `hands.rs::hotbar_touch` | `vrTouchHotbar` is ignored (always on). No highlight of the touched slot on the HUD (`Gui` patch). |
| Roomscale bow | `BowTracker` | Done | `bow_tracker.rs`, `hands.rs`, mixin `look` | The server-side draw (`DRAW` packet) and the client pull pose are no-ops. The server times the draw itself. |
| Eat/drink by mouth | `EatingTracker` | Done | `eating_tracker.rs`, `hands.rs` | n/a |
| Backpack (over-shoulder item swap) | `BackpackTracker` | Done | `backpack_tracker.rs`, `hands.rs` | n/a |
| Teleport (arc, limits, fallback) | `TeleportTracker`, `VRMovementStyle` | Partial | `teleport_tracker.rs`, `src/game/teleport.rs`, mixin `arc` | Arc, landing and limited survival teleport are done. Missing: `keyTeleportFallback` (left trigger pulls forward when teleport is off) and `keyToggleMovement`. The server's teleport limits and override packets are missing. The arc ignores interaction shapes and world-border/entity collisions. |
| Rowing | `RowTracker` | Done | `row_tracker.rs`, `src/game/vehicles.rs` | n/a |
| Horse | `HorseTracker` | Done | `horse_tracker.rs`, `vehicles.rs` | Inactive in Vivecraft too (`isActive` false). |
| Vehicle rotation / roomscale dismount | `VehicleTracker` | Done | `vehicle_tracker.rs`, `vehicles.rs`, `xr.rs` `Layout.turn` | n/a |
| Spyglass held to the eye | `TelescopeTracker` | Ported-not-wired | `telescope_tracker.rs`, `vehicles.rs::vivecraft_telescope_views` (`#[allow(dead_code)]`) | The state is computed, but no renderer draws the scope views (SCOPEL/SCOPER passes). |
| Handheld screenshot camera | `CameraTracker` | Ported-not-wired | `camera_tracker.rs`, held in `hands.rs` "never touched" | Nothing shows, moves or fires it. There is no camera render pass or screenshot. |
| VRPlayer room/world bookkeeping | `VRPlayer` (worldScale, room origin, `vrdata_*`) | Partial | spread over `body.rs`, `teleport.rs`, horizon-xr anchor | `worldScale` is fixed at 1 in body.rs, but `teleport.rs` reads the setting (inconsistent). The room origin is pinned near the game's eye height (horizon-xr `anchor.y` clamp), so it does not sit on the floor (see §5). |
| Item-specific helpers (claws, boots, telescope ids) | `ClimbTracker.isClaws`, `JumpTracker.isBoots` | Partial | trackers | Claws and boots are Vivecraft server items (custom-named items). They never match. |

## 2. Screen handlers and GUI (`gameplay.screenhandlers`, `gui`, `gui.framework`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| GUI quad placement (open in front, follow face) | `GuiHandler.onScreenChanged/applyGUIModelView` | Partial | `src/gameplay/screenhandlers/gui_handler.rs`, `src/game/xr.rs` | `xr.rs` always passes `ScreenKind::Other`, so Chat, Book/Sign, BlockContainer and Win placements never happen. `hit_block: None` means `guiAppearOverBlock` (the chest GUI over the chest) never happens. `in_menu_room` is always false. |
| HUD on wrist / hand / head | `GuiHandler` HUDLock | Done | `gui_handler.rs`, `xr.rs`, `crates/horizon-client-render/src/gfx/xr_gui.rs` | `hudOcclusion` (HUD drawn through blocks) and `seatedHudAltMode` are not read. |
| Laser/controller mouse on screens | `GuiHandler.processGui` | Partial | `gui_handler.rs::process_gui`, `xr.rs::gui_cursor`, `crates/horizon-xr/src/input.rs` | Only the main hand points, and only its trigger clicks. Vivecraft's GUI action set is missing: A = right click, right grip = middle click, left grip = Shift (shift-click), right stick = scroll (`guiScrollAxis`). Starling has grip = right click and no scroll at all, because the wheel was removed in the ChatGPT 12-08 edit. |
| Radial menu | `RadialHandler`, `GuiRadial`, `TwoHandedScreen` | Partial | `radial_handler.rs`, `src/gui/gui_radial.rs`, `src/game/radial.rs`, mixin `hud` | The menu, hover haptics and vanilla keys work. Every `vivecraft.key.*` item logs "not hooked up yet", and that is 4 of the 8 default items: `rotateLeft`, `rotateRight`, `toggleHandheldCam`, `togglePlayerList`, plus `quickTorch`. Hold mode (`radialModeHold`) works. The alt set (`vrRadialItemsAlt` with the Shift hand) is unverified. |
| Flat VR keyboard | `KeyboardHandler`, `GuiKeyboard` | Done | `keyboard_handler.rs`, `src/gui/gui_keyboard.rs`, `radial.rs` | `physicalKeyboard` is forced to false. |
| 3D physical keyboard | `PhysicalKeyboard` | Ported-not-wired | `src/gui/physical_keyboard.rs` (883 lines) | Never drawn or hit-tested. `radial.rs` forces the flat keyboard, but Vivecraft's default is `physicalKeyboard = true`. Themes, the scale and press haptics are already ported. |
| VR Settings screens | `GuiMainVRSettings` + `gui.settings.*` | Partial | `src/gui/settings/mod.rs`, `src/game/settings_page.rs` | Main, HUD, Render/Optics, Other HUD, Standing, Roomscale, Controls, Seated, Teleport, FreeMove and MenuWorld are done. **Missing**: `GuiRadialConfiguration`'s item editor and `GuiRadialItemsList` (only the hold-mode toggle exists, so the radial items can't be changed). `GuiQuickCommandEditor` is empty (no text boxes). `GuiQuickCommandsList` and `GuiQuickCommandsInGame` are missing. Many options shown on the screens are not read by the game (see §6). |
| Tooltips | `VRTooltipManager`, `TooltipProviderVROptions` | Done | `settings_page.rs` | n/a |
| Option widgets/layout | `GuiVROptionsBase`, `VROptionLayout`, `VROptionEntry`, buttons/sliders | Done | `src/gui/framework/*` | n/a |
| VR pause menu | `PauseScreen` patch | Missing | n/a | The Chat, Social, Commands (quick commands), Overlay, Profiler, Screenshot and Calibrate Height buttons are missing. |
| VR button on Options | `OptionsScreen` patch | Done | `xr.rs::register` (`mod_page`) | Hosted in FOV's place. |
| Chat/book/sign screens | `ChatScreen`, `BookEditScreen`, `SignEditScreen` patches | Partial | `radial.rs` (`autoOpenKeyboard`) | The keyboard opens on focus, but the screen-specific placement is missing (see GuiHandler). |
| Container screens (inventory shift-click, drag) | `AbstractContainerScreen`, `CreativeModeInventoryScreen` patches | Partial | n/a | No GUI Shift binding. In Vivecraft, X closes an open inventory and chat toggles (`processBindings`). Unverified here. |
| HUD icons / mouse quad | `Gui.renderViveHudIcons`, `drawMouseMenuQuad` | Partial | horizon-xr draws its own cursor | The VR HUD icons (movement-mode indicator) are missing. |
| Chat notifications | `ClientPacketListener` patch, `chatNotifications` | Missing | n/a | No haptic or sound on chat while in the world. |

## 3. Rendering (`render.*`, `GameRenderer`/`LevelRenderer`/`ItemInHandRenderer` patches)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Stereo eyes, per-eye projection | `VRRenderer`, `VRPassHelper`-equivalent in `GameRenderer`/`Minecraft.renderSingleView` | Done (Starling-native) | `crates/horizon-client-render/src/gfx.rs` (`xr_eye`), `xr_bridge.rs` | Not a Vivecraft port. `renderScaleFactor`, `useFsaa`, `vrUseStencil` (hidden-area mesh) and `monoFov` are unused. |
| Hands/arms on the controllers | `VRArmRenderer`, `renderVRHand_Main/Offhand`, `ItemInHandRenderer.transformFirstPersonVR`, `VivecraftItemRendering` | Done | `crates/horizon-client/src/game/interface/frame_geometry.rs`, `crates/horizon-client-render/src/gfx/xr_hand.rs` | `thirdPersonItems` is not read. No fade of the hand inside opaque blocks (`isInsideOpaqueBlock`). Per-hand swing animations (`VRFirstPersonArmSwing`) are unverified. |
| Controller models | `VRWidgetHelper` / OpenVR render models | Done (Starling-native) | `crates/horizon-xr/src/models.rs`, `hands.rs` | n/a |
| In-world crosshair at the hit point | `GameRenderer.renderCrosshairAtDepth`, `crosshairScale`, `renderInGameCrosshairMode` | Missing | n/a | The 2D crosshair is correctly hidden on the headset (`hud_room.rs` `xr_aim().is_none()`), but no 3D crosshair is drawn where the ray hits. |
| Block outline from the controller | `renderBlockOutlineMode` | Partial | the pick ray is `game.rs::xr_aim` | The outline follows the right controller. The `renderBlockOutlineMode` setting is not read. |
| Teleport arc | `GameRenderer.renderTeleportArc` | Done | `teleport.rs::draw_vivecraft_teleport_arc`, mixin `arc` | n/a |
| Blue circle buddy (feet marker) | `renderVrShadow`, `vrShowBlueCircleBuddy` | Missing | n/a | n/a |
| Face in block / fire / underwater overlays in VR | `renderFaceOverlay`, `renderFaceInBlock`, `renderFireInFirstPerson`, `renderVRSelfEffects`, `insideBlockSolidColor` | Missing | n/a | Head-in-wall blackout (anti-x-ray) and fire around the view. Unverified whether vanilla overlays land on the HUD quad instead. |
| FOV reduction (comfort vignette) | `Minecraft` patch, `useFovReduction` | Missing | n/a | n/a |
| Self player body / shadow | `LevelRenderer` patch `shouldRenderSelf`, `VRPlayerModel(_WithArms)`, `VRPlayerRenderer`, `PlayerModelController`, `render.ik` | Missing | n/a | n/a |
| Other VR players' poses (heads/arms) | `PlayerModelController` + network | Missing | n/a | Needs the network protocol (§7). |
| Spyglass scope view | `VRRenderer` SCOPEL/SCOPER passes, `SpecialItemRenderer` | Ported-not-wired | `vehicles.rs` `TELESCOPE` | No render pass. |
| Handheld camera / third-person camera widgets | `VRWidgetHelper`, `VRHotkeys`, `CameraTracker` | Missing | n/a | n/a |
| Desktop mirror, mixed reality, third-person mirror | `Minecraft.copyToMirror/doMixedRealityMirror`, `VRShaders` | N/A | n/a | Settings are kept so profiles load. |
| Menu world | `menuworlds.MenuWorldRenderer/Exporter/Downloader/FakeBlockAccess` | Partial (stand-in) | `crates/horizon-xr/src/backdrop.rs` (title panorama cube) | No real 3D menu world, no export/download. `menuWorldSelection` and the "refresh" and "load new" buttons are no-ops. |
| Menu room (jrbudda/techjar room) | `renderJrbuddasAwesomeMainMenuRoomNew` | Partial (stand-in) | backdrop cube | n/a |
| Clip planes / near-plane / `setupRVE` | `GameRenderer` patch | Done (Starling-native) | gfx | n/a |
| Shaders (OptiFine) | `ShaderHelper`, OptiFine patches | Done (Starling-native) | `gfx` pack eyes (commit 884fe9c7d8) | n/a |
| Debug renders | `renderSwingDebug`, `renderDebugAxes`, `OpenGLdebugging` | Missing | n/a | Dev-only. |

## 4. Provider, input bindings, haptics (`provider.*`, `MCVR`, `VRInputAction*`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Poses to the mod (HMD, eyes, controllers) | `MCVR.updatePose`, `hmdSampling`, histories | Done | `src/provider/mcvr.rs`, `xr.rs::layout`, `body.rs` histories | Grip poses are not bound: the aim pose stands in for the "hand" pose (`xr.rs`). Histories are sampled at 20 Hz, not at the frame rate. |
| Action sets (global/ingame/gui/keyboard/contextual/mod) and SteamVR binding files | `VRInputActionSet`, `VRInputAction`, `oculus_defaults.json` | Partial (hard-coded) | `crates/horizon-xr/src/input.rs` (`world` layout), `mcvr::Buttons` | The bindings are hard-coded and cannot be rebound. They differ from `oculus_defaults.json`: the GUI set is missing (above), Y-long for the keyboard is missing, and `teleportFallback` is missing. `allowAdvancedBindings`, `HandedKeyBinding`/`reverseHands` remapping and `TrackpadSwipeSampler` are missing. |
| Vivecraft key mappings | `MCVR.keyXxx`, `processBindings` | Partial | `radial.rs`, `teleport.rs`, horizon-xr | Done: radialMenu, toggleKeyboard, teleport, hotbarNext/Prev (grips), vrInteract. **Missing**: rotateLeft/Right/Free/Axis as configurable bindings, walkabout, freeMoveRotate/Strafe, quickTorch, toggleMovement, togglePlayerList, toggleHandheldCam/quickHandheldCam, moveThirdPersonCam, swapMirrorView, exportWorld, ingameMenuButton (pause is mapped directly), teleportFallback. |
| Snap / smooth turn | `MCVR.processBindings` rotate, `worldRotationIncrement`, `xSensitivity`, `keyholeX` | Partial | `crates/horizon-xr/src/lib.rs` (`SNAP = 45.0`) | `vrWorldRotationIncrement` is not read. Smooth turn (increment 0) and the rotateFree/walkabout grab-turn are missing. |
| Haptics | `HapticScheduler`, `triggerHapticPulse` | Partial | `src/game/trackers.rs::vivecraft_haptic_pulse`, `horizon_xr::haptic_pulse` | Tracker, radial and keyboard pulses work. **Missing**: world-event pulses (`LevelRenderer.levelEvent` door/trapdoor/anvil, etc.), the death pulse (`LocalPlayer.die`), the fishing bite (`FishingHook`), chat notifications and `HapticMusicPlayer`. |
| Reset origin | `MCVR.resetPosition` | Done | `mcvr::request_reset_position`, `xr.rs`, `horizon_xr::reset_origin` | n/a |
| Reverse hands | `reverseHands` | Partial | `xr.rs` swaps controllers for the mod | The game's pick ray, attack and use stay on the right controller (`game.rs::xr_aim` uses `hand_aim(1)`). The pad mapping does not swap either. |
| Hardware detection | `HardwareType` | N/A | n/a | Quest only. |
| OpenVR/OVR backends | `provider.openvr_jna.*`, `provider.ovr_lwjgl.*` | N/A | horizon-xr (OpenXR) | n/a |
| Kat Walk / Infinadeck | `utils.external.*` | N/A | n/a | n/a |
| InputSimulator | `InputSimulator` | Done (stand-in) | `radial.rs` (`ime_commit`, `control_key_down`, `click_mapping`) | n/a |

## 5. Locomotion and play modes

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Free move: controller direction | `VivecraftMovementInput`, `FreeMove.CONTROLLER` | Done | `crates/horizon-xr/src/input.rs::steer`, `lib.rs` | Always on. It ignores `vrFreeMoveMode`. |
| Free move: HMD / room / run-in-place | `FreeMove.HMD/ROOM/RUN_IN_PLACE` | Partial | `body.rs` (run in place only) | The HMD direction mode is missing. Run-in-place still gets the controller steer from horizon-xr. ROOM is unclear. |
| Analog movement / auto-sprint / speed multiplier / inertia / walk-up-blocks | `VivecraftMovementInput`, `LocalPlayer` patch (`moveRelative`, `doDrag`, `getMuhSpeedFactor`), `VRPlayer` walkUpBlocks | Missing | n/a | `autoSprint` (default on, threshold 0.9), `walkUpBlocks` (default on: auto step up one block), `inertiaFactor`, `movementSpeedMultiplier` and `analogMovement` are never read. |
| Roomscale walking | `VRPlayer.doPlayerMoveInRoom` | Done (Starling-native) | `crates/horizon-xr/src/lib.rs` anchor, `crates/horizon-client/src/game/network/remote/mod.rs` `room_offset` | n/a |
| Real height (room floor = world floor) | `VRPlayer` room origin at the feet, `AutoCalibration`, `worldScale` | Partial | horizon-xr `anchor.y` clamp | The camera stays near the game's eye height (`UP`/`DOWN` clamp). Vivecraft puts the room floor on the player's feet, so your real head height is the camera height. Manual calibration (pause-menu "Calibrate Height") is missing. `worldScale` is not applied. |
| Seated mode | `seated`, `GuiSeatedOptions`, `seatedUseHMD`, `keyholeX`, `xSensitivity`, seated turning | Partial | settings plus a few `seated` checks (`body.rs`, `teleport.rs`, `vehicles.rs`, `trackers.rs`) | horizon-xr has no seated mode: no keyhole look-turn, no seated HUD, no seated free-move direction. Toggling Play Mode changes tracker behaviour only. |
| Standing origin offset | `allowStandingOriginOffset`, `originOffset` | Missing | n/a | n/a |
| Fly mode direction | `vrFreeMoveFlyMode` | Missing | n/a | n/a |

## 6. Settings (`settings.*`)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| All options, defaults, `optionsvr.txt` load/save | `VRSettings`, `OptionEnum`, `SettingField` | Done | `src/settings/vr_settings.rs`, `vr_options.rs`, `settings_page.rs::STORE` | n/a |
| Language strings | `LangHelper` | Done | `src/settings/lang.rs` | en_us only. |
| Profiles | `settings.profile.ProfileManager/Reader/Writer` | Missing | n/a | Only the one `optionsvr.txt`. |
| Auto/manual height calibration | `AutoCalibration` | Partial | `sneak_tracker.rs::get_player_height` | `calibrateManual` is missing. |
| VR hotkeys (desktop debug keys, camera move) | `VRHotkeys` | N/A / Missing | n/a | n/a |
| Options shown but never read by the game | n/a | Ported-not-wired | n/a | `vrWorldRotationIncrement`, `walkUpBlocks`, `autoSprint(Threshold)`, `inertiaFactor`, `movementSpeedMultiplier`, `analogMovement`, `seatedhmd`, `xSensitivity`, `keyholeX`, `fovReduction*`, `bcbOn`, `crosshairScale`, `renderInGameCrosshairMode`, `renderBlockOutlineMode`, `hudOcclusion`, `vrTouchHotbar`, `shouldRenderSelf`, `thirdPersonItems`, `rightclickDelay`, `chatNotifications(+Sound)`, `vrQuickCommands`, `worldScale` (in body.rs), `menuWorldSelection`, `renderScaleFactor`, `monoFov`, `allowStandingOriginOffset`, `originOffset`, `insideBlockSolidColor`, `smoothRunTickCount`, `hrtfSelection`, plus the mirror and mixed-reality options (N/A). |

## 7. Network and server support (`api.*`, server patches)

| Feature | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| `vivecraft:data` channel and handshake (VERSION, REQUESTDATA) | `NetworkHelper`, `ClientPacketListener` patch | Missing | n/a | Every `serverAllows*` and `isLimitedSurvivalTeleport` value is guessed (`body.rs`, `teleport.rs`). |
| Pose upload (HEADDATA, CONTROLLER0/1DATA, UBERPACKET, HEIGHT, WORLDSCALE, ACTIVEHAND) | `NetworkHelper.sendVRPlayerPositions/sendActiveHand` | Missing | n/a | Without it, Vivecraft servers can't aim arrows or projectiles from the hand, and other players don't see your arms or head. |
| DRAW (bow), MOVEMODE, TELEPORT, CLIMBING, CRAWL, SETTING_OVERRIDE | `NetworkHelper`, `ServerGamePacketListenerImpl` patch | Missing | n/a | Server teleport validation, claws/boots, crawl permission, server-forced limits. |
| Look override for use (bow) | `NetworkHelper.overrideLook` | Done (client-side stand-in) | mixin `look` → `hands.rs::vivecraft_bow_look` | Bow only. Thrown items, tridents, crossbows and buckets use the controller look from `interaction_rotation` but leave from the head position server-side. |
| Integrated server VR support (singleplayer) | `ServerVivePlayer`, `AimFixHandler`, projectile/`ServerPlayer`/`EnderMan`/`FishingHook`/`CrossbowItem`/`Boat` patches | Missing | n/a | Projectiles spawn at the head, not the hand. Endermen don't consider HMD gaze. Boats don't take rowing server-side (the client does it, see RowTracker). |
| Other VR players' rendering data | `PlayerModelController` | Missing | n/a | n/a |
| Patreon hats/capes | `PatreonReceiver` | Missing | n/a | Cosmetic. |

## 8. Vanilla behaviour changes (patches / "mixins")

| Behaviour | Java source | State | Rust location | What's missing |
|---|---|---|---|---|
| Crosshair ray from the main controller | `MCVR.updateAim` + `GameRenderer.pick` patch | Partial | `crates/horizon-client/src/game.rs::xr_aim` | Always the right hand (ignores `reverseHands`). |
| Attack/swing by hand | `SwingTracker`, `Minecraft` patch | Done | `hands.rs` | n/a |
| Item use from hand | `Minecraft.startUseItem` patch, `rightclickDelay` | Partial | `game.rs::interaction_rotation`, `hands.rs` | `rightclickDelay` is not read. |
| Release-use held for bow/eating | `Minecraft.handleKeybinds` patch | Done | `hands.rs` (`forced_use`) | n/a |
| Clear block-hit delay | `SwingTracker`/`MultiPlayerGameMode` | Done | `hands.rs` → `remote_set_destroy_delay` | n/a |
| Interaction with entities by touch | `InteractTracker` | Done | `hands.rs` | n/a |
| Sleeping / bed (room realign) | `LocalPlayer`, `GameRenderer` patches | Missing | n/a | Unverified. Nothing is VR-specific when lying in bed. |
| Death screen placement + death haptic | `GuiHandler`, `LocalPlayer.die` | Partial | GuiHandler (generic placement) | No haptic. |
| Screenshot (camera / pause button) | `Minecraft.grabScreenShot`, `CameraTracker` | Missing | n/a | n/a |
| Chat open/close with keys | `MCVR.processBindings` | Partial | n/a | Unverified. |
| Sound listener at the HMD, HRTF | `Library` patch, `hrtfSelection` | Missing/unverified | n/a | Check that the Starling audio listener follows the head pose, not the body yaw. |
| Boat paddling | `Boat.controlBoat` patch | Done (client) | `vehicles.rs` | n/a |
| Potion drinking / food by mouth | `PotionItem` patch, `EatingTracker` | Done | `hands.rs` | n/a |
| Tutorial suppression | `Tutorial`, `OpenInventoryTutorialStep` patches | Missing | n/a | Cosmetic. |
| Item pickup particle to the hand | `ItemPickupParticle` patch | Missing | n/a | Cosmetic. |
| Fishing line from the hand | `FishingHookRenderer` patch | Missing (unverified) | n/a | The line likely starts at the vanilla hand position, not the controller. |
| Guardian beam / mob renderer to HMD | `GuardianRenderer`, `MobRenderer`, `EntityRenderer` patches | Missing | n/a | Cosmetic. |

## 9. Not applicable (no port planned)

`tweaker.*`, `reflection.*`, `utils.lwjgl.*`, OptiFine reflector patches, `provider.openvr_jna.*`/`ovr_lwjgl.*`, `main.VivecraftMain`,
`physicalinventory.*` (unfinished in 1.18), `RenderConfigException`, `GLUtils`, the window/framebuffer patches (`MainTarget`, `RenderTarget`,
`Window`, `GlStateManager`), and the desktop mirror and mixed-reality pipeline. Math utils (`utils.math.*`) are replaced by `glam` + `src/utils/math.rs`.

## 9b. Cross-check with the research notes (`C:\Users\Just_\Projects\vivecraft-research\`)

These notes were written by another assistant. The citations below were spot-checked against the source, and they agree with the tables above. They also add these items:

| Feature | Java source (per notes) | State | Rust location | What's missing |
|---|---|---|---|---|
| Menu hand (a pointer box replaces the arm while a screen, the keyboard or the touched hotbar is up) | `GameRenderer.renderMainMenuHand` (`GameRenderer.java.patch:1145-1203`), `LevelRenderer.java.patch:342-343`. Notes: `vivecraft-arms.md` §7 | Missing | n/a | horizon-xr draws its own controller models and laser instead. No 0.04×0.025×0.18 m box. |
| Arm/item fade (attack-strength alpha, -0.25 inside a block, min 0.1) | `SwingTracker.getItemFade`, `ItemRenderer.java.patch:49-68`. Notes: `vivecraft-arms.md` §6 | Ported-not-wired | `swing_tracker.rs::get_item_fade` (tested) | Nothing calls it from `frame_geometry.rs`, so the hands always draw opaque. |
| Hide both arms while drawing a bow | `vivecraft-arms.md` checklist 6 | Unverified | `frame_geometry.rs` | n/a |
| Permanent look override (the server sees the yaw/pitch toward the crosshair point, a vehicle's steering, the shield hand, etc.) | `VRPlayer.doPermanantLookOverride` (`VRPlayer.java:562-626`). Notes: `-01` §3 | Partial | `pad/mod.rs::pad_look` sets yaw/pitch from the **head**, and `game.rs::interaction_rotation` aims uses only | Mob targeting, arrow-less facing, shield direction and sprint-swim direction differ from Vivecraft. |
| Roomscale step-up while walking in the room (0.1 m steps up to 1 m with `walkUpBlocks`) | `VRPlayer.doPlayerMoveInRoom` (`VRPlayer.java:345-455`). Notes: `-01` §3 | Missing | horizon-xr anchor plus `remote/mod.rs` `room_offset` | Walking into a 1-block ledge in the room does not climb it. |
| `maxUpStep` 1.0 with `walkUpBlocks` | `LocalPlayer.java.patch:362-410`. Notes: `-03` §5 | Missing | n/a | See gap 6. |
| Free-move yaw source per mode; inertia via `doDrag`; flying ×5 Y | `LocalPlayer.java.patch:549-700` (`moveRelative`). Notes: `-03` §5 | Partial | horizon-xr `steer` (controller only) | See gaps 6-7. |
| Analog stick rescale under the auto-sprint threshold; 0.05 deadzone; ×0.3 while sneaking | `VivecraftMovementInput`. Notes: `-03` §4 | Missing | n/a | See gap 6. |
| FOV-reduction and per-eye overlay shader | `Minecraft.java.patch:1886-2075`, `fovreduction.fsh`. Notes: `-01` §8 | Missing | n/a | See gap 15. |
| QuestCraft OpenXR: provider swaps the controller spaces for `reverseHands`; GUI fixed at 1280×720; no `gunAngle` | Notes: `-01` §9 | Partial | `xr.rs` swaps for the mod only | See gap 10. |

The notes' setting defaults (`-05` §1), default Touch bindings (`-03` §2) and GUI placement constants (`-02` §2-3) are the quickest reference for gaps 1, 3, 9 and 18.

## 10. Only in the newer multi-loader Vivecraft (github.com/Vivecraft/VivecraftMod)

This list comes from knowledge of VivecraftMod 1.20/1.21 (Fabric/NeoForge). It was not checked against that repo in this audit, so verify before planning.

- **Mixin-based** structure (`VRPassHelper`, `RenderPassManager`, `ClientDataHolderVR`, `VRState`) and **VR hot-switching** (VR on/off in game).
- **Dual wielding**: both hands attack and use independently (off-hand swing attacks, off-hand item use from its own controller), with a server toggle.
- **Player model/IK**: split arms (and legs), a full-body option with IK, `showPlayerModelArms`, and later **full-body tracking** with extra trackers. This matters for self-rendering and for how other players see you.
- **Newer network protocol** (network versions, `IS_VR_ACTIVE`, `VR_SWITCHING`, `DUAL_WIELDING`, server config sync) and the **server config** (teleport limits, climbey, crawl, VR vs non-VR PvP damage and bow multipliers, hitbox tweaks). Modern Vivecraft servers expect this protocol, not the 1.18 one.
- Public **Vivecraft API** for other mods.
- Sodium/Iris compatibility (not relevant here).
- Settings reorganised and extended: HUD options, keyboard options, `menuWorld` fallback panorama, show-held-item options, and many quality-of-life toggles.

---

## Prioritised gaps (what a player notices in the headset)

1. **Snap-turn angle and smooth turn ignore the settings.**
   horizon-xr hard-codes a 45° snap and has no smooth turn, so the "Rotation increment" slider does nothing. Sketch: `vrWorldRotationIncrement` (and `xSensitivity` for smooth turn) should reach the VR layer. Add `turn_increment: f32` and `smooth_turn_speed: f32` to `ext::Layout` (`crates/horizon-xr/src/ext.rs`) and fill them from `self.settings` in `mods/vivecraft/src/game/xr.rs::layout`. In `crates/horizon-xr/src/lib.rs`, replace `SNAP` with the layout's increment. When it is 0, turn continuously by `stick.x * speed * dt` (Vivecraft's `keyRotateAxis` branch of `MCVR.processBindings`). The radial items `rotateLeft`/`rotateRight` can then publish a one-shot turn through the same `Layout.turn` path (see 4).

2. **No in-world crosshair.**
   With the 2D crosshair (correctly) hidden, there is nothing to show where the controller points except the block outline, and entities get nothing. Sketch: port `GameRenderer.renderCrosshairAtDepth` as a new mixin `crosshair` on `Game::render_with` (`AFTER_CALL fill_world_geometry`, like `arc`), in a new `mods/vivecraft/src/game/crosshair.rs`. It draws a camera-facing textured quad (the GUI icons atlas crosshair) at the pick hit point, offset by the hit normal, scaled by `crosshairScale` and distance, and gated by `renderInGameCrosshairMode`. `crates/horizon-client/src/game.rs` needs a small accessor for the current hit position and normal. The same mixin should honour `renderBlockOutlineMode`.

3. **Menu input set (scroll, shift-click, right/middle click) missing.**
   Lists can't scroll, inventories can't shift-click, and A doesn't right-click. Sketch: in `crates/horizon-xr/src/input.rs`'s non-world branch, emit `Pointer::Wheel` from the right stick's y (Vivecraft's `guiScrollAxis`, with a deadzone and repeat), right-click on A, and middle-click on the right grip. Expose the left grip as a held Shift (a new `Pointer::Shift(bool)` or a key event in `crates/horizon-client/src/android.rs`'s pointer translation). Keep ChatGPT's no-gamepad-navigation rule: these are pointer events, not pad events.

4. **Half the default radial menu does nothing.**
   rotateLeft, rotateRight, toggleHandheldCam, togglePlayerList and quickTorch only log. Sketch: in `mods/vivecraft/src/game/radial.rs::vivecraft_press_binding`, map `rotateLeft`/`rotateRight` to a `±worldRotationIncrement` turn added to a static that `xr.rs::layout` adds to `Layout.turn`, as `vivecraft_take_vehicle_turn` does. Map `togglePlayerList` to the game's player-list toggle, and `quickTorch` to `MCVR` quickTorch (find a torch in the hotbar, select it, use it, switch back), using `hands.rs`' `VrGame` for the hotbar and use. Grey out `toggleHandheldCam` until the camera exists.

5. **Real-height mismatch: the room floor is not the world floor.**
   Crouching and standing tall only partly move the camera, and short or tall players see the world at the game's fixed eye height. Sketch: in `crates/horizon-xr/src/lib.rs`, stop clamping `anchor.y` to `h.y ± UP/DOWN` in standing (STAGE) mode. Put the anchor's y at the floor (0), so the eye offset given to the renderer is `h.y - player_eye_height`, as Vivecraft's room origin sits at the player's feet. Then make the game's eye pose follow the HMD (`crates/horizon-client-render/src/xr_bridge.rs` `Eye::offset`). Then add `AutoCalibration.calibrateManual` (a pause-menu or VR Settings button) to set `manualCalibration`, and apply `worldScale` consistently (`mods/vivecraft/src/game/body.rs::world_scale`, `teleport.rs`).

6. **Walk-up-blocks (auto step) and auto-sprint missing.**
   Both are on by default in Vivecraft, so players expect them. Sketch: in `crates/horizon-client/src/game/network/remote/mod.rs`'s local move, when `xr` is active and the mod's `walkUpBlocks` is set, use a step height of 1.0 instead of 0.6, as Vivecraft's `LocalPlayer` patch does via `VRPlayer`. For auto-sprint, in `crates/horizon-xr/src/input.rs` (or the game's pad move vector, `crates/horizon-client/src/game/interface/pad/mod.rs`), set sprint while the stick magnitude is ≥ `autoSprintThreshold`. The settings reach the game through a small published struct in `mods/vivecraft/src/provider/mcvr.rs` that `xr.rs` fills each frame.

7. **Free-move direction mode ignored.**
   HMD mode can't be chosen, and run-in-place still steers by controller. Sketch: add `steer: Option<SteerMode>` to `ext::Layout` (or a dedicated `ext` getter) and set it from `vrFreeMoveMode` in `xr.rs`. In `crates/horizon-xr/src/lib.rs` around the `input::steer` call (≈line 754), skip the steer for HMD (the game already walks along the head yaw) and for RUN_IN_PLACE and ROOM. Add `inertiaFactor` and `movementSpeedMultiplier` to `body.rs`'s velocity step later.

8. **No 3D physical keyboard (Vivecraft's default).**
   Sketch: the port exists in `src/gui/physical_keyboard.rs`. In `src/game/radial.rs`, stop forcing `physical_keyboard = false`. When it is true, build the keys' quads as world geometry (a new mixin like `arc`, or a third overlay quad per key row in `ext::Layout`). Hit-test each controller's tip against the key boxes (`PhysicalKeyboard.process`), and route its `KeyboardEvent`s through the existing `ime_commit`/`control_key_down` path and haptics.

9. **Screen placement by kind (chat, book/sign, containers over the block).**
   Sketch: give `ext::Frame` (`crates/horizon-xr/src/ext.rs`) a `screen_kind: u8` filled by the game when it opens a screen (`crates/horizon-client` screen enum → Chat/BookOrSign/BlockContainer/Win/Other). Add `hit_block: Option<[f32;3]>`, the last block the player used. In `src/game/xr.rs::context`/`begin`, map these to `ScreenKind` and `GuiContext.hit_block`, so `GuiHandler.on_screen_changed`'s `guiAppearOverBlock` branch runs.

10. **Reverse hands only half works.**
    The mod swaps controllers, but the pick, attack and use stay on the right controller. Sketch: in `crates/horizon-client/src/game.rs::xr_aim`, choose `hand_aim(if reverse {0} else {1})`, published from the mod via `mcvr`, or have horizon-xr take a `main_hand` from `ext::Layout`. Swap the trigger, A and grip roles in `crates/horizon-xr/src/input.rs`'s world layout to match `oculus_defaults_reversed.json`.

11. **No Vivecraft network protocol.**
    On Vivecraft servers, arrows, tridents and snowballs leave from the head, teleports may be rejected, claws, boots and crawl are unavailable, and other players see a stiff body. Sketch: new `mods/vivecraft/src/api/network_helper.rs` porting `NetworkHelper` (packet encode/decode for VERSION, REQUESTDATA, the UBERPACKET head/controller data, ACTIVEHAND, DRAW, TELEPORT, CLIMBING, CRAWL, MOVEMODE, SETTING_OVERRIDE). Add a game-side module `src/game/network.rs` and a mixin on the client's custom-payload handler and on the tick to send poses. It sets the `serverAllows*` flags currently guessed in `body.rs` and `teleport.rs`. This needs a `custom_payload` hook in `crates/horizon-client/src/game/network`.

12. **Projectiles from the hand in singleplayer.**
    Sketch: once (11) exists, port `ServerVivePlayer` and `AimFixHandler` into Starling's integrated server, so projectile spawn and aim (`AbstractArrow`, `ThrowableProjectile`, `ThrownTrident`, `FishingHook`, `CrossbowItem` patches) use the hand pose. As an interim client stand-in, extend the `look` mixin (`hands.rs::vivecraft_bow_look`) to tridents, crossbows and thrown items, which fixes direction but not origin.

13. **World haptics missing.**
    No buzz on door, trapdoor or anvil events, on death or on a fishing bite. Sketch: add a mixin on the client's level-event handler (`LevelRenderer.levelEvent` equivalent in `crates/horizon-client`) calling `fnr_vivecraft_trackers::vivecraft_haptic_pulse` with Vivecraft's table (1011–1014 → 250 µs, 1019–1021 → 750 µs both hands, 1030 → 500, 1031 → 1250 both, 1036 → 250) when within the "player near" distance. Add one on the local player's death (2000 µs both) and one on the fishing bobber's bite.

14. **Spyglass shows nothing at the eye.**
    Sketch: `vehicles.rs::vivecraft_telescope_views` is ready. In `crates/horizon-client-render/src/gfx.rs`, when a view is active, render an extra low-res pass from that hand's scope pose with the spyglass FOV into a texture, then draw it on the spyglass lens quad in `xr_hand` (Vivecraft's SCOPEL/SCOPER passes plus `SpecialItemRenderer`). Remove the `dead_code` allow.

15. **No head-in-block blackout or comfort vignette.**
    Leaning into a wall shows x-ray. Sketch: in `gfx.rs`'s per-eye pass, when the eye position is inside an opaque block (`ItemInHandRenderer.isInsideOpaqueBlock`), clear to black (or `insideBlockSolidColor`), as `renderFaceInBlock` does. Add `useFovReduction` as a radial vignette in `xr_gui.wgsl` scaled by stick movement (`fovRedutioncOffset`, `fovReductionMin`). Settings come via the published mcvr struct.

16. **Radial menu and quick commands can't be configured.**
    Sketch: port `GuiRadialConfiguration` (8 buttons, alt-set toggle, reset) and `GuiRadialItemsList` (a scroll list of all key mappings) into `src/gui/settings/mod.rs` with new `ScreenId`s. Give `QuickCommandEditor` its 12 text fields, using the game's edit boxes in `settings_page.rs`. Port `GuiQuickCommandsList` and `GuiQuickCommandsInGame` to send the commands as chat.

17. **VR pause menu buttons.**
    Sketch: Starling's pause screen gets mod buttons (like `mod_page::register`) for Chat (opens chat plus the keyboard), Commands (quick commands, 16), Screenshot, and Calibrate Height (5). This is a new hook in `crates/horizon-client-render` like `mod_page`, registered in `xr.rs::register`.

18. **Missing bindings: teleport fallback, toggle movement, Y-long keyboard.**
    Sketch: in `crates/horizon-xr/src/input.rs`, publish a long-press on Y (a `Buttons.secondary_long` flag) and handle it in `radial.rs` as `toggleKeyboard`. In `src/game/teleport.rs`, when teleport is disabled (free-move forced), treat the left trigger's analog value as forward movement (`keyTeleportFallback`). Add `toggleMovement` as a radial-assignable binding flipping `freeMoveDefault`.

19. **Blue circle buddy and self body.**
    Sketch: add a world-geometry mixin (as `arc`) drawing a translucent circle under the player's feet (`renderVrShadow`, `bcbOn`) in `src/game/teleport.rs` or a new `src/game/self_render.rs`. Later, port `VRPlayerModel_WithArms` and `PlayerModelController` to render your own body (`shouldRenderSelf`) and, with (11), other VR players.

20. **Chat notifications.**
    Sketch: hook the chat-message receive path in `crates/horizon-client` (a mixin like `hud`). When in the world with no screen open and `chatNotifications` is HAPTIC, SOUND or BOTH, pulse the off hand or play `chatNotificationSound`.

21. **Hotbar touch feedback and option.**
    Sketch: honour `vrTouchHotbar` in `hands.rs::hotbar_touch`. Publish the touched slot so the HUD draw (`crates/horizon-client/src/game/interface/hud_room.rs`) highlights it as Vivecraft's `Gui` patch does.

22. **Seated mode.**
    Sketch: give horizon-xr a seated flag from `ext::Layout`. In seated mode, turn with the keyhole (`keyholeX`, `xSensitivity`) when the head looks past the edge, walk along the HMD or controller per `seatedFreeMove`, and place the HUD with `seatedHudAltMode`. The trackers' `seated` checks already exist.

23. **Menu world.**
    Low priority, since the panorama cube is a reasonable stand-in. Sketch: port `MenuWorldRenderer` plus `MenuWorldExporter`'s file format to draw a saved world snapshot as world geometry in menus, and wire `menuWorldSelection` and the refresh and load buttons in `src/gui/settings/mod.rs`.
