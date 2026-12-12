//! Starling VR: what each eye draws besides the world, as Vivecraft_118's `GameRenderer` draws it
//! in its eye passes, worked out on the game's side each frame and handed to the renderer
//! (`xr_bridge::set_view_marks`): the crosshair where the main controller's ray ends
//! (`renderCrosshairAtDepth`), the shadow under the feet (`renderVrShadow`, "blue circle
//! buddy"), the view-blocking blocks around the head (`setupOverlayStatus`, for each eye's
//! `renderFaceInBlock`) and the comfort vignette. Also the hands' fade (`SwingTracker.getItemFade`)
//! and the menu hand (`renderMainMenuHand`), which `hand_geometry` builds. A VR mod's settings
//! come through `xr_bridge::view_options` (Vivecraft's defaults until it sets them).
use super::*;
use glam::{DMat4, DVec3};
use horizon_client_render::xr_bridge::{
    self, Blockers, EyeEffects, Mark, PointerMode, ViewMarks, ViewOptions,
};

impl Game<'_> {
    /// Hands this frame's marks to the renderer. `alpha` is the frame's camera partial tick.
    pub(super) fn xr_view_publish(&self, alpha: f64) {
        if !xr_bridge::active() {
            return;
        }
        let o = xr_bridge::view_options();
        let marks = ViewMarks {
            crosshair: self.xr_crosshair(&o),
            shadow: self.xr_shadow(&o, alpha),
            blockers: self.xr_blockers(),
            fov_reduction: o.fov_reduction,
            effects: self.xr_eye_effects(alpha as f32),
        };
        xr_bridge::set_view_marks(marks);
    }

    /// The player's part of Vivecraft's per-eye post pass (`Minecraft.renderSingleView`'s
    /// `postprocesseye`, read by `fovreduction.fsh`), at partial tick `partial`: the hurt flash
    /// and low-health pulse (`redalpha`), freezing (`bluealpha`), sleeping (`blackalpha`), the
    /// pumpkin, and the eye in water (`GameRenderer.setupOverlayStatus`'s `inwater`). Not
    /// ported: `isWalkingAbout`'s 0.5 black (no walkabout binding); `inportal`, which
    /// Vivecraft_118 never sets (its portal swirl never shows).
    fn xr_eye_effects(&self, partial: f32) -> EyeEffects {
        let Some(p) = self.player.as_ref() else {
            return EyeEffects::default();
        };
        // `Util.getMillis() / 1000`: seconds on a clock of its own.
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let time = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
        let alive = !p.health.dead_or_dying();
        let eye_y = p.position.y + f64::from(p.dimensions.eye_height);
        // `setupOverlayStatus`: not for a spectator or a dead player (no menu room in the world).
        let in_water =
            alive && !self.spectator() && self.eye_in_water(p.position.x, eye_y, p.position.z);
        // `getArmor(3)` is the head; `!hasTag() || CustomModelData == 0`. Guess: 26.x's
        // `custom_model_data` component stands for the tag.
        let pumpkin = self.armor[0].as_ref().is_some_and(|s| {
            &*s.item == "minecraft:carved_pumpkin"
                && s.extra.as_ref().is_none_or(|d| {
                    !d.other.iter().any(|(k, _)| k == "minecraft:custom_model_data")
                })
        });
        let max = p
            .attributes
            .key("minecraft:max_health")
            .and_then(|k| {
                p.attributes
                    .value(Some(k), horizon_world::attribute_map::ValueKind::Computed)
                    .ok()
            })
            .unwrap_or(20.0) as f32;
        // `healthpercent = (1 - health / max - 0.5) * 0.75`.
        let health = (1.0 - p.health.health() / max.max(f32::MIN_POSITIVE) - 0.5) * 0.75;
        let hurt = p.health.hurt_animation_time as f32 - partial;
        let duration = p.health.hurt.hurt_duration as f32;
        let mut red = if hurt > 0.0 && duration > 0.0 {
            // The hurt flash: `healthpercent + sin((t/d)^4 · π) · 0.5`.
            let t = hurt / duration;
            health + (t * t * t * t * std::f32::consts::PI).sin() * 0.5
        } else if self.creative {
            0.0
        } else {
            // The low-health pulse.
            (f64::from(health) * ((2.5 * time) / (f64::from(1.0 - health) + 0.1)).sin().abs())
                as f32
        };
        let mut blue = 0.0;
        let freeze = p.percent_frozen();
        if freeze > 0.0 {
            blue = red.max(freeze / 2.0);
            red = 0.0;
        }
        let black = if self.sleeping.is_some() { 0.8 } else { 0.0 };
        EyeEffects {
            in_world: true,
            in_water,
            pumpkin,
            red,
            blue,
            black,
        }
    }

    /// A screen is open over the world (Vivecraft's `mc.screen != null`).
    fn xr_screen_open(&self) -> bool {
        self.screen != Screen::Playing || self.screen_over_playing()
    }

    /// `renderVRHands`' `menuhandright` / `menuHandleft` (`LevelRenderer.renderLevel`): the
    /// `left` or right controller shows the menu hand while a screen is open (or the mod's own
    /// reasons: the keyboard, the main hand on the hotbar).
    pub(super) fn xr_menu_hand(&self, left: bool) -> bool {
        self.xr_screen_open() || xr_bridge::view_options().menu_hands[usize::from(!left)]
    }

    /// `renderMainMenuHand`: an untextured 0.04 × 0.025 × 0.18 m box in the controller's frame
    /// (`to_world`, its run's base), from the controller back along +z toward the user, coloured
    /// 64 grey scaled by the light at the head (`getMaxLocalRawBrightness`, at least 4 of 15;
    /// Guess: the HMD's place is the player's eye).
    pub(super) fn xr_menu_hand_box(&self, to_world: glam::Mat4, out: &mut Vec<Vertex>) {
        let eye = self.eye_position().unwrap_or_default();
        let at = eye.map(|c| c.floor() as i32);
        let l = u32::from(self.world.light(at[0], at[1], at[2]));
        let (sky, block) = ((l >> 4) as i32, (l & 15) as i32);
        let raw = (sky - self.sky_darken()).max(block).max(4);
        let grey = (64.0 * raw as f32 / 15.0).round() as u32;
        let color = grey | grey << 8 | grey << 16 | 255 << 24;
        let uv = horizon_client::gfx::lightning::white_uv(&self.gui.atlas.font.white());
        let (x, y, z) = (0.02f32, 0.0125f32, 0.18f32);
        let faces: [[[f32; 3]; 4]; 6] = [
            [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]],
            [[-x, -y, z], [-x, y, z], [x, y, z], [x, -y, z]],
            [[-x, -y, 0.0], [-x, y, 0.0], [-x, y, z], [-x, -y, z]],
            [[x, -y, 0.0], [x, -y, z], [x, y, z], [x, y, 0.0]],
            [[-x, y, 0.0], [x, y, 0.0], [x, y, z], [-x, y, z]],
            [[-x, -y, 0.0], [-x, -y, z], [x, -y, z], [x, -y, 0.0]],
        ];
        for face in faces {
            for p in face {
                out.push(Vertex {
                    pos: to_world.transform_point3(glam::Vec3::from(p)).to_array(),
                    uv,
                    // Unlit and unfogged (`getPositionColorShader`), as the lightning bolt.
                    layer: 2,
                    color,
                    light: 240 | 240 << 8,
                    normal: [0; 4],
                    glint_uv: [0.0; 2],
                });
            }
        }
    }

    /// `SwingTracker.getItemFade(player, item)` for the `main` hand's arm (`item` None:
    /// `ItemStack.EMPTY`) or its item: how opaque it draws (0.1 to 1).
    pub(super) fn xr_hand_fade(&self, main: bool, item: Option<&ItemStack>) -> f32 {
        let o = xr_bridge::view_options();
        let p = self.player.as_ref();
        let mut f = self.attack_strength_scale_at(0.0).unwrap_or(1.0) * 0.75 + 0.25;
        if p.is_some_and(|p| p.shift_key_down) {
            f = 0.75;
        }
        // `lastWeaponSolid[ismainhand ? 0 : 1]`: controller 0 is the main (right) hand.
        if o.weapon_in_block[usize::from(main)] {
            f -= 0.25;
        }
        if let Some(stack) = item {
            let blocking = self
                .player_blocking(None, "minecraft:player_attack", false)
                .is_some();
            let hand = if main { Hand::Main } else { Hand::Off };
            // `p.getUseItem() != is`: this hand's item is not the one in use.
            if blocking && self.used_hand() != Some(hand) {
                f -= 0.25;
            }
            if &*stack.item == "minecraft:shield" && !blocking {
                f -= 0.25;
            }
        }
        f.clamp(0.1, 1.0)
    }

    /// Multiplies the alpha of `out[from..]` by `fade` (`ItemRenderer.fade`, `VRArmRenderer`).
    pub(super) fn xr_fade_vertices(out: &mut [Vertex], fade: f32) {
        if fade >= 1.0 {
            return;
        }
        for v in out {
            let a = (v.color >> 24) as f32 * fade;
            v.color = (v.color & 0x00ff_ffff) | (a.round().clamp(0.0, 255.0) as u32) << 24;
        }
    }

    /// `renderCrosshairAtDepth`, when `shouldRenderCrosshair`.
    fn xr_crosshair(&self, o: &ViewOptions) -> Option<Mark> {
        let shown = match o.crosshair {
            PointerMode::Always => true,
            PointerMode::WithHud => !self.ui.hide_gui,
            PointerMode::Never => false,
        };
        if !shown || o.crosshair_hidden || self.player.is_none() || self.xr_screen_open() {
            return None;
        }
        let (from, dir) = self.xr_aim()?;
        let from = DVec3::from(from);
        let dir = DVec3::from(dir).normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        // `pick`: the hit's place (`crossVec`), else the ray's end at the pick range
        // (`AimedPointAtDistance`). An entity before the block wins, as `pick_entity_hit_at`.
        let entity = self.pick_entity_hit_at().map(|(d, _)| d);
        let block = if entity.is_some() { None } else { self.pick() };
        let (cross, face, hit) = match (entity, block) {
            (Some(d), _) => (from + dir * d, None, true),
            (None, Some(h)) => (DVec3::from(h.point), Some(h.face), true),
            (None, None) => (from + dir * self.reach(), None, false),
        };
        let to = cross - from;
        let dist = to.length();
        let mut size =
            0.125 * f64::from(o.crosshair_scale) * f64::from(o.world_scale.max(0.0)).sqrt();
        if o.crosshair_scales_with_distance {
            size *= 0.3 + 0.2 * dist;
        }
        let at = cross + to.normalize_or_zero() * -0.01;
        // The controller's yaw and pitch (`VRDevicePose.getYaw/getPitch`).
        let yaw = (-dir.x).atan2(dir.z).to_degrees();
        let pitch = dir.y.clamp(-1.0, 1.0).asin().to_degrees();
        let ry = |d: f64| DMat4::from_rotation_y(d.to_radians());
        let rx = |d: f64| DMat4::from_rotation_x(d.to_radians());
        let turn = match face {
            Some([0, -1, 0]) => ry(yaw) * rx(-90.0),
            Some([0, 1, 0]) => ry(-yaw) * rx(-90.0),
            Some([1, 0, 0]) | Some([-1, 0, 0]) => ry(90.0),
            Some(_) => DMat4::IDENTITY,
            None => ry(-yaw) * rx(-pitch),
        };
        let m = DMat4::from_translation(at) * turn * DMat4::from_scale(DVec3::splat(size));
        let corner = |x: f64, y: f64| m.transform_point3(DVec3::new(x, y, 0.0)).to_array();
        // The icons' crosshair (`GUI_ICONS_LOCATION`, 15×15 at 0, 0): 26.3's `hud/crosshair`.
        let uv = self
            .gui
            .atlas
            .sprites
            .get("gui/sprites/hud/crosshair")
            .map(|r| [[r.u0, r.v1], [r.u1, r.v1], [r.u1, r.v0], [r.u0, r.v0]]);
        // `LevelRenderer.getLightColor` at the crosshair, through the lightmap. Guess: the
        // brighter of the block light and the darkened sky light, on vanilla's brightness curve.
        let b = cross.floor().as_ivec3();
        let l = u32::from(self.world.light(b.x, b.y, b.z));
        let level = ((l >> 4) as i32 - self.sky_darken()).max((l & 15) as i32).clamp(0, 15);
        let f = level as f32 / 15.0;
        let light = (f / (4.0 - 3.0 * f)).max(0.05);
        // White, half bright on a miss.
        let c = if hit { 1.0 } else { 0.5 } * light;
        Some(Mark {
            corners: [corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0), corner(-1.0, -1.0)],
            uv,
            color: [c, c, c, 1.0],
            invert: true,
            occluded: o.crosshair_occluded,
        })
    }

    /// `renderVrShadow`: a black quad (alpha 64) the size of the player's box under its
    /// interpolated feet, 0.005 up; not riding, swimming or gliding (`getRoomYOffsetFromPose`
    /// below 0; Guess: crawling counts as swimming), not dead. Over the world unless
    /// `shouldOccludeGui` (no screen, keyboard or radial, `hudOcclusion`).
    fn xr_shadow(&self, o: &ViewOptions, alpha: f64) -> Option<Mark> {
        if !o.shadow || self.riding.is_some() || self.screen == Screen::Dead {
            return None;
        }
        let p = self.player.as_ref()?;
        if p.health.dead_or_dying()
            || matches!(
                p.pose,
                horizon_client::pose::Pose::FallFlying
                    | horizon_client::pose::Pose::SpinAttack
                    | horizon_client::pose::Pose::Swimming
            )
        {
            return None;
        }
        let now = DVec3::new(p.position.x, p.position.y, p.position.z);
        let before = DVec3::new(
            self.previous_position.x,
            self.previous_position.y,
            self.previous_position.z,
        );
        let feet = before + (now - before) * alpha + DVec3::new(0.0, 0.005, 0.0);
        let half = f64::from(p.dimensions.width) / 2.0;
        let corner = |x: f64, z: f64| (feet + DVec3::new(x, 0.0, z)).to_array();
        let occluded = !self.xr_screen_open() && !o.overlay_up && o.hud_occlusion;
        Some(Mark {
            corners: [
                corner(-half, half),
                corner(-half, -half),
                corner(half, -half),
                corner(half, half),
            ],
            uv: None,
            color: [0.0, 0.0, 0.0, 64.0 / 255.0],
            invert: false,
            occluded,
        })
    }

    /// The view-blocking blocks around the eye (`setupOverlayStatus`: not for a spectator, nor
    /// a dead player). Guess: `isViewBlocking` as the game's suffocating test (26.3's
    /// near-plane test for stairs and slabs is left out: 1.18's slabs never block the view).
    fn xr_blockers(&self) -> Option<Blockers> {
        if self.spectator() || self.screen == Screen::Dead {
            return None;
        }
        let eye = self.eye_position()?;
        let origin = eye.map(|c| c.floor() as i32);
        let mut out = Blockers { origin, bits: 0 };
        let r = Blockers::RADIUS;
        for dz in -r..=r {
            for dy in -r..=r {
                for dx in -r..=r {
                    let pos = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let state = self.world.block(pos[0], pos[1], pos[2]);
                    if self.res.facts().get(state).render_shape
                        != horizon_client::blocks::RenderShape::Invisible
                        && self.state_suffocating(state)
                        && let Some(bit) = out.bit(pos)
                    {
                        out.bits |= 1 << bit;
                    }
                }
            }
        }
        Some(out)
    }
}
