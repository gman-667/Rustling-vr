//! Starling VR: Vivecraft's `vivecraft:data` channel in the game (`NetworkHelper`, the
//! `ClientPacketListener` and `ServerGamePacketListenerImpl` patches, `ServerVivePlayer` and the
//! projectile patches). Packet layouts and state live in `mod_vivecraft::network`.
//!
//! The client registers the channel and sends VERSION on joining a level (`handleLogin`, and
//! `handleRespawn` into another dimension). A server with Vivecraft answers VERSION (teleport
//! supported), REQUESTDATA (`serverWantsData`: the client then sends its head and controller
//! poses, world scale and height each tick, and ACTIVEHAND before each use), CLIMBING, TELEPORT,
//! CRAWL and SETTING_OVERRIDE. Without an answer within 200 ticks the client says so in chat,
//! and teleport stays off (free move), as on a vanilla server.
//!
//! Single player's integrated server (and a world opened to the LAN) runs in the same program
//! as the window: it is a Vivecraft server here, as Vivecraft's integrated server is. It answers
//! the handshake, keeps each VR player's poses (`ServerVivePlayer`) and shoots their arrows,
//! crossbow bolts and thrown items from the hand (`vivecraft_aim_projectile`).
use super::*;

use horizon_protocol::packets::configuration::CustomPayload;
use horizon_protocol::packets::play::{self as vplay, Clientbound as VC, Serverbound as VS};
use mod_vivecraft::gameplay::trackers::sneak_tracker::get_player_height;
use mod_vivecraft::gameplay::trackers::teleport_tracker::y_rot;
use mod_vivecraft::network::server_vive_player::{
    ServerAction, ShotKind, rotation_arc, server_handle, vive_players,
};
use mod_vivecraft::network::{
    self as net, CHANNEL, ClientMessage, OverrideOption, PacketDiscriminators as P,
};
use mod_vivecraft::settings::VRSettings;
use mod_vivecraft::utils::math::rotation_y;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};

/// The hand (`InteractionHand` ordinal) of the last use sent, for the release's ACTIVEHAND
/// (`getUsedItemHand()`).
static LAST_USE_HAND: AtomicU8 = AtomicU8::new(0);
/// The bow's DRAW 0 waits for the release it follows in Vivecraft (`BowTracker`): ticks it has
/// waited, -1 none waiting, and whether the release went out.
static DRAW_ZERO_WAIT: AtomicI32 = AtomicI32::new(-1);
static RELEASED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `NetworkHelper.serverAllowsClimbey`.
pub(in crate::game) fn vivecraft_server_allows_climbey() -> bool {
    net::client().server_allows_climbey
}

/// `NetworkHelper.serverAllowsCrawling`.
pub(in crate::game) fn vivecraft_server_allows_crawling() -> bool {
    net::client().server_allows_crawling
}

/// `NetworkHelper.serverSupportsDirectTeleport`.
pub(in crate::game) fn vivecraft_server_supports_direct_teleport() -> bool {
    net::client().server_supports_direct_teleport
}

/// `VRPlayer.isTeleportSupported()`: the server answered VERSION.
pub(in crate::game) fn vivecraft_teleport_supported() -> bool {
    net::client().teleport_supported
}

/// `NetworkHelper.serverWantsData`.
pub(in crate::game) fn vivecraft_server_wants_data() -> bool {
    net::client().server_wants_data
}

/// `climbTracker.serverblockmode` and `blocklist` as CLIMBING set them.
pub(in crate::game) fn vivecraft_climb_blocks() -> (i8, std::collections::HashSet<String>) {
    let c = net::client();
    (c.climb_block_mode, c.climb_blocklist.clone())
}

/// `LocalPlayer.teleported = true` (`TeleportTracker` with `serverSupportsDirectTeleport`): the
/// next position goes out as a TELEPORT too.
pub(in crate::game) fn vivecraft_set_teleported() {
    net::client().teleported = true;
}

/// `settings` with the server's overrides in place of the player's own: `isLimitedSurvivalTeleport`
/// and the teleport limits (`getTeleportUp/Down/HorizLimit`), which the teleport tracker reads.
pub(in crate::game) fn vivecraft_overridden(mut settings: VRSettings) -> VRSettings {
    let c = net::client();
    let o = &c.overrides;
    let limited = o.get_boolean(OverrideOption::LimitTeleport, &settings);
    let up = o.get_int(OverrideOption::TeleportUpLimit, &settings);
    let down = o.get_int(OverrideOption::TeleportDownLimit, &settings);
    let horiz = o.get_int(OverrideOption::TeleportHorizLimit, &settings);
    settings.vr_limited_survival_teleport = limited;
    settings.vr_teleport_up_limit = up;
    settings.vr_teleport_down_limit = down;
    settings.vr_teleport_horiz_limit = horiz;
    settings
}

/// `vrSettings.overrides.getSetting(WORLD_SCALE).getFloat()`: the world scale with the server's
/// value or range (what `VRPlayer.worldScale` follows).
pub(in crate::game) fn vivecraft_world_scale_overridden(settings: &VRSettings) -> f32 {
    net::client()
        .overrides
        .get_float(OverrideOption::WorldScale, settings)
}

fn payload(command: P, data: &[u8]) -> VS {
    VS::CustomPayload(CustomPayload {
        channel: CHANNEL.into(),
        data: net::packet(command, data),
    })
}

/// `Vec3.yRot`-style look of a pitch and yaw (`Entity.calculateViewVector`).
fn view_vector(pitch: f32, yaw: f32) -> glam::DVec3 {
    let (p, y) = (f64::from(pitch).to_radians(), f64::from(-yaw).to_radians());
    glam::DVec3::new(y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

impl Game<'_> {
    /// Sends one `vivecraft:data` packet to the server.
    fn vivecraft_send(&self, command: P, data: &[u8]) {
        self.send(payload(command, data));
    }

    /// `NetworkHelper.sendVersionInfo()`: registers the channel (`minecraft:register`) and sends
    /// VERSION; the warning that no server answered comes in 200 ticks.
    fn vivecraft_send_version_info(&self) {
        self.send(VS::CustomPayload(CustomPayload {
            channel: net::REGISTER.into(),
            data: CHANNEL.as_bytes().to_vec(),
        }));
        self.vivecraft_send(P::VERSION, net::VERSION_STRING.as_bytes());
        net::client().teleport_warning_timer = 200;
    }

    /// A play packet from the server, before the game handles it (the mixin on `apply_packet`):
    /// `ClientPacketListener`'s patches.
    pub(in crate::game) fn vivecraft_client_packet(&mut self, packet: &VC) {
        match packet {
            // The new ClientPacketListener (resetServerSettings, displayedChatMessage = false),
            // then handleLogin's end (sendVersionInfo).
            VC::Login(_) => {
                {
                    let mut c = net::client();
                    c.reset_server_settings();
                    c.displayed_chat_message = false;
                    // Guess: a new connection's VRPlayer starts with `noTeleportClient` (Vivecraft
                    // resets it only on the server's disconnect packet, which this port can't
                    // hear; the window's next connection would otherwise keep the last answer).
                    c.teleport_supported = false;
                    c.teleported = false;
                }
                self.vivecraft_send_version_info();
            }
            // handleRespawn into a new level: resetServerSettings, sendVersionInfo.
            VC::Respawn(p) => {
                let changed = self
                    .remote
                    .as_ref()
                    .is_some_and(|r| r.level != p.spawn.dimension);
                if changed {
                    net::client().reset_server_settings();
                    self.vivecraft_send_version_info();
                }
            }
            VC::CustomPayload(p) if p.channel == CHANNEL => {
                let settings = mod_vivecraft::settings::shared().clone();
                let said = net::client().handle(&p.data, &settings);
                for message in said {
                    let line = match message {
                        ClientMessage::ServerPlugin(version) => {
                            super::fnr_vivecraft_settings_page::lang_format(
                                "vivecraft.messages.serverplugin",
                                &[&version],
                            )
                        }
                        ClientMessage::CalibrateHeight => {
                            super::fnr_vivecraft_settings_page::lang(
                                "vivecraft.messages.calibrateheight",
                            )
                        }
                    };
                    self.chat_line(horizon_client::text::Text::literal(line));
                }
            }
            _ => {}
        }
    }

    /// A play packet about to go to the server (the mixin on `send_play`): ACTIVEHAND before a
    /// use (`Minecraft.startUseItem` for each hand it tries, `LocalPlayer.releaseUsingItem`).
    pub(in crate::game) fn vivecraft_packet_sending(&self, packet: &VS) {
        let hand = match packet {
            VS::UseItem(p) => p.hand,
            VS::UseItemOn(p) => p.hand,
            VS::Interact(p) => p.hand,
            // RELEASE_USE_ITEM: the hand in use.
            VS::PlayerAction(p) if p.action == 5 => {
                RELEASED.store(true, Ordering::Relaxed);
                i32::from(LAST_USE_HAND.load(Ordering::Relaxed))
            }
            _ => return,
        };
        let hand = u8::from(hand == 1);
        LAST_USE_HAND.store(hand, Ordering::Relaxed);
        // `sendActiveHand`: only while the server wants the data.
        if net::client().server_wants_data {
            self.send_play(payload(P::ACTIVEHAND, &[hand]));
        }
    }

    /// The bow tracker's DRAW (`BowTracker.doProcess`): the draw before the release, then 0
    /// after it. Here the game's release goes out a tick later (hands.rs), so the 0 waits for
    /// it (Guess: at most 20 ticks).
    pub(in crate::game) fn vivecraft_send_draw(&self, draw: f32) {
        if draw > 0.0 {
            self.vivecraft_send(P::DRAW, &net::float_data(draw));
            RELEASED.store(false, Ordering::Relaxed);
            DRAW_ZERO_WAIT.store(-1, Ordering::Relaxed);
        } else {
            DRAW_ZERO_WAIT.store(0, Ordering::Relaxed);
        }
    }

    /// CRAWL (`CrawlTracker.updateState`, only while `serverAllowsCrawling`).
    pub(in crate::game) fn vivecraft_send_crawl(&self, crawling: bool) {
        self.vivecraft_send(P::CRAWL, &[u8::from(crawling)]);
    }

    /// CLIMBING (`ClimbTracker`, as it lets go of a ladder: the server resets the fall). On
    /// Vivecraft's own integrated server the tracker resets the server player's fall distance
    /// directly; Starling's runs on its own thread, and the packet does the same there.
    pub(in crate::game) fn vivecraft_send_climbing(&self) {
        if net::client().teleport_supported {
            self.vivecraft_send(P::CLIMBING, &[]);
        }
    }

    /// Once a client tick, after the local player's (`VRPlayer.postTick`'s
    /// `NetworkHelper.sendVRPlayerPositions`, `Minecraft.tick`'s teleport warning,
    /// `LocalPlayer.sendPosition`'s TELEPORT).
    pub(in crate::game) fn vivecraft_network_tick(&mut self) {
        if self.remote.is_none() || self.player.is_none() {
            return;
        }
        // Minecraft.tick: `if (teleportWarningTimer >= 0 && --teleportWarningTimer == 0)`.
        let warn = {
            let mut c = net::client();
            if c.teleport_warning_timer >= 0 {
                c.teleport_warning_timer -= 1;
                c.teleport_warning_timer == 0
            } else {
                false
            }
        };
        if warn {
            let line = super::fnr_vivecraft_settings_page::lang("vivecraft.messages.noserverplugin");
            self.chat_line(horizon_client::text::Text::literal(line));
        }
        let Some(feet) = self.player.as_ref().map(|p| p.position) else {
            return;
        };
        // LocalPlayer.sendPosition: a direct teleport goes as TELEPORT. Guess: the game's own
        // movement packet still goes too (Starling's server takes the move from it).
        if std::mem::take(&mut net::client().teleported) {
            let mut data = Vec::with_capacity(12);
            for f in [feet.x as f32, feet.y as f32, feet.z as f32] {
                data.extend_from_slice(&f.to_be_bytes());
            }
            self.vivecraft_send(P::TELEPORT, &data);
        }
        // The bow's DRAW 0, once its release went out.
        let wait = DRAW_ZERO_WAIT.load(Ordering::Relaxed);
        if wait >= 0 {
            if RELEASED.swap(false, Ordering::Relaxed) || wait >= 20 {
                DRAW_ZERO_WAIT.store(-1, Ordering::Relaxed);
                self.vivecraft_send(P::DRAW, &net::float_data(0.0));
            } else {
                DRAW_ZERO_WAIT.store(wait + 1, Ordering::Relaxed);
            }
        }
        self.vivecraft_send_positions();
    }

    /// `NetworkHelper.sendVRPlayerPositions`: WORLDSCALE and HEIGHT when they change, then
    /// HEADDATA and CONTROLLER0/1DATA, while the server wants them.
    fn vivecraft_send_positions(&self) {
        if !net::client().server_wants_data {
            return;
        }
        let settings = mod_vivecraft::settings::shared().clone();
        let world_scale = super::fnr_vivecraft_xr::world_scale(&settings);
        let height = get_player_height(&settings);
        let (scale_changed, height_changed) = {
            let mut c = net::client();
            let changed = (c.world_scale_last != world_scale, c.height_last != height);
            c.world_scale_last = world_scale;
            c.height_last = height;
            changed
        };
        if scale_changed {
            self.vivecraft_send(P::WORLDSCALE, &net::float_data(world_scale));
        }
        if height_changed {
            self.vivecraft_send(P::HEIGHT, &net::float_data(height / net::DEFAULT_HEIGHT));
        }
        // `vrdata_world_post`: the room in the world. A standing room's floor is at the feet;
        // the room's -z faces the game's yaw (Vivecraft's rotation is pi - yaw).
        let poses = super::fnr_vivecraft_movement::vivecraft_room_poses(&settings);
        let Some(hmd) = poses.hmd else {
            return;
        };
        let anchor = poses.anchor.unwrap_or(hmd.position);
        let rotation = std::f32::consts::PI - poses.yaw.to_radians();
        let turn = rotation_y(rotation);
        let relative = |p: mod_vivecraft::Vec3| {
            let v = mod_vivecraft::Vec3::new(p.x - anchor.x, p.y, p.z - anchor.z) * world_scale;
            y_rot(v, rotation).to_array()
        };
        // getEye(CENTER) is the headset's pose.
        let head = net::pose_data(settings.seated, relative(hmd.position), turn * hmd.rotation);
        self.vivecraft_send(P::HEADDATA, &head);
        for (i, command) in [P::CONTROLLER0DATA, P::CONTROLLER1DATA].into_iter().enumerate() {
            // Guess: an untracked controller is at the head, as teleport.rs takes it.
            let c = poses.controllers[i].unwrap_or(hmd);
            let data = net::pose_data(
                settings.reverse_hands,
                relative(c.position),
                turn * c.rotation,
            );
            self.vivecraft_send(command, &data);
        }
    }

    /// The integrated server: a player's packet that the hub didn't take, before the game
    /// handles it (the mixin on `lan_guest_packet`): the `vivecraft:data` branch of the patched
    /// `ServerGamePacketListenerImpl.handleCustomPayload`.
    pub(in crate::game) fn vivecraft_guest_packet(&mut self, conn: u32, packet: &VS) {
        let VS::CustomPayload(p) = packet else {
            return;
        };
        if p.channel != CHANNEL {
            return;
        }
        let Some((uuid, name)) = self
            .lan
            .as_ref()
            .and_then(|host| host.hub.guest(conn))
            .map(|g| (g.uuid, g.name.clone()))
        else {
            return;
        };
        for action in server_handle(uuid, &name, &p.data) {
            match action {
                ServerAction::Reply(packets) => {
                    if let Some(host) = self.lan.as_ref() {
                        for data in packets {
                            host.hub.send_to(
                                conn,
                                &VC::CustomPayload(CustomPayload {
                                    channel: CHANNEL.into(),
                                    data,
                                }),
                            );
                        }
                    }
                }
                ServerAction::Message(text) => {
                    if let Some(host) = self.lan.as_ref() {
                        host.hub.send_to(
                            conn,
                            &VC::SystemChat(vplay::SystemChat {
                                content: horizon_client::lan::data::component_nbt(
                                    &serde_json::json!({ "text": text }),
                                ),
                                overlay: false,
                            }),
                        );
                    }
                }
                ServerAction::ResetFall => {
                    self.as_guest(conn, |g| {
                        if let Some(player) = g.player.as_mut() {
                            player.fall_distance = 0.0;
                        }
                    });
                }
                // Guess: Starling's hub moves the player by the movement packet the client
                // still sends with it, so `absMoveTo` is left to that.
                ServerAction::MoveTo(_) => {}
                // Guess: the hub keeps the guest's pose from its own checks; not forced here.
                ServerAction::Crawl => {}
            }
        }
    }

    /// The integrated server: `projectile`, shot by the acting player, from their hand when they
    /// are in VR (`AbstractArrow`'s and `ThrowableProjectile`'s constructors,
    /// `Projectile.shootFromRotation`, `CrossbowItem.shootProjectile`): it starts at the
    /// controller (a drawn bow: the main hand, along the pull), and its shot, aimed along the
    /// head's look, is turned to the controller's aim (a drawn bow: by the draw, at double damage).
    /// Kept: the shot's speed, spread and the shooter's own motion.
    pub(in crate::game) fn vivecraft_aim_projectile(
        &self,
        mut projectile: horizon_client::projectiles::Projectile,
    ) -> horizon_client::projectiles::Projectile {
        use horizon_client::projectiles::ProjectileKind as K;
        let (Some(_), Some(uuid)) = (self.lan_acting, self.lan_acting_uuid) else {
            return projectile;
        };
        let Some(vive) = vive_players().get(&uuid).cloned() else {
            return projectile;
        };
        let Some(player) = self.player.as_ref() else {
            return projectile;
        };
        let crossbow = projectile
            .arrow
            .as_ref()
            .and_then(|a| a.fired_from_weapon.as_ref())
            .is_some_and(|w| &*w.item == "minecraft:crossbow");
        let kind = match &projectile.kind {
            K::Arrow { .. } if crossbow => ShotKind::CrossbowArrow,
            K::Arrow { .. } => ShotKind::Arrow,
            K::Snowball | K::Egg | K::EnderPearl | K::ExperienceBottle | K::Potion(..) | K::Thrown(_) => {
                ShotKind::Throwable
            }
            _ => return projectile,
        };
        let feet = glam::DVec3::new(player.position.x, player.position.y, player.position.z);
        let look = view_vector(self.pitch, self.yaw);
        let Some(shot) = vive.shot(kind, feet, look) else {
            return projectile;
        };
        // `shootFromRotation` added the shooter's movement (not its y on the ground); a
        // crossbow's `shoot` didn't.
        let motion = if crossbow {
            glam::DVec3::ZERO
        } else {
            let m = self.known_player_movement();
            let y = if player.ground.on_ground { 0.0 } else { m.y };
            glam::DVec3::new(m.x, y, m.z)
        };
        let v = glam::DVec3::new(projectile.velocity.x, projectile.velocity.y, projectile.velocity.z);
        let turned = rotation_arc(look, shot.direction) * (v - motion) * shot.speed + motion;
        projectile.velocity = horizon_core::geometry::Vec3::new(turned.x, turned.y, turned.z);
        let at = horizon_core::geometry::Vec3::new(shot.position.x, shot.position.y, shot.position.z);
        projectile.position = at;
        projectile.previous = at;
        if shot.double_damage
            && let K::Arrow { base_damage, .. } = &mut projectile.kind
        {
            *base_damage *= 2.0;
        }
        // `Projectile.shoot`'s rotation along the new velocity.
        let horizontal = (turned.x * turned.x + turned.z * turned.z).sqrt();
        projectile.yaw = turned.x.atan2(turned.z).to_degrees() as f32;
        projectile.pitch = turned.y.atan2(horizontal).to_degrees() as f32;
        projectile.previous_yaw = projectile.yaw;
        projectile.previous_pitch = projectile.pitch;
        projectile
    }
}
