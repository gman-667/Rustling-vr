//! Starling VR: what Vivecraft does on the game's events, outside the trackers:
//! - world haptics (`LevelRenderer.levelEvent` patch, `LocalPlayer.die`, `FishingHook.tick`'s
//!   "nibblehaptics"),
//! - chat notifications (`ClientPacketListener.handleChat` patch, `chatNotifications`),
//! - the pause menu's buttons (pause.rs) once pressed,
//! - `vivecraft.key.togglePlayerList` (`Gui.showPlayerList`),
//! - the hotbar slot the hand touches (`Gui` patch: the green or blue frame).
use super::*;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use horizon_world::level::LevelEvent;
use mod_vivecraft::settings::vr_settings::ChatNotifications;

use super::fnr_vivecraft_pause::PauseAction;
use super::fnr_vivecraft_trackers::vivecraft_haptic_pulse;

/// What the events read from frame to frame.
#[derive(Default)]
struct Seen {
    /// `Remote.chat_received` as last seen (None until a connection is seen).
    chat: Option<u64>,
    /// The chat's sent history as last seen (`ChatComponent.recentChat`): its length and last.
    recent: (usize, Option<String>),
    /// `LocalPlayer.lastMsg`: what the player last sent, until a line comes back.
    last_msg: Option<String>,
    /// The local player was alive.
    alive: bool,
    /// The local player's hook was biting.
    biting: bool,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// `InteractTracker.hotbar`: the slot the main hand touches (0 to 8, 9 the off hand), else -1.
static TOUCHED_HOTBAR: AtomicI32 = AtomicI32::new(-1);

/// `Minecraft.frameIndex` for the trident's charge pulses.
static TRIDENT_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `Gui.showPlayerList` (`vivecraft.key.togglePlayerList`).
static PLAYER_LIST: AtomicBool = AtomicBool::new(false);

/// `InteractTracker.hotbar` from the hands' frame (hands.rs's `MCVR.processHotbar`), for the HUD
/// to frame the touched slot.
pub(in crate::game) fn vivecraft_set_touched_hotbar(slot: i32) {
    TOUCHED_HOTBAR.store(slot, Ordering::Relaxed);
}

/// The door, trapdoor and fence gate close sounds: 1.18's level events 1011 to 1014 and 1036,
/// which 26.3 plays as sounds of the block's `BlockSetType`/`WoodType` instead.
fn closes(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    name.starts_with("block.")
        && (name.ends_with("_door.close")
            || name.ends_with("trapdoor.close")
            || name.ends_with("fence_gate.close"))
}

impl Game<'_> {
    /// `levelEvent`'s `playerNear`: the player is alive and its block within 5 blocks
    /// (`blockPosition().distSqr(pos) < 25`, the centre of its block to the corner of `pos`).
    fn vivecraft_player_near(&self, pos: [i32; 3]) -> bool {
        let Some(p) = self.player.as_ref() else { return false };
        if p.health.health() <= 0.0 {
            return false;
        }
        let at = [p.position.x, p.position.y, p.position.z];
        let d: f64 = (0..3)
            .map(|i| {
                let d = at[i].floor() + 0.5 - f64::from(pos[i]);
                d * d
            })
            .sum();
        d < 25.0
    }

    /// `LevelRenderer.levelEvent`'s pulses, for the level events the game handled (mixin
    /// `level_event`).
    pub(in crate::game) fn vivecraft_level_events(&self, events: &[LevelEvent]) {
        for event in events {
            let LevelEvent::LevelEvent { id, pos, .. } = event else { continue };
            let both = |micros| {
                vivecraft_haptic_pulse(0, micros);
                vivecraft_haptic_pulse(1, micros);
            };
            let near = || self.vivecraft_player_near([pos.x, pos.y, pos.z]);
            match id {
                // Zombies at a door, and one broken.
                1019..=1021 if near() => both(750),
                // An anvil used.
                1030 if near() => vivecraft_haptic_pulse(0, 500),
                // An anvil landed.
                1031 if near() => both(1250),
                _ => {}
            }
        }
    }

    /// A level sound the client plays (mixins `level_sound`, `local_sound`): a door, trapdoor or
    /// fence gate closing near the player buzzes the main hand (levelEvent 1011 to 1014 and
    /// 1036, 250 µs).
    pub(in crate::game) fn vivecraft_level_sound(&self, name: &str, at: [f64; 3]) {
        if closes(name) && self.vivecraft_player_near(at.map(|v| v.floor() as i32)) {
            vivecraft_haptic_pulse(0, 250);
        }
    }

    /// `vivecraft.key.togglePlayerList`: the list shows until pressed again, as the player list
    /// key held (Guess: held for the game as a mod holds a mapping).
    pub(in crate::game) fn vivecraft_toggle_player_list(&mut self) {
        let on = !PLAYER_LIST.fetch_xor(true, Ordering::Relaxed);
        let Some(key) = horizon_client::actions::Action::Playerlist.key() else { return };
        if on {
            self.keys.press(key, horizon_client::held::Source::Mod);
        } else {
            self.keys.release(&key, horizon_client::held::Source::Mod);
        }
    }

    /// Each frame, from the HUD's last layer (radial.rs), before the overlay's picture.
    pub(in crate::game) fn vivecraft_events_frame(&mut self, batch: &mut HudBatch) {
        super::fnr_vivecraft_pause::vivecraft_set_multiplayer(self.external_server());
        let mut guard = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let seen = guard.get_or_insert_with(Seen::default);
        let settings = mod_vivecraft::settings::shared().clone();

        // LocalPlayer.chat: what the player sends is `lastMsg`.
        let recent = &self.ui.chat.recent;
        let now = (recent.len(), recent.last().cloned());
        if now != seen.recent {
            if now.0 != seen.recent.0 || now.1.is_some() {
                seen.last_msg = now.1.clone();
            }
            seen.recent = now;
        }

        // ClientPacketListener.handleChat: each line not the echo of `lastMsg` notifies.
        let mut notify = false;
        if let Some(r) = self.remote.as_ref() {
            let count = r.chat_received;
            if let Some(before) = seen.chat
                && count > before
            {
                let new = ((count - before) as usize).min(r.chat.len());
                for (line, _) in &r.chat[r.chat.len() - new..] {
                    let own = seen.last_msg.take();
                    if own.is_none_or(|s| !line.contains(s.as_str())) {
                        notify = true;
                    }
                }
            }
            seen.chat = Some(count);
        } else {
            seen.chat = None;
        }

        // LocalPlayer.die: both hands, 2000 µs. Guess: the client's own player going from
        // alive to dead stands in for `die`.
        let alive = self.player.as_ref().is_some_and(|p| p.health.health() > 0.0);
        let died = seen.alive && !alive && self.player.is_some();
        seen.alive = alive;

        // FishingHook.tick: the local player's bobbing hook plunging (`deltaMovement.y <=
        // -0.24`). Guess: the plunge is the bite (DATA_BITING's impulse), once a bite.
        let biting = self
            .hook_status()
            .and_then(|v| v.get("nibble").and_then(|n| n.as_i64()))
            .is_some_and(|n| n > 0);
        let bite = biting && !seen.biting;
        seen.biting = biting;
        drop(guard);

        if notify {
            self.vivecraft_chat_notification(&settings);
        }
        if died {
            vivecraft_haptic_pulse(0, 2000);
            vivecraft_haptic_pulse(1, 2000);
        }
        if bite {
            vivecraft_haptic_pulse(0, 250);
        }
        if let Some(action) = super::fnr_vivecraft_pause::vivecraft_take_pause_action() {
            self.vivecraft_pause_action(action, &settings);
            // The menu's own lines (Calibrate Height's) are no chat to notify of.
            let count = self.remote.as_ref().map(|r| r.chat_received);
            let mut guard = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(seen) = guard.as_mut() {
                seen.chat = count;
            }
        }
        self.vivecraft_trident_charge_haptic();
        self.draw_vivecraft_touched_hotbar(batch, &settings);
    }

    /// `VivecraftItemRendering.applyFirstPersonItemTransforms`' Spear case: while a hand uses a
    /// trident (`getUsedItemHand() == hand`, no Riptide or Riptide in water or rain) charged
    /// past 10 ticks (`getUseDuration() - (getUseItemRemainingTicks() - partial + 1) > 10`),
    /// every fourth frame (`frameIndex % 4 == 0`) pulses that hand's controller 200 µs
    /// (`mainHand ? 0 : 1`). Guess: the frame's partial tick is taken as 0 (11 ticks used), and
    /// one pulse a frame where Vivecraft's comes with each pass that draws the hand.
    fn vivecraft_trident_charge_haptic(&mut self) {
        let frame = TRIDENT_FRAME.fetch_add(1, Ordering::Relaxed);
        let Some((slot, ticks)) = self.using else {
            return;
        };
        let off = slot == shield::OFFHAND_SLOT;
        let stack = if off { self.offhand.as_ref() } else { self.stack_in(slot) };
        let Some(stack) = stack.filter(|s| &*s.item == "minecraft:trident") else {
            return;
        };
        let riptide = stack.enchantment_level("minecraft:riptide");
        if ticks < 11 || (riptide > 0 && !self.in_water_or_rain()) {
            return;
        }
        if frame.is_multiple_of(4) {
            vivecraft_haptic_pulse(usize::from(off), 200);
        }
    }

    /// `chatNotifications`: a buzz on the off hand (0.2 s at 1000 Hz, not seated) and/or
    /// `chatNotificationSound` at the off hand (volume 0.3, pitch 0.1).
    fn vivecraft_chat_notification(&mut self, settings: &mod_vivecraft::settings::VRSettings) {
        let haptic = matches!(settings.chat_notifications, ChatNotifications::Haptic | ChatNotifications::Both);
        let sound = matches!(settings.chat_notifications, ChatNotifications::Sound | ChatNotifications::Both);
        if haptic && !settings.seated {
            // ControllerType.LEFT: horizon_xr's hand 0 (1 with reverseHands).
            horizon_xr::haptic_pulse(usize::from(settings.reverse_hands), 0.2, 1000.0, 1.0, 0.0);
        }
        if sound {
            let name = &settings.chat_notification_sound;
            let name = if name.contains(':') { name.clone() } else { format!("minecraft:{name}") };
            // Guess: at the eyes, for `vrdata_world_pre.getController(1)`.
            let at = self.eye_position();
            self.audio.play(&name, at, 0.3, 0.1);
        }
    }

    /// A pause-menu button of Vivecraft's (pause.rs): the menu closes, then its action.
    fn vivecraft_pause_action(
        &mut self,
        action: PauseAction,
        settings: &mod_vivecraft::settings::VRSettings,
    ) {
        if self.player.is_none() {
            return;
        }
        // setScreen(null).
        self.pause_focus = None;
        self.set_screen(Screen::Playing);
        self.capture(true);
        match action {
            PauseAction::Chat => self.begin_chat_screen("", false),
            PauseAction::Social => self.open_social(false),
            PauseAction::Overlay => {
                self.debug = !self.debug;
                self.debug_entries.invalidate();
            }
            PauseAction::Screenshot => {
                let _ = self.take_screenshot();
            }
            PauseAction::CalibrateHeight => {
                // AutoCalibration.calibrateManual: the head pivot's height averaged over 0.5 s.
                let Some(percent) = super::fnr_vivecraft_xr::vivecraft_calibrate_height() else {
                    return;
                };
                let line = super::fnr_vivecraft_settings_page::lang_format(
                    "vivecraft.messages.heightset",
                    &[&percent.to_string()],
                );
                self.chat_line(horizon_client::text::Text::literal(line));
                // saveOptions.
                self.settings.save(&Self::options_path());
            }
            // GuiQuickCommandsInGame: `player.chat(command)`.
            PauseAction::Command(command) => self.handle_chat_input(&command),
        }
        let _ = settings;
    }

    /// The `Gui` patch: the hotbar slot the hand touches framed green (unless selected), the
    /// off-hand slot blue, and with `vrTouchHotbar` the off-hand slot shown when empty.
    fn draw_vivecraft_touched_hotbar(
        &self,
        batch: &mut HudBatch,
        settings: &mod_vivecraft::settings::VRSettings,
    ) {
        if self.screen != Screen::Playing
            || self.player.is_none()
            || self.ui.hide_gui
            || self.spectator()
            || !horizon_client_render::xr_bridge::active()
        {
            return;
        }
        let slot = TOUCHED_HOTBAR.load(Ordering::Relaxed);
        let atlas = &self.gui.atlas;
        let (w, h) = (batch.width, batch.height);
        let c = (w / 2.0).floor();
        let left = !self.settings.main_hand_left;
        let off_x = if left { c - 91.0 - 29.0 } else { c + 91.0 };
        if settings.vr_touch_hotbar && self.offhand.is_none() {
            let sprite = if left { "hud/hotbar_offhand_left" } else { "hud/hotbar_offhand_right" };
            batch.sprite_scaled(atlas, sprite, off_x, h - 23.0, 29.0, 24.0, u32::MAX);
        }
        if (0..9).contains(&slot) && slot as usize != self.selected {
            let x = c - 91.0 - 1.0 + slot as f32 * 20.0;
            batch.sprite_scaled(atlas, "hud/hotbar_selection", x, h - 23.0, 24.0, 23.0, 0xFF00_FF00);
        } else if slot == 9 {
            // Guess: the selection frame in blue around the off-hand slot, as tinting the slot
            // itself would hide its item here (it is drawn after the items).
            let x = if left { off_x } else { off_x + 5.0 };
            batch.sprite_scaled(atlas, "hud/hotbar_selection", x, h - 23.0, 24.0, 23.0, 0xFF00_00FF);
        }
    }
}
