//! `org.vivecraft.api.ServerVivePlayer`: what a Vivecraft server keeps of a VR player (the last
//! HEADDATA, CONTROLLER0/1DATA and DRAW payloads, world scale, height, active hand, crawling),
//! and the poses it reads from them, plus the server's handling of the `vivecraft:data` channel
//! (`ServerGamePacketListenerImpl.handleCustomPayload`'s patch).
//!
//! Positions are `f64` world coordinates; the player's position is the server player's feet.
use super::{PacketDiscriminators, Reader, VERSION_STRING, packet, write_utf};
use glam::{DQuat, DVec3, Quat, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

/// `ServerVivePlayer`.
#[derive(Clone, Debug)]
pub struct ServerVivePlayer {
    pub hmd_data: Option<Vec<u8>>,
    pub controller0data: Option<Vec<u8>>,
    pub controller1data: Option<Vec<u8>>,
    pub draw: Option<Vec<u8>>,
    pub world_scale: f32,
    pub heightscale: f32,
    pub active_hand: u8,
    pub crawling: bool,
    pub is_vr: bool,
    /// `offset`: set only by `AimFixHandler` (not ported), so zero.
    pub offset: DVec3,
}

impl Default for ServerVivePlayer {
    fn default() -> Self {
        Self {
            hmd_data: None,
            controller0data: None,
            controller1data: None,
            draw: None,
            world_scale: 1.0,
            heightscale: 1.0,
            active_hand: 0,
            crawling: false,
            is_vr: true,
            offset: DVec3::ZERO,
        }
    }
}

/// A HEADDATA/CONTROLLERnDATA payload: (flag, position, rotation w-x-y-z).
fn read_pose(data: &[u8]) -> Option<(bool, Vec3, Quat)> {
    let mut r = Reader::new(data);
    let flag = r.read_boolean()?;
    let p = Vec3::new(r.read_float()?, r.read_float()?, r.read_float()?);
    let (w, x, y, z) = (r.read_float()?, r.read_float()?, r.read_float()?, r.read_float()?);
    // `new Quaternion(w, x, y, z)`: Vivecraft's `multiply(Vector3)` doesn't normalize.
    Some((flag, p, Quat::from_xyzw(x, y, z, w)))
}

/// `Quaternion.multiply(Vector3)`: the rotation matrix of a possibly unnormalized quaternion.
fn rotate(q: Quat, v: Vec3) -> Vec3 {
    let (x2, y2, z2) = (q.x * 2.0, q.y * 2.0, q.z * 2.0);
    let (xx, yy, zz) = (q.x * x2, q.y * y2, q.z * z2);
    let (xy, xz, yz) = (q.x * y2, q.x * z2, q.y * z2);
    let (wx, wy, wz) = (q.w * x2, q.w * y2, q.w * z2);
    Vec3::new(
        (1.0 - (yy + zz)) * v.x + (xy - wz) * v.y + (xz + wy) * v.z,
        (xy + wz) * v.x + (1.0 - (xx + zz)) * v.y + (yz - wx) * v.z,
        (xz - wy) * v.x + (yz + wx) * v.y + (1.0 - (xx + yy)) * v.z,
    )
}

/// `Vec3.yRot(angle)`.
fn y_rot(v: DVec3, angle: f32) -> DVec3 {
    let (s, c) = (f64::from(angle.sin()), f64::from(angle.cos()));
    DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

impl ServerVivePlayer {
    /// `getDraw()`: the bow's draw, 0 to 1 (0 while none).
    pub fn get_draw(&self) -> f32 {
        self.draw
            .as_deref()
            .and_then(|d| Reader::new(d).read_float())
            .unwrap_or(0.0)
    }

    /// `isSeated()`: the head data's flag.
    pub fn is_seated(&self) -> bool {
        self.hmd_data
            .as_deref()
            .filter(|d| d.len() >= 29)
            .is_some_and(|d| d[0] != 0)
    }

    /// `getControllerVectorCustom(c, direction)`; `look` is the player's `getLookAngle()`.
    pub fn get_controller_vector_custom(&self, c: usize, direction: Vec3, look: DVec3) -> DVec3 {
        let data = if c == 1 {
            &self.controller1data
        } else {
            &self.controller0data
        };
        match data.as_deref().and_then(read_pose) {
            Some((_, _, q)) => rotate(q, direction).as_dvec3(),
            None => look,
        }
    }

    /// `getControllerDir(c)`: the controller's -z.
    pub fn get_controller_dir(&self, c: usize, look: DVec3) -> DVec3 {
        self.get_controller_vector_custom(c, Vec3::NEG_Z, look)
    }

    /// `getHMDDir()`.
    pub fn get_hmd_dir(&self, look: DVec3) -> DVec3 {
        match self.hmd_data.as_deref().and_then(read_pose) {
            Some((_, _, q)) => rotate(q, Vec3::NEG_Z).as_dvec3(),
            None => look,
        }
    }

    /// `getHMDPos(player)`.
    pub fn get_hmd_pos(&self, player: DVec3) -> DVec3 {
        match self.hmd_data.as_deref().and_then(read_pose) {
            Some((_, p, _)) => p.as_dvec3() + player + self.offset,
            None => player + DVec3::new(0.0, 1.62, 0.0),
        }
    }

    /// `getControllerPos(c, player, realPosition)`. Seated, a controller stands 30 cm out at
    /// 35 degrees beside the head's look and 40 cm under it (Vivecraft's own "TODO").
    pub fn get_controller_pos(&self, c: usize, player: DVec3, look: DVec3, real: bool) -> DVec3 {
        if self.controller0data.is_none() {
            return player + DVec3::new(0.0, 1.62, 0.0);
        }
        let data = if c == 0 {
            &self.controller0data
        } else {
            &self.controller1data
        };
        let Some((_, p, _)) = data.as_deref().and_then(read_pose) else {
            return player + DVec3::new(0.0, 1.62, 0.0);
        };
        if self.is_seated() && !real {
            let dir = y_rot(
                self.get_hmd_dir(look),
                (if c == 0 { -35.0f64 } else { 35.0 }).to_radians() as f32,
            );
            let dir = DVec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
            let ws = f64::from(self.world_scale);
            let at = self.get_hmd_pos(player)
                + DVec3::new(dir.x * 0.3 * ws, -0.4 * ws, dir.z * 0.3 * ws);
            // Through floats, as Vivecraft does.
            return at.as_vec3().as_dvec3();
        }
        p.as_dvec3() + player + self.offset
    }
}

/// `NetworkHelper.vivePlayers`, on the server: by player UUID.
static VIVE_PLAYERS: LazyLock<Mutex<HashMap<u128, ServerVivePlayer>>> =
    LazyLock::new(Default::default);

pub fn vive_players() -> MutexGuard<'static, HashMap<u128, ServerVivePlayer>> {
    VIVE_PLAYERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the server does about a player's `vivecraft:data` packet, beyond its own record.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerAction {
    /// Packets (channel data) to send back to the player.
    Reply(Vec<Vec<u8>>),
    /// `player.sendMessage(new TextComponent(..))`.
    Message(String),
    /// CLIMBING: `player.fallDistance = 0; aboveGroundTickCount = 0`.
    ResetFall,
    /// TELEPORT: `player.absMoveTo(x, y, z, yRot, xRot)`.
    MoveTo([f64; 3]),
    /// CRAWL on: `player.setPose(Pose.SWIMMING)`.
    Crawl,
}

/// The patched `ServerGamePacketListenerImpl.handleCustomPayload` for `vivecraft:data`, for the
/// player `uuid` named `name`.
pub fn server_handle(uuid: u128, name: &str, data: &[u8]) -> Vec<ServerAction> {
    let mut out = Vec::new();
    let mut r = Reader::new(data);
    let Some(command) = r.read_byte().and_then(PacketDiscriminators::from_byte) else {
        return out;
    };
    let rest = r.read_bytes(r.readable_bytes()).unwrap_or(&[]).to_vec();
    let mut players = vive_players();
    if command != PacketDiscriminators::VERSION && !players.contains_key(&uuid) {
        return out;
    }
    use PacketDiscriminators as P;
    match command {
        P::VERSION => {
            let mut version = Vec::new();
            write_utf(&mut version, VERSION_STRING);
            out.push(ServerAction::Reply(vec![
                packet(P::VERSION, &version),
                packet(P::REQUESTDATA, &[]),
                packet(P::CLIMBING, &[1, 0]),
                packet(P::TELEPORT, &[]),
                packet(P::CRAWL, &[]),
            ]));
            let mut player = ServerVivePlayer::default();
            // `readLine()` of the payload: "NONVR" in it marks a non-VR Vivecraft client.
            let line = String::from_utf8_lossy(&rest);
            let line = line.lines().next().unwrap_or("");
            if line.contains("NONVR") {
                out.push(ServerAction::Message(format!("NONVR: {name}")));
                player.is_vr = false;
            } else {
                out.push(ServerAction::Message(format!("VR: {name}")));
                player.is_vr = true;
            }
            players.insert(uuid, player);
        }
        P::CONTROLLER0DATA => players.get_mut(&uuid).unwrap().controller0data = Some(rest),
        P::CONTROLLER1DATA => players.get_mut(&uuid).unwrap().controller1data = Some(rest),
        P::DRAW => players.get_mut(&uuid).unwrap().draw = Some(rest),
        P::HEADDATA => players.get_mut(&uuid).unwrap().hmd_data = Some(rest),
        P::WORLDSCALE => {
            if let Some(f) = Reader::new(&rest).read_float() {
                players.get_mut(&uuid).unwrap().world_scale = f;
            }
        }
        P::HEIGHT => {
            if let Some(f) = Reader::new(&rest).read_float() {
                players.get_mut(&uuid).unwrap().heightscale = f;
            }
        }
        P::TELEPORT => {
            let mut t = Reader::new(&rest);
            if let (Some(x), Some(y), Some(z)) = (t.read_float(), t.read_float(), t.read_float()) {
                out.push(ServerAction::MoveTo([f64::from(x), f64::from(y), f64::from(z)]));
            }
        }
        // CLIMBING falls through to ACTIVEHAND in Vivecraft, whose readByte then throws on
        // CLIMBING's empty payload: only the fall reset happens.
        P::CLIMBING => out.push(ServerAction::ResetFall),
        P::ACTIVEHAND => {
            if let Some(hand) = rest.first() {
                let p = players.get_mut(&uuid).unwrap();
                p.active_hand = *hand;
                if p.is_seated() {
                    p.active_hand = 0;
                }
            }
        }
        P::CRAWL => {
            if let Some(b) = rest.first() {
                let p = players.get_mut(&uuid).unwrap();
                p.crawling = *b != 0;
                if p.crawling {
                    out.push(ServerAction::Crawl);
                }
            }
        }
        P::MOVEMODE | P::REQUESTDATA | P::UBERPACKET | P::SETTING_OVERRIDE => {}
    }
    out
}

/// What `AbstractArrow`'s, `ThrowableProjectile`'s and `Projectile.shootFromRotation`'s patches
/// make of a VR player's shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VrShot {
    /// Where the projectile starts.
    pub position: DVec3,
    /// The direction it is shot in (`shootFromRotation`'s pitch and yaw from it).
    pub direction: DVec3,
    /// The factor on its speed (`pVelocity *= getDraw()` for a drawn bow, else 1).
    pub speed: f64,
    /// `setBaseDamage(getBaseDamage() * 2)` for a drawn bow.
    pub double_damage: bool,
}

/// The kinds of shot the patches tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotKind {
    /// An `AbstractArrow` from a bow (`shootFromRotation`).
    Arrow,
    /// An arrow from a crossbow (`CrossbowItem.shootProjectile`'s patch: the controller's
    /// direction, no draw).
    CrossbowArrow,
    /// A `ThrowableProjectile` (snowball, egg, ender pearl, bottle).
    Throwable,
    /// A `ThrownTrident` (`AbstractArrow`'s constructor; `shootFromRotation` leaves the bow's
    /// draw to the other arrows: `!(this instanceof ThrownTrident)`).
    Trident,
}

impl ServerVivePlayer {
    /// The shot of `kind` for a player at `player` (feet) looking along `look`; None for a
    /// player who isn't in VR.
    pub fn shot(&self, kind: ShotKind, player: DVec3, look: DVec3) -> Option<VrShot> {
        if !self.is_vr {
            return None;
        }
        let hand = usize::from(self.active_hand.min(1));
        let mut pos = self.get_controller_pos(hand, player, look, false);
        let mut dir = self.get_controller_dir(hand, look);
        let drawn = !self.is_seated() && self.get_draw() > 0.0;
        let bow_dir = || {
            (self.get_controller_pos(1, player, look, false)
                - self.get_controller_pos(0, player, look, false))
            .normalize_or_zero()
        };
        Some(match kind {
            ShotKind::Arrow | ShotKind::CrossbowArrow | ShotKind::Trident => {
                // The constructor: from the hand, one block along its aim (the bow: from the
                // main hand along the off hand's pull).
                let mut aim = dir;
                if drawn {
                    aim = bow_dir();
                    pos = self.get_controller_pos(0, player, look, false);
                }
                let position = pos + aim;
                let mut speed = 1.0;
                let mut double_damage = false;
                if kind == ShotKind::Arrow && drawn {
                    dir = bow_dir();
                    speed = f64::from(self.get_draw());
                    double_damage = true;
                }
                VrShot { position, direction: dir, speed, double_damage }
            }
            ShotKind::Throwable => VrShot {
                position: pos + dir * f64::from(0.6f32),
                direction: dir,
                speed: 1.0,
                double_damage: false,
            },
        })
    }
}

/// The rotation from one direction to another, for turning a shot's velocity.
pub fn rotation_arc(from: DVec3, to: DVec3) -> DQuat {
    let (from, to) = (from.normalize_or_zero(), to.normalize_or_zero());
    if from == DVec3::ZERO || to == DVec3::ZERO {
        return DQuat::IDENTITY;
    }
    DQuat::from_rotation_arc(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::pose_data;

    #[test]
    fn version_answers_and_registers() {
        let uuid = 0x1234;
        let mut v = vec![0];
        v.extend_from_slice(b"Vivecraft 1.18.2  jrbudda-VR-3-r6");
        let actions = server_handle(uuid, "Steve", &v);
        assert!(matches!(&actions[0], ServerAction::Reply(r) if r.len() == 5));
        assert_eq!(actions[1], ServerAction::Message("VR: Steve".into()));
        let head = packet(PacketDiscriminators::CONTROLLER0DATA, &pose_data(false, [0.0, 1.0, 0.0], Quat::IDENTITY));
        server_handle(uuid, "Steve", &head);
        let p = vive_players().get(&uuid).cloned().unwrap();
        let at = p.get_controller_pos(0, DVec3::new(10.0, 64.0, 0.0), DVec3::Z, false);
        assert!((at - DVec3::new(10.0, 65.0, 0.0)).length() < 1e-6);
        assert!((p.get_controller_dir(0, DVec3::Z) - DVec3::NEG_Z).length() < 1e-6);
    }
}
