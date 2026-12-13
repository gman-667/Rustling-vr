//! Geometry the frame builds on the CPU each time it draws: the breaking cracks (`cracks`), the sun,
//! moon and stars (`celestial_geometry`), the first-person hand and arm (`hand_geometry`,
//! `first_person_arm`) and the rain and snow around the camera (`weather_geometry`).
use super::*;

impl Game<'_> {
    /// The cracks to draw and their stage sprite's atlas origin: our own mining and the
    /// other players' (`renderBlockDestroyAnimation`: within 32 blocks of the camera, the
    /// furthest progress on each block).
    pub(super) fn cracks(&self, camera: glam::DVec3) -> Vec<([i32; 3], [f32; 2])> {
        let names = crack_stage_names(self.settings.improved_transparency);
        let mut stages: Vec<([i32; 3], u32)> = Vec::new();
        let mut add = |pos: [i32; 3], stage: u32| match stages.iter_mut().find(|c| c.0 == pos) {
            Some(c) => c.1 = c.1.max(stage),
            None => stages.push((pos, stage)),
        };
        if let Some(m) = &self.mining
            && let Some(stage) = m.stage()
        {
            add(m.pos, u32::from(stage));
        }
        let now = self.world.game_time;
        for (pos, stage, at) in self.destroying.values() {
            if now.saturating_sub(*at) <= 400 {
                add(*pos, u32::from(*stage));
            }
        }
        stages
            .into_iter()
            .filter(|(pos, _)| {
                let d = glam::DVec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]))
                    + 0.5
                    - camera;
                d.length_squared() <= 1024.0
            })
            .filter(|(pos, _)| {
                let state = self.world.block(pos[0], pos[1], pos[2]);
                self.res.facts().get(state).destroy_overlay
            })
            .filter_map(|(pos, stage)| {
                let name = names.get(stage as usize)?;
                let r = self.gui.atlas.sprites.get(*name)?;
                Some((pos, [r.u0, r.v0]))
            })
            .collect()
    }
    /// SkyRenderer.renderSunMoonAndStars: bodies on a frame rotated Y -90 then X by angle.
    /// Returns the sun and moon quads, and the stars' frame and brightness
    /// (the renderer keeps their geometry, built once). The bodies fade with
    /// the rain (`rainBrightness = 1 - rainLevel`, their colour's alpha).
    pub(super) fn celestial_geometry(
        &self,
        sky: &horizon_client::environment::Sky,
        rain: f32,
    ) -> (Vec<Vertex>, Option<(glam::Mat4, f32)>) {
        let body_color =
            0x00FF_FFFF | (((1.0 - rain).clamp(0.0, 1.0) * 255.0).round() as u32) << 24;
        let mut out = Vec::new();
        let atlas = &self.gui.atlas;
        let frame = |angle: f32| {
            glam::Mat4::from_rotation_y((-90.0f32).to_radians())
                * glam::Mat4::from_rotation_x(angle.to_radians())
        };
        let mut body = |name: &str, angle: f32, size: f32, moon: bool| {
            let Some(r) = atlas.sprites.get(name).copied() else {
                return;
            };
            // How brightly HDR output lets the body shine (mesher::hdr_tier):
            // the moon at the low tier, not the sun's.
            let tier = if moon {
                horizon_client::mesher::LOW
            } else {
                horizon_client::mesher::VERY_BRIGHT
            };
            let m = frame(angle);
            let corners = [(-size, -size), (size, -size), (size, size), (-size, size)];
            // buildCelestialQuad (sun) vs buildMoonPhases: the moon's UVs run
            // the other way round.
            let uv = if moon {
                [[r.u1, r.v1], [r.u0, r.v1], [r.u0, r.v0], [r.u1, r.v0]]
            } else {
                [[r.u0, r.v0], [r.u1, r.v0], [r.u1, r.v1], [r.u0, r.v1]]
            };
            for ((x, z), uv) in corners.iter().zip(uv) {
                let p = m.transform_point3(glam::Vec3::new(*x, 100.0, *z));
                out.push(Vertex {
                    normal: [0; 4],
                    pos: p.to_array(),
                    uv,
                    layer: 2 | u32::from(tier) << 16,
                    color: body_color,
                    light: 0,

                    glint_uv: [0.0, 0.0],
                });
            }
        };
        body("environment/celestial/sun", sky.sun_angle, 30.0, false);
        let phases = [
            "full_moon",
            "waning_gibbous",
            "third_quarter",
            "waning_crescent",
            "new_moon",
            "waxing_crescent",
            "first_quarter",
            "waxing_gibbous",
        ];
        let phase = phases[(self.view_day_time() / 24000).rem_euclid(8) as usize];
        body(
            &format!("environment/celestial/moon/{phase}"),
            sky.moon_angle,
            20.0,
            true,
        );
        // SkyRenderer.renderStars: the static star buffer on the same frame.
        let stars =
            (sky.star_brightness > 0.0).then(|| (frame(sky.star_angle), sky.star_brightness));
        (out, stars)
    }
    /// `renderPlayerHand` (`AvatarRenderer.renderHand`): the player's own
    /// `left` or right arm with its skin at pose `m`, in its rest pose
    /// turned 0.1 radians outwards. Mods are asked first (`RenderArmEvent`)
    /// and may draw at `m` or leave the arm out.
    pub(super) fn first_person_arm(
        &self,
        left: bool,
        m: glam::Mat4,
        light: u32,
        partial: f32,
        out: &mut Vec<Vertex>,
    ) {
        if mod_api::__private::listened(mod_api::HookId::RenderArm) {
            let eye = self.eye_position().unwrap_or_default();
            let mut draw = BlockEntityDraw::posed(
                partial,
                self.world.game_time,
                light,
                eye.map(|c| c.floor() as i32),
                m,
                horizon_client::block_entity_render::diffuse_lights(self.dim == Dim::Nether),
                std::mem::take(out),
            )
            .animated(self.animation_time());
            let mut canceled = false;
            self.native_render_arm(
                self.own_uuid(),
                self.own_entity_id(),
                left,
                &mut draw,
                &mut canceled,
            );
            *out = draw.into_vertices();
            if canceled {
                return;
            }
        }
        let slim = self.player_model.as_ref().is_some_and(|m| m.slim);
        let Some(arm) = self.res.player_arm(slim, left).as_ref() else {
            return;
        };
        // The player's own skin, as the inventory's model shows it.
        let sprites = &self.gui.atlas.sprites;
        let Some(r) = self
            .player_model
            .as_ref()
            .and_then(|m| m.skin.as_deref())
            .and_then(|skin| sprites.get(skin))
            .or_else(|| sprites.get("entity/player/wide/steve"))
            .copied()
        else {
            return;
        };
        let z_rot = if left { -0.1 } else { 0.1 };
        let pose = |p: &horizon_client::mobs::Part| {
            let mut pose = p.pose;
            pose[3] = 0.0;
            pose[4] = 0.0;
            pose[5] = if p.name == arm.name { z_rot } else { 0.0 };
            pose
        };
        horizon_client::mobs::render_model(arm, m, &pose, [r.u0, r.v0, r.u1, r.v1], light, 0, out);
    }
    /// FirstPersonHandsAndItemsRenderer: the right arm or the held items of
    /// both hands in view space, converted to camera-relative world space,
    /// and where the arm and each item start, with the `currentRenderedItemId`
    /// a shader pack reads for them.
    pub(super) fn hand_geometry(&mut self, alpha: f64) -> (Vec<Vertex>, Vec<(u32, i32)>) {
        let mut out = Vec::new();
        let mut runs = Vec::new();
        // Starling VR: the eyes' crosshair, shadow and blackout for this frame (`xr_view`).
        self.xr_view_publish(alpha);
        // F1 hides both; a native HUD mode may keep the hands visible. The
        // replay player's hands remain visible in first person; freecam has
        // no player-view hand.
        if !fov::studio_draws_hand(
            self.studio.flying(),
            self.ui.hands_drawn(
                self.spectator(),
                self.sleeping.is_some(),
                self.camera_type.is_first_person(),
                self.player
                    .as_ref()
                    .is_some_and(|p| !p.health.dead_or_dying()),
                self.screen == Screen::Dead,
            ),
        ) {
            return (out, runs);
        }
        let a = alpha as f32;
        let interpolated_pitch = self.player_model.as_ref().map_or(self.pitch, |model| {
            model.previous_head_pitch + a * (self.pitch - model.previous_head_pitch)
        });
        // FirstPersonHandsAndItemsRenderer: the swing goes to the hand that
        // swings; each hand has its inverse arm height (the swap scale is 1
        // for every item but spears).
        let swing = self.swing.animation(a);
        let attacks = Hand::BOTH.map(|h| {
            if self.swing.attack_hand() == h {
                swing
            } else {
                0.0
            }
        });
        let heights = self.heights.interpolated(a);
        // The hand sway: both hands turn by a tenth of the bobs' lag.
        let to_world = self.sway.to_world(a, &self.view);
        let eye = self.eye_position().unwrap_or_default();
        let light = self.world.light(
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        let packed = (u32::from(light >> 4) * 16) | ((u32::from(light & 15) * 16) << 8);
        let shown = self.hands_shown();
        let used_hand = self.used_hand();
        let spinning = self
            .player
            .as_ref()
            .is_some_and(|p| p.auto_spin_attack_ticks > 0);
        let items = self.visible_hand_items();
        let off_hand_empty = items[1].is_none();
        // Starling VR: on a headset each hand is built in its controller's own frame
        // (`xr_hand`), as Vivecraft draws both arms and both items there.
        let xr = horizon_client_render::xr_bridge::active();
        // Combat feel Legacy: a sword is held up while use is held, as 1.8.9's block looked.
        // Only the picture changes: the clicks and what they send stay 26.3's.
        let legacy_block = self.pvp_legacy_look()
            && self.right
            && self.screen == Screen::Playing
            && items[0]
                .as_ref()
                .is_some_and(|s| s.item.ends_with("_sword"))
            && match used_hand {
                None => true,
                Some(Hand::Off) => items[1]
                    .as_ref()
                    .is_some_and(|s| &*s.item == "minecraft:shield"),
                Some(Hand::Main) => false,
            };
        for (i, (hand, item)) in Hand::BOTH.into_iter().zip(items).enumerate() {
            if !shown[i] {
                continue;
            }
            let scale = item.as_ref().map_or(1.0, |stack| {
                self.pack
                    .item_renderer
                    .models
                    .swap_animation_scale(&horizon_client::item_render::stack_view(stack))
            });
            let attack = attacks[i];
            let inverse_height =
                horizon_client::first_person::equip_displacement(heights[i], scale);
            // Starling VR: the main hand on the right controller (the one every pick aims
            // with, `xr_aim`), the off hand on the left; this hand's geometry starts its own
            // run, which the renderer moves onto that controller.
            let xr_left = xr.then_some(hand == Hand::Off);
            let to_world = match xr_left {
                Some(left) => {
                    runs.push((out.len() as u32, 0));
                    xr_hand::base(left)
                }
                None => to_world,
            };
            // Vivecraft's menu hand: with a screen open (or the mod's keyboard, the hotbar) the
            // controller shows a pointer box instead of its arm and item (`renderMainMenuHand`).
            if let Some(left) = xr_left
                && self.xr_menu_hand(left)
            {
                // Starling VR: the headset draws its wand controller there instead of
                // Vivecraft's box (the user asked for wands on the menus).
                if !horizon_client_render::xr_bridge::active() {
                    self.xr_menu_hand_box(to_world, &mut out);
                }
                continue;
            }
            let vr_swing = xr_hand::swing(attack);
            let snapshot = if mod_api::__private::listened(mod_api::HookId::RenderHand) {
                item.as_ref()
                    .filter(|stack| stack.count > 0)
                    .try_into_api()
                    .ok()
            } else {
                None
            };
            let mut render = mod_api::HandRender {
                player: self.own_uuid(),
                player_entity_id: self.own_entity_id(),
                hand,
                stack: snapshot.as_ref().and_then(Option::as_ref),
                partial: a,
                interpolated_pitch,
                swing: attack,
                equip: inverse_height,
                // LightCoordsUtil.pack(block, sky), as RenderHandEvent
                // gives it, not the vertex's encoding.
                packed_light: u32::from(light & 15) << 4 | u32::from(light >> 4) << 20,
                translation: [0.0; 3],
                rotation: [0.0; 3],
                scale: 1.0,
            };
            // RenderHandEvent: the mods pose the hand, draw in it or leave vanilla's out.
            if snapshot.is_some()
                && self.render_hand_cancelled(&mut render, to_world, packed, &mut out, &mut runs)
            {
                continue;
            }
            // No mod moved the hand (always so without one): no matrices to build.
            let [x, y, z] = render.translation;
            let [pitch, yaw, roll] = render.rotation;
            let pose = [x, y, z, pitch, yaw, roll, render.scale];
            let to_world = if pose == [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0] {
                to_world
            } else {
                to_world * native_hooks::hand_pose_matrix(pose)
            };
            // The main hand on its arm, the off hand on the other one (on a headset, the
            // controller's side).
            let left = xr_left.unwrap_or(self.settings.main_hand_left != (hand == Hand::Off));
            let slim = self.player_model.as_ref().is_some_and(|m| m.slim);
            // A Legacy sword held up hides the off hand's shield.
            if hand == Hand::Off && legacy_block {
                continue;
            }
            // Vivecraft's renderArmWithItem: each controller's arm, with or without an item.
            if xr && !self.own_invisible() {
                let m = to_world * vr_swing * xr_hand::arm(left, slim);
                let from = out.len();
                self.first_person_arm(left, m, packed, a, &mut out);
                // `VRArmRenderer`: the arm fades as `getItemFade(player, ItemStack.EMPTY)`.
                let fade = self.xr_hand_fade(hand == Hand::Main, None);
                Self::xr_fade_vertices(&mut out[from..], fade);
            }
            let Some(stack) = item else {
                if xr {
                    continue;
                }
                // renderArmWithItem: only the main hand's empty arm shows,
                // on the main arm (the left one with the main hand set to
                // left), and not while the player is invisible.
                if hand == Hand::Off || self.own_invisible() {
                    continue;
                }
                // renderPlayerArm
                let m = to_world
                    * horizon_client::first_person::player_arm_pose(left, inverse_height, attack);
                runs.push((out.len() as u32, 0));
                self.first_person_arm(left, m, packed, a, &mut out);
                continue;
            };
            let item_id = self.rendered_item_id(&stack.item);
            if let Some(id) = maps::map_id(&stack)
                && xr
            {
                // Vivecraft: one map in each hand that holds one (renderMap at its Map pose).
                runs.push((out.len() as u32, item_id));
                self.held_map(to_world * vr_swing * xr_hand::map(), id, packed, &mut out);
                continue;
            }
            if let Some(id) = maps::map_id(&stack) {
                use horizon_client::first_person::{MapHold, map_arm_poses, one_handed_map_pose};
                let hold = MapHold::of(hand, off_hand_empty);
                // renderOneHandedMap and renderTwoHandedMap: the arms under
                // the map, unless the player is invisible.
                if !self.own_invisible() {
                    runs.push((out.len() as u32, 0));
                    for (arm, pose) in map_arm_poses(hold, left, self.pitch, inverse_height, attack)
                    {
                        self.first_person_arm(arm, to_world * pose, packed, a, &mut out);
                    }
                }
                runs.push((out.len() as u32, item_id));
                match hold {
                    MapHold::TwoHanded => self.two_handed_map_geometry(
                        to_world,
                        attack,
                        inverse_height,
                        id,
                        packed,
                        &mut out,
                    ),
                    MapHold::OneHanded => self.held_map(
                        to_world * one_handed_map_pose(left, inverse_height, attack),
                        id,
                        packed,
                        &mut out,
                    ),
                }
                continue;
            }
            let mut owner = self.player_owner(Some(&stack));
            // The other hand may hold an equal stack: only the used
            // hand's item is in use, only the main hand's selected.
            owner.using_this_item &= used_hand == Some(hand);
            if hand == Hand::Off {
                owner.is_selected = false;
                owner.is_carried = false;
            }
            // The hand renderer's copy of the main hand stack.
            owner.fishing_cast_with_this_item =
                self.main_hand_rod() && self.cast_rod() == Some(&stack);
            let using = owner.using_this_item && owner.use_item_remaining_ticks > 0;
            let ticks_used =
                owner.use_duration as f32 - (owner.use_item_remaining_ticks as f32 - a + 1.0);
            use horizon_client::first_person::ItemPose;
            use item_use::ItemUseState;
            let state = using.then(|| self.item_use_state(&stack));
            use horizon_core::use_animation::UseAnimation;
            let pose = match state {
                Some(ItemUseState::Spear(timing)) => ItemPose::Spear {
                    timing,
                    time_held: ticks_used,
                    ticks_since_hit: self.kinetic_hit_ticks(a),
                },
                Some(ItemUseState::Other(UseAnimation::Bow)) => ItemPose::Bow { ticks_used },
                Some(ItemUseState::Other(UseAnimation::Crossbow)) | None
                    if &*stack.item == "minecraft:crossbow"
                        || state.map(ItemUseState::animation) == Some(UseAnimation::Crossbow) =>
                {
                    let charged = stack.data().is_some_and(|d| !d.charged.is_empty());
                    ItemPose::Crossbow {
                        ticks_used: (using && !charged).then_some(ticks_used),
                        charge_duration: owner.crossbow_charge_duration as f32,
                        // Only the main hand turns a charged crossbow aside.
                        charged: charged && hand == Hand::Main,
                    }
                }
                Some(ItemUseState::Other(UseAnimation::Trident)) => {
                    ItemPose::Trident { ticks_used }
                }
                // ItemUseAnimation.BRUSH: applyBrushTransform.
                Some(ItemUseState::Other(UseAnimation::Brush)) => ItemPose::Brush {
                    remaining: owner.use_item_remaining_ticks as f32,
                    partial: a,
                },
                Some(ItemUseState::Other(animation)) => item_use::use_pose(
                    animation,
                    owner.use_item_remaining_ticks as f32,
                    owner.use_duration as f32,
                    a,
                ),
                _ if spinning => ItemPose::SpinAttack,
                // ItemInHandRenderer: a STAB swing of this hand jabs.
                _ if self
                    .swing
                    .current
                    .is_some_and(|c| c.hand == hand && c.animation.kind == 2) =>
                {
                    ItemPose::Stab
                }
                _ => ItemPose::Swing,
            };
            let mut m = to_world
                * horizon_client::first_person::item_pose(left, inverse_height, attack, pose);
            // PvP & HUD's shield size (100% is vanilla's), toward the hand holding it.
            let shield_size = self.pvp_shield_size();
            if shield_size != 100 && &*stack.item == "minecraft:shield" {
                m *= glam::Mat4::from_scale(glam::Vec3::splat(f32::from(shield_size) / 100.0));
            }
            // Seeded by the player id plus the context ordinal.
            // Vivecraft draws both hands' items with the right hand's display.
            let (context, seed) = if left && !xr {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonLeftHand,
                    3,
                )
            } else {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonRightHand,
                    4,
                )
            };
            let cit_hand = if hand == Hand::Off {
                horizon_client::cit::Hand::Off
            } else {
                horizon_client::cit::Hand::Main
            };
            let mut state =
                self.resolve_item_in_hand(&stack, context, Some(&owner), seed, cit_hand);
            // Vivecraft's applyFirstPersonItemTransforms, in the controller's frame (its block
            // items tell a 3D model from a flat one by `isGui3d`, the first layer's block light).
            if xr {
                let kind = self.xr_item_kind(&stack, state.uses_block_light());
                m = to_world * vr_swing * xr_hand::item(kind, hand == Hand::Main, using, ticks_used);
                // The Telescope type draws `spyglass_in_hand` upright with no display transform
                // (`renderModel` after `scale(0.625)`, `translate(mainHand ? -0.53 : -0.47, -0.5,
                // -0.6)`), its eyepiece where the renderer shows the scope's view
                // (`xr_scope::lens_quad`). Guess: the game's `spyglass_in_hand` model stands in
                // for Vivecraft's copy, and its layers carry no local transform.
                if kind == xr_hand::Kind::Telescope {
                    m *= xr_hand::telescope(hand == Hand::Main);
                    for layer in &mut state.layers {
                        layer.matrix = glam::Mat4::from_translation(glam::Vec3::splat(-0.5));
                    }
                }
            }
            // Combat feel Legacy: 1.8.9's pose for a flat item drawn with vanilla's display.
            if self.pvp_legacy_look()
                && !xr
                && !state.layers.is_empty()
                && state
                    .layers
                    .iter()
                    .all(|l| horizon_client::first_person::is_modern_flat_display(&l.matrix, left))
                && let Some(legacy) = horizon_client::first_person::legacy_item_pose(
                    left,
                    inverse_height,
                    attack,
                    pose,
                    hand == Hand::Main && legacy_block,
                )
            {
                m = to_world * legacy;
            }
            runs.push((out.len() as u32, item_id));
            let light = self.world.light(
                eye[0].floor() as i32,
                eye[1].floor() as i32,
                eye[2].floor() as i32,
            );
            let from = out.len();
            self.submit_item_world(
                &state,
                m,
                block_entity_render::vertex_light(light),
                &mut out,
            );
            // Vivecraft's first-person items fade (`ItemRenderer.fade`, `getItemFade`).
            if xr {
                let fade = self.xr_hand_fade(hand == Hand::Main, Some(&stack));
                Self::xr_fade_vertices(&mut out[from..], fade);
            }
        }
        // The hand has its own submit storage, which never uses improved
        // transparency (`LevelRenderer` alone calls `setUseImprovedTransparency`):
        // a held player head stays classic.
        for vertex in &mut out {
            vertex.layer &= !horizon_client::gfx::OIT_ENTITY;
        }
        (out, runs)
    }
    /// Starling VR: Vivecraft's `VivecraftItemRendering.getTransformType` for `stack`, by its
    /// id where Vivecraft tests the item's class; `gui3d` is its model's `isGui3d`.
    fn xr_item_kind(&self, stack: &ItemStack, gui3d: bool) -> xr_hand::Kind {
        use horizon_core::use_animation::UseAnimation;
        use xr_hand::Kind;
        let animation = self.item_use_animation(stack);
        if matches!(animation, UseAnimation::Eat | UseAnimation::Drink) {
            return Kind::Noms;
        }
        let id = stack.item.strip_prefix("minecraft:").unwrap_or(&stack.item);
        // `instanceof BlockItem` (an item that places a block: seeds too).
        if self.res.behaviours().item_binding(&stack.item).is_some() {
            return if id.ends_with("torch") {
                Kind::BlockStick
            } else if gui3d {
                Kind::Block3d
            } else {
                Kind::Item
            };
        }
        match id {
            _ if animation == UseAnimation::Bow => Kind::Bow,
            _ if id.ends_with("_sword") => Kind::Sword,
            "shield" => Kind::Shield,
            // Guess: 26.x's spears are held as Vivecraft holds the trident.
            "trident" => Kind::Spear,
            _ if animation == UseAnimation::Spear || id.ends_with("_spear") => Kind::Spear,
            "crossbow" => Kind::Crossbow,
            "compass" | "recovery_compass" | "clock" => Kind::Compass,
            "fishing_rod" | "carrot_on_a_stick" | "warped_fungus_on_a_stick" => Kind::ToolRod,
            // SwingTracker.isTool (DiggerItem, HoeItem, ShearsItem, ArrowItem and a few sticks);
            // Guess: the mace, which 1.18 lacks, as a tool.
            _ if id.ends_with("_pickaxe")
                || id.ends_with("_axe")
                || id.ends_with("_shovel")
                || id.ends_with("_hoe")
                || id.ends_with("arrow")
                || matches!(
                    id,
                    "shears" | "bone" | "blaze_rod" | "breeze_rod" | "stick" | "debug_stick"
                        | "flint_and_steel" | "mace"
                ) =>
            {
                Kind::Tool
            }
            "spyglass" => Kind::Telescope,
            _ => Kind::Item,
        }
    }
    /// WeatherEffectRenderer: rain and snow columns within the weather radius.
    pub(super) fn weather_geometry(
        &mut self,
        camera: glam::DVec3,
        alpha: f64,
    ) -> Vec<horizon_client::weather::Vertex> {
        use horizon_client::weather;
        let (intensity, _) = self.view_weather(alpha as f32);
        if intensity <= 0.0 {
            return Vec::new();
        }
        let atlas = &self.gui.atlas;
        let (Some(rain_tex), Some(snow_tex)) = (
            atlas.sprites.get("environment/rain").copied(),
            atlas.sprites.get("environment/snow").copied(),
        ) else {
            return Vec::new();
        };
        let (cx, cy, cz) = (
            camera.x.floor() as i32,
            camera.y.floor() as i32,
            camera.z.floor() as i32,
        );
        // The 32x32 direction table supports at most a 15-block radius.
        let radius = self.settings.weather_radius.clamp(0, 15);
        let eye = camera.to_array();
        let mut rain = Vec::new();
        let mut snow_vertices = Vec::new();
        // Saturation keeps extreme camera coordinates from overflowing the loop.
        for z in cz.saturating_sub(radius)..=cz.saturating_add(radius) {
            for x in cx.saturating_sub(radius)..=cx.saturating_add(radius) {
                let top = self.rain_height(x, z);
                let y0 = cy.saturating_sub(radius).max(top);
                let y1 = cy.saturating_add(radius).max(top);
                if y1 == y0 {
                    continue;
                }
                let Some(snow) = self.precipitation(x, cy, z) else {
                    continue;
                };
                let parameters = self.weather_parameters.get(x, z);
                let light = self.world.light(x, top.max(cy), z);
                let coords = i32::from(light & 15) << 4 | i32::from(light >> 4) << 20;
                // Only light brightening is needed here; UV phases stay zero.
                let lc = if snow {
                    let (block, sky) = (coords >> 4 & 15, coords >> 20 & 15);
                    ((block * 3 + 15) / 4) << 4 | ((sky * 3 + 15) / 4) << 20
                } else {
                    coords
                };
                let column = weather::Column {
                    x,
                    z,
                    bottom_y: y0,
                    top_y: y1,
                    u_offset: 0.0,
                    v_offset: 0.0,
                    light_coords: lc,
                };
                let r = if snow { snow_tex } else { rain_tex };
                let vertices = weather::vertices(
                    &column,
                    parameters,
                    snow,
                    eye,
                    radius,
                    intensity,
                    [r.u0, r.v0, r.u1 - r.u0, r.v1 - r.v0],
                );
                if snow {
                    snow_vertices.extend(vertices);
                } else {
                    rain.extend(vertices);
                }
            }
        }
        // Vanilla draws every rain column before the snow ones.
        rain.extend(snow_vertices);
        rain
    }
}

// `destroy_stage_0` .. `destroy_stage_9`: the sprite name by stage, so the
// lookup does not format a string per crack.
const DESTROY_STAGES: [&str; 10] = [
    "block/destroy_stage_0",
    "block/destroy_stage_1",
    "block/destroy_stage_2",
    "block/destroy_stage_3",
    "block/destroy_stage_4",
    "block/destroy_stage_5",
    "block/destroy_stage_6",
    "block/destroy_stage_7",
    "block/destroy_stage_8",
    "block/destroy_stage_9",
];
// `ModelBakery.DESTROY_STAGES_OIT`: with improved transparency the cracks are
// ordinary translucent quads (`OIT_CRUMBLING`) and use their own sprites.
const DESTROY_STAGES_OIT: [&str; 10] = [
    "block/destroy_oit_stage_0",
    "block/destroy_oit_stage_1",
    "block/destroy_oit_stage_2",
    "block/destroy_oit_stage_3",
    "block/destroy_oit_stage_4",
    "block/destroy_oit_stage_5",
    "block/destroy_oit_stage_6",
    "block/destroy_oit_stage_7",
    "block/destroy_oit_stage_8",
    "block/destroy_oit_stage_9",
];

/// The crack sprites drawn: with improved transparency vanilla's own OIT set.
fn crack_stage_names(improved_transparency: bool) -> &'static [&'static str; 10] {
    if improved_transparency {
        &DESTROY_STAGES_OIT
    } else {
        &DESTROY_STAGES
    }
}

/// The crack's sprite size (and stage 0's origin) the crumbling shaders read: of the set drawn,
/// as a resource pack may replace one set and not the other (a 32x pack's `destroy_stage_*`
/// beside vanilla's 16x `destroy_oit_stage_*`, #11164).
pub(super) fn crumbling_sprite(
    sprites: &std::collections::HashMap<String, horizon_client::hud::Rect>,
    improved_transparency: bool,
) -> [f32; 4] {
    sprites
        .get(crack_stage_names(improved_transparency)[0])
        .map_or([0.0; 4], |r| [r.u0, r.v0, r.u1 - r.u0, r.v1 - r.v0])
}

#[cfg(test)]
mod crumbling_sprite_tests {
    use super::*;

    #[test]
    fn the_crack_takes_the_size_of_the_set_it_draws() {
        let rect = |u0: f32, size: f32| horizon_client::hud::Rect {
            u0,
            v0: 0.0,
            u1: u0 + size,
            v1: size,
            w: 16,
            h: 16,
        };
        // A pack's 32x destroy stages beside vanilla's 16x OIT stages, in a 1024-wide atlas.
        let sprites = std::collections::HashMap::from([
            ("block/destroy_stage_0".to_owned(), rect(0.0, 32.0 / 1024.0)),
            (
                "block/destroy_oit_stage_0".to_owned(),
                rect(0.5, 16.0 / 1024.0),
            ),
        ]);
        assert_eq!(
            crumbling_sprite(&sprites, false),
            [0.0, 0.0, 32.0 / 1024.0, 32.0 / 1024.0]
        );
        assert_eq!(
            crumbling_sprite(&sprites, true),
            [0.5, 0.0, 16.0 / 1024.0, 16.0 / 1024.0]
        );
    }
}

/// Starling VR: Vivecraft's first-person hands (`ItemInHandRenderer.renderArmWithItem` in its VR
/// patch, `VivecraftItemRendering.applyFirstPersonItemTransforms`), in its controller's frame.
///
/// The transform chain (see `horizon_client_render::xr_bridge::hand_space`):
/// - Vivecraft's controller frame is the controller pose with SteamVR's "tip" component
///   (MCVR.updateAim: `controllerPose * getControllerComponentTransform("tip")`), and
///   QuestCraft's OpenXR port uses the OpenXR *aim* pose for it (MCOpenXR: `aimSpace` into
///   `controllerPose`; the grip only gives `handRotation`). So the frame here is the aim pose:
///   x right, y up, -z where the controller points, in metres, 1 m to the block
///   (`worldScale` 1).
/// - `GameRenderer.SetupRenderingAtController` puts the pose stack there; everything below is
///   multiplied after it, in Vivecraft's order (a PoseStack's `translate`/`mulPose` are
///   post-multiplications, as glam's `a * b` with `b` applied first).
/// - The game builds each hand in that frame, at `base(left)` in camera-relative space; the
///   renderer takes `base` back off and puts the controller's aim pose (`Eye::hands`) there.
pub(super) mod xr_hand {
    use glam::{Mat4, Vec3};

    fn rx(d: f32) -> Mat4 {
        Mat4::from_rotation_x(d.to_radians())
    }
    fn ry(d: f32) -> Mat4 {
        Mat4::from_rotation_y(d.to_radians())
    }
    fn rz(d: f32) -> Mat4 {
        Mat4::from_rotation_z(d.to_radians())
    }
    fn t(x: f32, y: f32, z: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, y, z))
    }

    /// Where the `left` or right controller's hand is built, in camera-relative space.
    pub(in crate::game) fn base(left: bool) -> Mat4 {
        Mat4::from_translation(Vec3::from(horizon_client_render::xr_bridge::hand_space(left)))
    }

    /// `transformFirstPersonVR` with `swingType` Attack (Vivecraft's default): the hand
    /// tips 30 degrees about a point 0.2 behind it while it swings.
    pub(in crate::game) fn swing(progress: f32) -> Mat4 {
        if progress == 0.0 {
            return Mat4::IDENTITY;
        }
        let pi = std::f32::consts::PI;
        let tip = if progress > 0.5 {
            (progress * pi + pi).sin()
        } else {
            (progress * 3.0 * pi).sin()
        };
        t(0.0, 0.0, 0.2) * rx(tip * 30.0) * t(0.0, 0.0, -0.2)
    }

    /// `renderPlayerArm` (VR): the arm 0.4 of the model's size, its hand end at the controller
    /// and the shoulder end 0.3 behind it along +z, centred on the controller's axis.
    pub(in crate::game) fn arm(left: bool, slim: bool) -> Mat4 {
        let f = if left { -1.0 } else { 1.0 };
        Mat4::from_scale(Vec3::splat(0.4))
            * t(if slim { 0.345 } else { 0.375 } * -f, 0.0, if slim { 0.785 } else { 0.75 })
            * rx(-90.0)
            * ry(180.0)
    }

    /// The Map transform type, before vanilla's `renderMap` (`held_map`).
    pub(in crate::game) fn map() -> Mat4 {
        t(0.0, 0.16, -0.075) * rx(-45.0) * Mat4::from_scale(Vec3::splat(0.75))
    }

    /// `renderArmWithItem`'s Telescope model, after the item transform: `scale(0.625)`,
    /// `translate(mainHand ? -0.53 : -0.47, -0.5, -0.6)` on the model's own 0..1 block, here
    /// on the item's layers centred on 0 (their -0.5 taken into the offset).
    pub(in crate::game) fn telescope(main_hand: bool) -> Mat4 {
        Mat4::from_scale(Vec3::splat(0.625)) * t(if main_hand { -0.03 } else { 0.03 }, 0.0, -0.1)
    }

    /// `VivecraftItemTransformType`, as `getTransformType` picks it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::game) enum Kind {
        /// Also Block_Item (a flat block item).
        Item,
        Block3d,
        BlockStick,
        Shield,
        Sword,
        Tool,
        ToolRod,
        /// Bow_Roomscale (Guess: the bow tracker on, as it is standing; Bow_Roomscale_Drawing's
        /// aim along the arrow is not ported).
        Bow,
        Spear,
        Noms,
        Crossbow,
        Telescope,
        Compass,
    }

    /// `applyFirstPersonItemTransforms` with `gunAngle` 0 (QuestCraft never sets it: OpenXR
    /// has no "tip"/"handgrip" components), before the item's own FIRST_PERSON_RIGHT_HAND
    /// display. `ticks_used` counts a trident's charge while `using`.
    pub(in crate::game) fn item(kind: Kind, main_hand: bool, using: bool, ticks_used: f32) -> Mat4 {
        let k = if main_hand { 1.0 } else { -1.0 };
        let mut pre = Mat4::IDENTITY;
        let mut scale = 0.7;
        let (mut x, mut y, mut z) = (-0.05, 0.005, 0.0);
        let mut rotation = rx(-110.0);
        match kind {
            // Swords and tools (Vivecraft's arrows also turn 180 degrees first: not ported).
            Kind::Sword | Kind::Tool => {}
            Kind::Telescope => {
                rotation = Mat4::IDENTITY;
                (x, y, z) = (0.0, 0.0, 0.0);
            }
            Kind::Item => {
                rotation = rz(180.0) * rx(-135.0);
                scale = 0.4;
                x += 0.08;
                z -= 0.08;
            }
            Kind::Noms => {
                rotation = rz(180.0) * rx(-135.0);
                z += 0.02;
                x += 0.08;
                scale = 0.4;
            }
            Kind::Compass => {
                rotation = ry(90.0) * rx(25.0);
                scale = 0.4;
            }
            Kind::Block3d => {
                scale = 0.3;
                z -= 0.1;
                x += 0.05;
            }
            Kind::BlockStick => {
                rotation = rx(-45.0);
                y -= 0.105;
                z -= 0.1;
            }
            Kind::ToolRod => {
                z -= 0.15;
                y -= 0.02;
                x += 0.05;
                rotation *= rx(40.0);
                scale = 0.8;
            }
            Kind::Crossbow => {
                x += 0.01;
                z -= 0.02;
                y -= 0.02;
                scale = 0.5;
                rotation = ry(10.0);
            }
            Kind::Bow => {
                // Bow_Roomscale turns the stack itself before the rest.
                pre = rx(-110.0);
                rotation = Mat4::IDENTITY;
                y -= 0.25;
                z += 0.025;
                x -= 0.0225;
                scale = 1.0;
            }
            Kind::Spear => {
                rotation = Mat4::IDENTITY;
                x -= 0.135;
                z += 0.575;
                scale = 0.6;
                let charge = if using { ticks_used.clamp(0.0, 10.0) } else { 0.0 };
                rotation *= rx(-65.0);
                z += -0.75 + charge / 10.0 * 0.25;
            }
            Kind::Shield => {
                scale = 0.4;
                y += 0.21;
                if k > 0.0 {
                    rotation *= rx(105.0);
                    x += 0.11;
                } else {
                    rotation *= rx(115.0);
                    x -= 0.015;
                }
                z += 0.1;
                // Raised while blocking (Vivecraft also eases it in with the equip height).
                if using {
                    rotation *= rx(k * 5.0) * rz(-5.0);
                    y -= 0.12;
                    if k > 0.0 {
                        z -= 0.1;
                        x += 0.04;
                    } else {
                        z -= 0.11;
                        x += 0.19;
                    }
                    rotation *= ry(k * 90.0);
                }
                rotation *= ry(k * -90.0);
            }
        }
        pre * t(x, y, z) * rotation * Mat4::from_scale(Vec3::splat(scale))
    }
}
