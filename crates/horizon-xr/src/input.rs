//! The Touch controllers: a pad for the game (both sticks, the triggers, grips and buttons) and,
//! while a screen is open, a pointer: the aiming hand's ray on the window moves the mouse, its
//! trigger clicks and its grip right-clicks, as QuestCraft's menus do.

use std::sync::Mutex;

use horizon_client_input::gamepad::{Button, android::Axes};
use openxr as xr;

use crate::math;

/// The controllers as one Android pad: what `pads.key` and `pads.motion` take.
#[derive(Clone, Debug, Default)]
pub struct XrPad {
    pub buttons: Vec<(Button, bool)>,
    pub axes: Axes,
}

/// What the pointer did, in the game window's pixels.
#[derive(Clone, Copy, Debug)]
pub enum Pointer {
    Moved(f64, f64),
    Left(bool),
    Right(bool),
    Middle(bool),
    /// The wheel, in lines (up positive).
    Wheel(f32),
}

/// Vivecraft's GUI (`GuiHandler.processGui`): where the main hand's ray puts the mouse on the
/// screen's quad in the room, given the controllers' aim poses (0 left, 1 right), in the
/// window's pixels.
pub(crate) type GuiMouse<'a> = &'a mut dyn FnMut(&[Option<xr::Posef>; 2]) -> Option<[f64; 2]>;

struct Shared {
    pad: Option<XrPad>,
    pointer: Vec<Pointer>,
    /// The game is in the world with no screen open: no pointer then, the triggers are the pad's.
    world: bool,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    pad: None,
    pointer: Vec::new(),
    world: false,
});

/// The most pointer events kept for a game that is not reading them.
const POINTER_QUEUE: usize = 256;
/// A held pause button's long press (Guess: SteamVR's, which OpenXR doesn't give).
const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);
/// The frames a short press's pause stays down.
const PAUSE_PULSE_FRAMES: u8 = 3;

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Vivecraft's `vivecraft.key.guiShift` (the left grip on a menu, oculus_defaults.json's
/// `/actions/gui`): Shift is held for the menu's clicks (`GuiHandler` presses GLFW key 340).
static GUI_SHIFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Shift is held on the menus by the controllers (Vivecraft's `guiShift`: the left grip), for
/// shift-clicks. A pointer modifier, not a pad button: the game ORs it into its Shift state
/// (`has_shift_down`) as it does the touch screen's latched Shift. False in a world.
pub fn gui_shift() -> bool {
    GUI_SHIFT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The controllers as a pad, once the headset has read them.
pub fn pad() -> Option<XrPad> {
    shared().pad.clone()
}

/// The pointer's events since the last call.
pub fn take_pointer() -> Vec<Pointer> {
    std::mem::take(&mut shared().pointer)
}

/// The game is in the world (`true`) or shows a screen (`false`): the pointer is for screens.
pub fn set_world_view(world: bool) {
    shared().world = world;
}

/// Whether the game is in the world, with no screen open.
pub(crate) fn world_view() -> bool {
    shared().world
}

/// Where the player looks in the world, from the headset: the game's yaw and pitch, in
/// degrees (Minecraft's: yaw 0 facing +z, pitch down positive). None off the world view.
pub fn head_look() -> Option<(f32, f32)> {
    *LOOK.lock().unwrap_or_else(|e| e.into_inner())
}

static LOOK: Mutex<Option<(f32, f32)>> = Mutex::new(None);

pub(crate) fn set_head_look(look: Option<(f32, f32)>) {
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = look;
    if look.is_none() {
        *AIMS.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
        *ROOM.lock().unwrap_or_else(|e| e.into_inner()) = (None, [0.0, 0.0]);
    }
}

/// A controller's aim in the world, in the game's axes (Minecraft's: y up, yaw 0 facing +z).
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    /// Where the controller is from the game's camera (the player's eyes), in blocks.
    pub offset: [f32; 3],
    /// Where it points, a unit vector.
    pub dir: [f32; 3],
}

/// Roomscale: how far the head is from the player's spot in the room (game axes, blocks, x and
/// z), and what the game moved the player by since the headset last read it.
static ROOM: Mutex<(Option<[f32; 2]>, [f32; 2])> = Mutex::new((None, [0.0, 0.0]));

/// How far the player walked in the room and the player has not followed yet, in the game's
/// axes (x, z), in blocks. None off the world view.
pub fn room_offset() -> Option<[f32; 2]> {
    let room = ROOM.lock().unwrap_or_else(|e| e.into_inner());
    room.0.map(|[x, z]| [x - room.1[0], z - room.1[1]])
}

/// The game moved the player by (x, z) blocks of `room_offset`.
pub fn room_moved(by: [f32; 2]) {
    let mut room = ROOM.lock().unwrap_or_else(|e| e.into_inner());
    room.1[0] += by[0];
    room.1[1] += by[1];
}

/// Takes what the game moved the player by and sets the new offset `step` makes of it, in one
/// go, so the game never sees a move counted twice.
pub(crate) fn update_room(step: impl FnOnce([f32; 2]) -> Option<[f32; 2]>) {
    let mut room = ROOM.lock().unwrap_or_else(|e| e.into_inner());
    let moved = std::mem::take(&mut room.1);
    room.0 = step(moved);
}

static AIMS: Mutex<[Option<Aim>; 2]> = Mutex::new([None, None]);

/// Where a hand's controller is and points in the world (0 left, 1 right), as Vivecraft aims
/// with it: None off the world view or while the controller is not tracked.
pub fn hand_aim(hand: usize) -> Option<Aim> {
    AIMS.lock().unwrap_or_else(|e| e.into_inner()).get(hand).copied().flatten()
}

pub(crate) fn set_hand_aims(aims: [Option<Aim>; 2]) {
    *AIMS.lock().unwrap_or_else(|e| e.into_inner()) = aims;
}

/// Vivecraft's free move (`FreeMove.CONTROLLER`): the left stick walks where the left
/// controller points, `angle` radians to the left of where the head faces, not where the head
/// does. The game walks relative to the head's yaw, so the stick turns by the difference.
pub(crate) fn steer(angle: f32) {
    let mut shared = shared();
    let Some(pad) = shared.pad.as_mut() else {
        return;
    };
    // The stick as right and forward (Android's y grows downwards).
    let (x, y) = (pad.axes.x, -pad.axes.y);
    let (s, c) = angle.sin_cos();
    let (x, y) = (x * c - y * s, x * s + y * c);
    pad.axes.x = x.clamp(-1.0, 1.0);
    pad.axes.y = (-y).clamp(-1.0, 1.0);
}

/// A haptic pulse waiting for the controllers.
#[derive(Clone, Copy, Debug)]
struct Pulse {
    /// 0 left, 1 right.
    hand: usize,
    /// When it starts.
    at: std::time::Instant,
    /// Seconds.
    duration: f32,
    /// Hz; 0 leaves it to the runtime.
    frequency: f32,
    /// 0..1.
    amplitude: f32,
}

static PULSES: Mutex<Vec<Pulse>> = Mutex::new(Vec::new());

/// The most pulses kept waiting (a game sending them faster than frames go by loses the oldest).
const PULSE_QUEUE: usize = 64;

/// Vibrates a controller (`hand` 0 left, 1 right, as [`hand_aim`]) for `duration` seconds at
/// `frequency` Hz (0: the runtime's choice) and `amplitude` (0..1), starting `delay` seconds
/// from now, as Vivecraft's `MCVR.triggerHapticPulse(controller, durationSeconds, frequency,
/// amplitude, delaySeconds)` queues one on its `HapticScheduler`. Safe from any thread: the
/// pulse is queued and goes to the runtime when the controllers are next read (each frame); a
/// pulse replaces the one the hand is playing. Nothing happens without a headset.
pub fn haptic_pulse(hand: usize, duration: f32, frequency: f32, amplitude: f32, delay: f32) {
    if hand > 1 || !(duration > 0.0) {
        return;
    }
    let at = std::time::Instant::now()
        + std::time::Duration::from_secs_f32(if delay > 0.0 { delay.min(60.0) } else { 0.0 });
    let mut pulses = PULSES.lock().unwrap_or_else(|e| e.into_inner());
    if pulses.len() >= PULSE_QUEUE {
        pulses.remove(0);
    }
    pulses.push(Pulse {
        hand,
        at,
        duration: duration.min(60.0),
        frequency: frequency.max(0.0),
        amplitude: amplitude.clamp(0.0, 1.0),
    });
}

/// The pulses due now, taken off the queue.
fn due_pulses() -> Vec<Pulse> {
    let mut pulses = PULSES.lock().unwrap_or_else(|e| e.into_inner());
    if pulses.is_empty() {
        return Vec::new();
    }
    let now = std::time::Instant::now();
    let (due, waiting) = pulses.drain(..).partition(|p| p.at <= now);
    *pulses = waiting;
    due
}

const PRESS: f32 = 0.6;
const RELEASE: f32 = 0.4;

fn held(value: f32, was: bool) -> bool {
    if was { value > RELEASE } else { value > PRESS }
}

pub(crate) struct Controls {
    set: xr::ActionSet,
    /// Kept alive for its spaces.
    _aim: xr::Action<xr::Posef>,
    _grip: xr::Action<xr::Posef>,
    trigger: xr::Action<f32>,
    squeeze: xr::Action<f32>,
    stick: xr::Action<xr::Vector2f>,
    stick_click: xr::Action<bool>,
    /// The thumb on the stick: SteamVR's wand shows its trackpad touch dot (`vive.rs`).
    stick_touch: xr::Action<bool>,
    a: xr::Action<bool>,
    b: xr::Action<bool>,
    x: xr::Action<bool>,
    y: xr::Action<bool>,
    menu: xr::Action<bool>,
    /// The controllers' vibration (`/output/haptic`), for [`haptic_pulse`].
    haptic: xr::Action<xr::Haptic>,
    hands: [xr::Path; 2],
    aim_spaces: [xr::Space; 2],
    /// The grips' spaces: the runtime's controller models sit on them.
    grip_spaces: [xr::Space; 2],
    /// The hand that points: the one whose trigger was pulled last (the right one first).
    pointing: usize,
    cursor: Option<[f64; 2]>,
    /// What the headset draws of the controllers this frame, and the cursor on the window.
    pub(crate) scene: crate::hands::Scene,
    pub(crate) cursor_uv: Option<[f32; 2]>,
    /// The sticks, for turning: the right one turns, the left with a mod's
    /// `ext::Layout::reverse_hands`.
    pub(crate) right_stick: [f32; 2],
    pub(crate) left_stick: [f32; 2],
    /// The last layout's `ext::Layout::reverse_hands` and `pause_long_press`.
    pub(crate) reverse_hands: bool,
    pub(crate) pause_long_press: bool,
    /// The last layout's `ext::Layout::pause_button_mod`: the pause button sends no Start.
    pub(crate) pause_button_mod: bool,
    /// The pause button: when it went down (with `pause_long_press`), whether that press is
    /// long already, and the frames left of a short press's pause.
    pause_held: Option<std::time::Instant>,
    pause_long: bool,
    pause_pulse: u8,
    /// The events sent so far, for the log.
    sent: u64,
    left_down: bool,
    right_down: bool,
    middle_down: bool,
    /// The GUI's left, right and middle click buttons as they were last frame (for their
    /// presses' edges).
    gui_raw: [bool; 3],
    /// The right stick's wheel on menus: the notch it is on, and when it last scrolled.
    wheel: (i8, Option<std::time::Instant>),
    triggers: [bool; 2],
    squeezes: [bool; 2],
    /// Whether the game was in the world last frame (None before the first).
    last_world: Option<bool>,
    /// The buttons held as the game went between the world and a screen ([`HeldOver`] bits):
    /// they read as up until let go.
    held_over: u16,
}

/// Bits of `Controls::held_over`.
struct HeldOver;
impl HeldOver {
    const TRIGGER: [u16; 2] = [1 << 0, 1 << 1];
    const SQUEEZE: [u16; 2] = [1 << 2, 1 << 3];
    const A: u16 = 1 << 4;
    const B: u16 = 1 << 5;
    const X: u16 = 1 << 6;
    const Y: u16 = 1 << 7;
    const MENU: u16 = 1 << 8;
    const CLICK: [u16; 2] = [1 << 9, 1 << 10];
}

impl Controls {
    pub(crate) fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
    ) -> xr::Result<Self> {
        let left = instance.string_to_path("/user/hand/left")?;
        let right = instance.string_to_path("/user/hand/right")?;
        let hands = [left, right];
        let set = instance.create_action_set("starling", "Starling", 0)?;
        let aim = set.create_action::<xr::Posef>("aim", "Aim", &hands)?;
        let grip = set.create_action::<xr::Posef>("grip", "Grip pose", &hands)?;
        let trigger = set.create_action::<f32>("trigger", "Trigger", &hands)?;
        let squeeze = set.create_action::<f32>("squeeze", "Grip", &hands)?;
        let stick = set.create_action::<xr::Vector2f>("thumbstick", "Thumbstick", &hands)?;
        let stick_click = set.create_action::<bool>("thumbstick_click", "Thumbstick click", &hands)?;
        let stick_touch = set.create_action::<bool>("thumbstick_touch", "Thumbstick touch", &hands)?;
        let a = set.create_action::<bool>("a", "A", &[])?;
        let b = set.create_action::<bool>("b", "B", &[])?;
        let x = set.create_action::<bool>("x", "X", &[])?;
        let y = set.create_action::<bool>("y", "Y", &[])?;
        let menu = set.create_action::<bool>("menu", "Menu", &[])?;
        let haptic = set.create_action::<xr::Haptic>("haptic", "Vibration", &hands)?;
        let path = |p: &str| instance.string_to_path(p);
        let mut bindings = Vec::new();
        for side in ["left", "right"] {
            let at = |input: &str| path(&format!("/user/hand/{side}/input/{input}"));
            bindings.push(xr::Binding::new(&aim, at("aim/pose")?));
            bindings.push(xr::Binding::new(&grip, at("grip/pose")?));
            bindings.push(xr::Binding::new(&trigger, at("trigger/value")?));
            bindings.push(xr::Binding::new(&squeeze, at("squeeze/value")?));
            bindings.push(xr::Binding::new(&stick, at("thumbstick")?));
            bindings.push(xr::Binding::new(&stick_click, at("thumbstick/click")?));
            bindings.push(xr::Binding::new(&stick_touch, at("thumbstick/touch")?));
            bindings.push(xr::Binding::new(
                &haptic,
                path(&format!("/user/hand/{side}/output/haptic"))?,
            ));
        }
        bindings.push(xr::Binding::new(&a, path("/user/hand/right/input/a/click")?));
        bindings.push(xr::Binding::new(&b, path("/user/hand/right/input/b/click")?));
        bindings.push(xr::Binding::new(&x, path("/user/hand/left/input/x/click")?));
        bindings.push(xr::Binding::new(&y, path("/user/hand/left/input/y/click")?));
        bindings.push(xr::Binding::new(&menu, path("/user/hand/left/input/menu/click")?));
        instance.suggest_interaction_profile_bindings(
            path("/interaction_profiles/oculus/touch_controller")?,
            &bindings,
        )?;
        session.attach_action_sets(&[&set])?;
        let aim_spaces = [
            aim.create_space(session, left, xr::Posef::IDENTITY)?,
            aim.create_space(session, right, xr::Posef::IDENTITY)?,
        ];
        let grip_spaces = [
            grip.create_space(session, left, xr::Posef::IDENTITY)?,
            grip.create_space(session, right, xr::Posef::IDENTITY)?,
        ];
        Ok(Self {
            set,
            _aim: aim,
            _grip: grip,
            grip_spaces,
            trigger,
            squeeze,
            stick,
            stick_click,
            stick_touch,
            a,
            b,
            x,
            y,
            menu,
            haptic,
            hands,
            aim_spaces,
            pointing: 1,
            cursor: None,
            scene: crate::hands::Scene::default(),
            cursor_uv: None,
            sent: 0,
            right_stick: [0.0; 2],
            left_stick: [0.0; 2],
            reverse_hands: false,
            pause_long_press: false,
            pause_button_mod: false,
            pause_held: None,
            pause_long: false,
            pause_pulse: 0,
            left_down: false,
            right_down: false,
            middle_down: false,
            gui_raw: [false; 3],
            wheel: (0, None),
            triggers: [false; 2],
            squeezes: [false; 2],
            last_world: None,
            held_over: 0,
        })
    }

    /// Sends the queued haptic pulses that are due to the controllers ([`haptic_pulse`]).
    fn apply_pulses(&self, session: &xr::Session<xr::Vulkan>) {
        for pulse in due_pulses() {
            let nanos = (f64::from(pulse.duration) * 1.0e9) as i64;
            let vibration = xr::HapticVibration::new()
                .duration(xr::Duration::from_nanos(nanos.max(1)))
                .frequency(if pulse.frequency > 0.0 {
                    pulse.frequency
                } else {
                    xr::FREQUENCY_UNSPECIFIED
                })
                .amplitude(pulse.amplitude);
            if let Err(err) = self
                .haptic
                .apply_feedback(session, self.hands[pulse.hand], &vibration)
            {
                log::debug!("Starling VR: haptic pulse: {err}");
            }
        }
    }

    /// Where the pointer last put the mouse, in the window's pixels.
    pub(crate) fn cursor(&self) -> Option<[f64; 2]> {
        self.cursor
    }

    /// Reads the controllers for the frame shown at `time` and hands the game its pad and pointer.
    /// `panel` is where the window is (None before it is placed), `size` its size in metres and
    /// `pixels` the game window's. `gui`, in the world with a screen open, is Vivecraft's
    /// pointer on the screen's quad, which takes its bindings (oculus_defaults.json's
    /// `/actions/gui`): the right trigger left-clicks, A right-clicks, the right grip
    /// middle-clicks and the right stick scrolls.
    pub(crate) fn update(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        local: &xr::Space,
        time: xr::Time,
        panel: Option<xr::Posef>,
        size: [f32; 2],
        pixels: [u32; 2],
        mut gui: Option<GuiMouse<'_>>,
    ) -> xr::Result<()> {
        session.sync_actions(&[xr::ActiveActionSet::new(&self.set)])?;
        self.apply_pulses(session);
        let f32_of = |action: &xr::Action<f32>, hand| {
            action
                .state(session, hand)
                .map(|s| if s.is_active { s.current_state } else { 0.0 })
        };
        let bool_of = |action: &xr::Action<bool>, hand| {
            action
                .state(session, hand)
                .map(|s| s.is_active && s.current_state)
        };
        let [left, right] = self.hands;
        let mut trigger = [f32_of(&self.trigger, left)?, f32_of(&self.trigger, right)?];
        let squeeze = [f32_of(&self.squeeze, left)?, f32_of(&self.squeeze, right)?];
        let stick = [left, right].map(|hand| {
            self.stick
                .state(session, hand)
                .map(|s| {
                    if s.is_active {
                        [s.current_state.x, s.current_state.y]
                    } else {
                        [0.0, 0.0]
                    }
                })
                .unwrap_or([0.0, 0.0])
        });
        self.right_stick = stick[1];
        self.left_stick = stick[0];
        let mut clicks = [
            bool_of(&self.stick_click, left)?,
            bool_of(&self.stick_click, right)?,
        ];
        for hand in 0..2 {
            let now = held(trigger[hand], self.triggers[hand]);
            if now && !self.triggers[hand] {
                self.pointing = hand;
            }
            self.triggers[hand] = now;
            self.squeezes[hand] = held(squeeze[hand], self.squeezes[hand]);
        }
        let mut shared = shared();
        let world = shared.world;
        // Where the hands are, for the headset to draw them.
        let mut hands = [None, None];
        for (hand, space) in self.aim_spaces.iter().enumerate() {
            if let Ok(location) = space.locate(local, time)
                && location.location_flags.contains(
                    xr::SpaceLocationFlags::POSITION_VALID
                        | xr::SpaceLocationFlags::ORIENTATION_VALID,
                )
            {
                hands[hand] = Some(location.pose);
            }
        }
        self.scene.hands = hands;
        let mut grips = [None, None];
        for (hand, space) in self.grip_spaces.iter().enumerate() {
            if let Ok(location) = space.locate(local, time)
                && location.location_flags.contains(
                    xr::SpaceLocationFlags::POSITION_VALID
                        | xr::SpaceLocationFlags::ORIENTATION_VALID,
                )
            {
                grips[hand] = Some(location.pose);
            }
        }
        self.scene.grips = grips;
        self.scene.laser = None;
        self.cursor_uv = None;
        // The pointer, on a screen: the aiming hand's ray on the window.
        let mut events = Vec::new();
        let mut on_window = None;
        let [a, b, x, y, menu] = [&self.a, &self.b, &self.x, &self.y, &self.menu]
            .map(|action| bool_of(action, xr::Path::NULL));
        let [mut a, mut b, mut x, mut y, mut menu] = [a?, b?, x?, y?, menu?];
        let touches = [
            bool_of(&self.stick_touch, left).unwrap_or(false),
            bool_of(&self.stick_touch, right).unwrap_or(false),
        ];
        // The inputs as they are, for the controllers drawn on the menus (`wand.rs`).
        self.scene.pads = [0, 1].map(|hand| crate::wand::PadInput {
            stick_touch: touches[hand],
            trigger: trigger[hand],
            squeeze: squeeze[hand],
            stick: stick[hand],
            stick_click: clicks[hand],
            primary: if hand == 1 { a } else { x },
            secondary: if hand == 1 { b } else { y },
            menu: hand == 0 && menu,
        });
        // Vivecraft's `GuiHandler.onScreenChanged(.., unpressKeys)` sets
        // `ignorePressesNextFrame`: an action only presses on a change (`isButtonChanged`), so a
        // button held as a screen opens or closes does nothing until it is let go and pressed
        // again (the A that opened a chest doesn't right-click its slot, the trigger that
        // clicked Back to Game doesn't attack). Guess: every button, both ways.
        {
            let mut bits = 0u16;
            for hand in 0..2 {
                if self.triggers[hand] {
                    bits |= HeldOver::TRIGGER[hand];
                }
                if self.squeezes[hand] {
                    bits |= HeldOver::SQUEEZE[hand];
                }
                if clicks[hand] {
                    bits |= HeldOver::CLICK[hand];
                }
            }
            for (on, bit) in [
                (a, HeldOver::A),
                (b, HeldOver::B),
                (x, HeldOver::X),
                (y, HeldOver::Y),
                (menu, HeldOver::MENU),
            ] {
                if on {
                    bits |= bit;
                }
            }
            if self.last_world.is_some_and(|was| was != world) {
                self.held_over = bits;
                if bits != 0 {
                    log::info!("Starling VR: buttons held over a screen change ignored until let go ({bits:#x})");
                }
            }
            self.last_world = Some(world);
            self.held_over &= bits;
            let over = |bit: u16| self.held_over & bit != 0;
            for hand in 0..2 {
                if over(HeldOver::TRIGGER[hand]) {
                    self.triggers[hand] = false;
                    trigger[hand] = 0.0;
                }
                if over(HeldOver::SQUEEZE[hand]) {
                    self.squeezes[hand] = false;
                }
                if over(HeldOver::CLICK[hand]) {
                    clicks[hand] = false;
                }
            }
            a &= !over(HeldOver::A);
            b &= !over(HeldOver::B);
            x &= !over(HeldOver::X);
            y &= !over(HeldOver::Y);
            menu &= !over(HeldOver::MENU);
        }
        // The pause button: Y, B with the mod's hands reversed (oculus_defaults_reversed.json's
        // `vivecraft.key.ingameMenuButton` on the right B). With a long press of the mod's
        // (Vivecraft's `toggleKeyboard`, the same button's `long`), SteamVR's click comes only
        // when it is let go before the long press (Guess: SteamVR's long press is taken to be
        // 0.5 s, and the click is held a few frames so the game's pad poll sees it).
        let pause_button = if self.reverse_hands { b } else { y };
        let pause = if self.pause_long_press {
            let now = std::time::Instant::now();
            if pause_button {
                let since = *self.pause_held.get_or_insert(now);
                if now.duration_since(since) >= LONG_PRESS {
                    self.pause_long = true;
                }
            } else {
                if self.pause_held.take().is_some() && !self.pause_long {
                    self.pause_pulse = PAUSE_PULSE_FRAMES;
                }
                self.pause_long = false;
            }
            let pulse = self.pause_pulse > 0;
            self.pause_pulse = self.pause_pulse.saturating_sub(1);
            pulse
        } else {
            self.pause_held = None;
            self.pause_long = false;
            self.pause_pulse = 0;
            pause_button
        };
        // The buttons, for a VR mod (`ext`; Vivecraft's bindings read them).
        crate::ext::with(|e| {
            e.buttons(&crate::ext::Buttons {
                // A menu trigger is a pointer click only. Don't expose it through the
                // controller/mod input bridge, where Minecraft can treat it as a pad button.
                trigger: [self.triggers[1] && world, self.triggers[0] && world],
                trigger_pull: if world { [trigger[1], trigger[0]] } else { [0.0; 2] },
                pointer_trigger: [self.triggers[1], self.triggers[0]],
                grip: [self.squeezes[1], self.squeezes[0]],
                primary: [a, x],
                secondary: [b, y],
                stick_click: [clicks[1], clicks[0]],
                stick: [stick[1], stick[0]],
                menu,
                pause_long: self.pause_long,
                ingame: world,
            })
        });
        // A VR mod's overlay is up (Vivecraft's radial menu or keyboard): it takes the triggers
        // and grips, so the game's attack, use and hotbar keys don't see them.
        let overlay = crate::ext::with(|e| e.overlay_up()).unwrap_or(false);
        let screen_gui = !world && gui.is_some();
        // The hand that points and clicks on menus: the right one, the left with a mod's
        // `reverse_hands` (Vivecraft's controller 0 with `reverseHands`).
        let main = if self.reverse_hands && crate::ext::has_extension() { 0 } else { 1 };
        let off = 1 - main;
        if screen_gui && let Some(gui) = gui.as_mut() {
            self.pointing = main;
            if let Some(at) = gui(&hands) {
                let moved = self
                    .cursor
                    .is_none_or(|c| (c[0] - at[0]).abs() >= 0.5 || (c[1] - at[1]).abs() >= 0.5);
                if moved {
                    self.cursor = Some(at);
                    events.push(Pointer::Moved(at[0], at[1]));
                }
                on_window = Some(at);
            }
        } else if !world && let Some(aim) = hands[main] {
            // QuestCraft points with the main (right) hand only.
            self.pointing = main;
            self.scene.laser = Some((self.pointing, 3.0, false));
            if let Some(panel) = panel
                && let Some((uv, distance)) = math::hit(aim, panel, size)
            {
                self.scene.laser = Some((self.pointing, distance, true));
                self.cursor_uv = Some(uv);
            let at = [
                f64::from(uv[0]) * f64::from(pixels[0]),
                f64::from(uv[1]) * f64::from(pixels[1]),
            ];
            let moved = self
                .cursor
                .is_none_or(|c| (c[0] - at[0]).abs() >= 0.5 || (c[1] - at[1]).abs() >= 0.5);
            if moved {
                self.cursor = Some(at);
                events.push(Pointer::Moved(at[0], at[1]));
            }
                on_window = Some(at);
            }
        }
        // Vivecraft's `/actions/gui` (oculus_defaults.json): the main hand's trigger left-clicks,
        // its A (X on the left hand) right-clicks and its grip middle-clicks; the off hand's
        // grip is Shift. With `reverseHands` (oculus_defaults_reversed.json) the left hand is
        // the main one. Without a mod the right hand is, as QuestCraft's.
        let main_primary = if main == 1 { a } else { x };
        let (left_click, right_click, middle_click) = if world {
            (false, false, false)
        } else {
            (self.triggers[main], main_primary, self.squeezes[main])
        };
        // GuiHandler.processBindingsGui: a click presses only as it goes down with the pointer
        // on the screen (`consumeClick() && mc.screen != null && flag`): one pressed off it
        // (on the mod's keyboard, say) is used up, so the pointer coming onto the screen with
        // it held doesn't press; the release goes out anywhere.
        let pressed = [left_click, right_click, middle_click];
        let rising = [0, 1, 2].map(|i| pressed[i] && !self.gui_raw[i]);
        self.gui_raw = pressed;
        if rising[0] && on_window.is_some() && !self.left_down {
            self.left_down = true;
            events.push(Pointer::Left(true));
        } else if !left_click && self.left_down {
            self.left_down = false;
            events.push(Pointer::Left(false));
        }
        if rising[1] && on_window.is_some() && !self.right_down {
            self.right_down = true;
            events.push(Pointer::Right(true));
        } else if !right_click && self.right_down {
            self.right_down = false;
            events.push(Pointer::Right(false));
        }
        if rising[2] && on_window.is_some() && !self.middle_down {
            self.middle_down = true;
            events.push(Pointer::Middle(true));
        } else if !middle_click && self.middle_down {
            self.middle_down = false;
            events.push(Pointer::Middle(false));
        }
        // The right stick's discrete scroll (`vivecraft.key.guiscrollaxis`, `scroll_mode`
        // discrete): a line as it tips, then one every 150 ms while it stays tipped. Guess: the
        // 0.6 tip and the 150 ms repeat (SteamVR's discrete scroll has its own). A pointer
        // event (the mouse wheel), never the pad's axes, so the game's pad navigation stays
        // off the menus.
        let notch = if world {
            0
        } else if stick[main][1] > 0.6 {
            1
        } else if stick[main][1] < -0.6 {
            -1
        } else {
            0
        };
        let now = std::time::Instant::now();
        if notch == 0 {
            self.wheel = (0, None);
        } else if notch != self.wheel.0
            || self.wheel.1.is_some_and(|t| now.duration_since(t).as_millis() >= 150)
        {
            self.wheel = (notch, Some(now));
            events.push(Pointer::Wheel(f32::from(notch)));
        }
        // `vivecraft.key.guiShift`: the left grip holds Shift on a menu ([`gui_shift`]).
        GUI_SHIFT.store(!world && self.squeezes[off], std::sync::atomic::Ordering::Relaxed);
        // The pad: the in-game layout only (the menus are the pointer's).
        let grip = |hand: usize| self.squeezes[hand];
        let (axes, buttons) = if world {
            // Vivecraft's in-game layout on Touch controllers (oculus_defaults.json), as the
            // game's pad buttons that do the same: right trigger attacks, A uses, the grips
            // step the hotbar, the left stick walks and its click jumps, the right stick
            // turns (the headset's snap turn) and its click sneaks, B opens the radial menu,
            // X the inventory and Y (or the menu button) the pause menu.
            // With a VR mod, Starling's layout (the user's): the left trigger uses (Vivecraft's
            // teleport, which the mod moves to B, and its radial menu to A); the mod lets the
            // use go while its own overlay or trackers hold that trigger (its `pad` mixin).
            let use_down = if crate::ext::has_extension() { self.triggers[0] } else { a };
            let axes = Axes {
                x: stick[0][0],
                // Android's y axes grow downwards.
                y: -stick[0][1],
                ltrigger: if use_down { 1.0 } else { 0.0 },
                rtrigger: if overlay { 0.0 } else { trigger[1] },
                ..Axes::default()
            };
            let buttons = vec![
                (Button::South, clicks[0]),
                (Button::North, x),
                // A and B are the mod's with one (Starling's layout: the radial menu and
                // teleport, read on the game's side), B Vivecraft's radial menu otherwise.
                // (The pause: B with the mod's hands reversed; on a short press's release with
                // its long press.)
                // With `pause_button_mod` the mod does the pause button's click (Vivecraft's
                // `keyMenuButton`: a press that closes its radial menu or keyboard doesn't pause).
                (Button::Start, (pause && !self.pause_button_mod) || menu),
                (Button::LeftBumper, grip(0) && !overlay),
                (Button::RightBumper, grip(1) && !overlay),
                (Button::RightStick, clicks[1]),
            ];
            (axes, buttons)
        } else {
            // Menus are controlled only by the pointer: the laser, the right trigger's click,
            // A's right click, the right grip's middle click, the right stick's wheel and the
            // left grip's Shift (Vivecraft's `/actions/gui`). Don't also send either stick,
            // buttons or grips through gamepad navigation (ChatGPT's fix: the game's pad
            // navigation took the menu pointer away from the laser).
            let buttons = Vec::new();
            (Axes::default(), buttons)
        };
        // Every button the other layout uses is reported too, so a switch leaves none held.
        let mut buttons = buttons;
        for button in [
            Button::South,
            Button::East,
            Button::West,
            Button::North,
            Button::Start,
            Button::DPadRight,
            Button::LeftBumper,
            Button::RightBumper,
            Button::LeftStick,
            Button::RightStick,
        ] {
            if !buttons.iter().any(|(b, _)| *b == button) {
                buttons.push((button, false));
            }
        }
        shared.pad = Some(XrPad { buttons, axes });
        // Every press and release is logged (the menus' clicks are traced from them); the moves
        // only at first.
        let buttons_changed = events.iter().any(|e| !matches!(e, Pointer::Moved(..)));
        if !events.is_empty() && (self.sent < 20 || buttons_changed) {
            log::info!(
                "Starling VR: pointer {events:?} (world {world}, screen quad {screen_gui}, on window {})",
                on_window.is_some()
            );
        }
        self.sent += events.len() as u64;
        // A game not reading the pointer: the oldest moves go first, never a press or a
        // release (a lost release leaves the button held in the game's menus).
        while shared.pointer.len() + events.len() > POINTER_QUEUE {
            let Some(i) = shared.pointer.iter().position(|e| matches!(e, Pointer::Moved(..))) else {
                break;
            };
            shared.pointer.remove(i);
        }
        shared.pointer.append(&mut events);
        Ok(())
    }
}
