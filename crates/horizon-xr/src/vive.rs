//! The real HTC Vive wand on the menus, from a copy of SteamVR's own render model the player puts
//! on the headset themselves (`controllers/vr_controller_vive_1_5/` or
//! `controllers/vive_controller/` in the Starling folder: the files of
//! `SteamVR\resources\rendermodels\vr_controller_vive_1_5`). Valve's model is not ours to ship,
//! so it is never in the repo or the APK; without it (or on any error reading it) the original
//! wand of `wand.rs` is drawn instead.
//!
//! The folder's JSON (`vr_controller_vive_1_5.json`) names each component's OBJ (`body`,
//! `trigger`, `trackpad`, `trackpad_touch`, `lgrip`, `rgrip`, `button`, `sys_button`, `led`,
//! `status`, ...; all in the controller's frame: metres, +y up, -z forward), its `motion` and
//! its `visibility`; the whole-controller OBJ beside them is not one of them, so it is not drawn.
//! The motions are driven from the Quest controller's raw inputs: the trigger turns about its
//! hinge, the grips turn in, the trackpad and its touch dot follow the stick, the menu and system
//! buttons press in. The model sits on the grip pose by SteamVR's `grip` component. SteamVR's
//! Vive wand is ambidextrous: both hands use it.

use std::path::{Path, PathBuf};

use crate::wand::PadInput;

/// A textured corner: position, normal (unit), texture coordinate (0,0 top left).
pub(crate) type TexCorner = ([f32; 3], [f32; 3], [f32; 2]);

/// An RGBA8 (sRGB) image and its mip chain, largest first.
pub(crate) struct Image {
    pub levels: Vec<(u32, u32, Vec<u8>)>,
}

/// The raw input a motion follows (its JSON `trigger_path` / `pressed_path` / `component_path`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    Trigger,
    Grip,
    System,
    Menu,
    None,
}

impl Source {
    fn of(path: &str) -> Source {
        match path {
            "/input/trigger" | "/input/trigger/value" => Source::Trigger,
            "/input/grip/click" | "/input/grip/value" => Source::Grip,
            "/input/system/click" => Source::System,
            "/input/application_menu/click" => Source::Menu,
            _ => Source::None,
        }
    }

    /// 0 to 1. The Quest's analogue grip drives the Vive's grip click smoothly (as `wand.rs`);
    /// the system button is A/X or the left menu button, the menu button B/Y (Guess, as
    /// `wand.rs`).
    fn value(self, input: &PadInput) -> f32 {
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        match self {
            Source::Trigger => input.trigger.clamp(0.0, 1.0),
            Source::Grip => input.squeeze.clamp(0.0, 1.0),
            Source::System => on(input.primary || input.menu),
            Source::Menu => on(input.secondary),
            Source::None => 0.0,
        }
    }
}

/// A component's `motion`.
#[derive(Clone, Debug)]
enum Motion {
    None,
    /// `rotate`: about `axis` through `pivot`, `range` degrees from 0 to 1 of the input.
    Rotate { source: Source, pivot: [f32; 3], axis: [f32; 3], range: [f32; 2] },
    /// `translate`: along `axis`, `range` metres from 0 to 1 of the input.
    Translate { source: Source, axis: [f32; 3], range: [f32; 2] },
    /// `trackpad`: in the pad's frame (`center`, turned by `rotate_xyz`), tilted on a press
    /// (`press_rotation_x` / `_y`, degrees from -1 to 1), shifted on a press (`press_translate`)
    /// and, for the touch dot, to where the thumb is (`touch_translate_x` / `_y`, metres from
    /// -1 to 1).
    Trackpad {
        center: [f32; 3],
        axes: [[f32; 3]; 3],
        press_rotation_x: [f32; 2],
        press_rotation_y: [f32; 2],
        press_translate: [f32; 3],
        touch_x: Option<[f32; 2]>,
        touch_y: Option<[f32; 2]>,
    },
}

/// A component's `visibility`: by default, and while the pad is touched or pressed. (`scroll`
/// never applies: there is no scroll-wheel binding here.)
#[derive(Clone, Copy, Debug)]
struct Visibility {
    default: bool,
    touch: Option<bool>,
    press: Option<bool>,
}

struct Mesh {
    corners: Vec<TexCorner>,
    texture: usize,
}

struct Part {
    motion: Motion,
    visibility: Visibility,
    is_touch: bool,
    meshes: Vec<Mesh>,
}

/// The model, ready to pose.
pub(crate) struct Model {
    parts: Vec<Part>,
    pub textures: Vec<Image>,
    /// SteamVR's `grip` in the model's frame: its origin and its axes.
    grip_origin: [f32; 3],
    grip_axes: [[f32; 3]; 3],
    /// The trackpad's frame (centre, axes) for the touch highlight when there is no touch mesh.
    pad: Option<([f32; 3], [[f32; 3]; 3])>,
    /// The folder it was read from.
    pub folder: PathBuf,
}

/// One frame's controller in the grip pose's frame: textured triangles by texture, and flat
/// ones (the touch highlight when the model has no `trackpad_touch`).
pub(crate) struct Posed {
    pub batches: Vec<Vec<TexCorner>>,
    pub flat: Vec<crate::wand::Corner>,
}

/// The folders' names under `controllers/`: SteamVR's current Vive wand, then the older one.
const NAMES: [&str; 2] = ["vr_controller_vive_1_5", "vive_controller"];

/// Where the model is looked for, the first first: shared storage's Starling folder (where the
/// player can `adb push` it), then the game folder in use and the app's own files.
pub(crate) fn folders() -> Vec<PathBuf> {
    let mut bases = vec![PathBuf::from("/sdcard/Starling")];
    for key in ["HORIZON_HOME", "HORIZON_PRIVATE"] {
        if let Some(dir) = std::env::var_os(key) {
            let dir = PathBuf::from(dir);
            if !bases.contains(&dir) {
                bases.push(dir);
            }
        }
    }
    bases
        .iter()
        .flat_map(|base| NAMES.map(|name| base.join("controllers").join(name)))
        .collect()
}

/// Loads the model from the first of [`folders`] that has one.
pub(crate) fn load() -> Result<Model, (PathBuf, String)> {
    let folders = folders();
    let Some(folder) = folders.iter().find(|f| f.join("body.obj").is_file()) else {
        return Err((folders[0].clone(), "no body.obj".into()));
    };
    load_from(folder).map_err(|err| (folder.clone(), err))
}

fn three(v: &serde_json::Value) -> Option<[f32; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32])
}

fn two(v: &serde_json::Value) -> Option<[f32; 2]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
}

/// `rotate_xyz` (degrees) as axes (the columns of R = Rz Ry Rx). Guess: that order (only x is
/// set where it matters here); right-handed, as the trigger's `[0, -17]` about +x swinging its
/// foot back towards the handle shows.
fn axes_of(rotate: [f32; 3]) -> [[f32; 3]; 3] {
    let [rx, ry, rz] = rotate.map(f32::to_radians);
    let axis = |v: [f32; 3]| rot_z(rot_y(rot_x(v, rx), ry), rz);
    [axis([1.0, 0.0, 0.0]), axis([0.0, 1.0, 0.0]), axis([0.0, 0.0, 1.0])]
}

fn rot_x(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]]
}

fn rot_y(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]]
}

fn rot_z(v: [f32; 3], a: f32) -> [f32; 3] {
    let (s, c) = a.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]
}

/// `v` turned `angle` radians about the unit `axis` (Rodrigues).
fn rot_about(v: [f32; 3], axis: [f32; 3], angle: f32) -> [f32; 3] {
    let (s, c) = angle.sin_cos();
    add(add(scale(v, c), scale(cross(axis, v), s)), scale(axis, dot(axis, v) * (1.0 - c)))
}

fn lerp(range: [f32; 2], t: f32) -> f32 {
    range[0] + (range[1] - range[0]) * t
}

/// The folder's render model JSON: the first `.json` with a `components` object.
fn model_json(folder: &Path) -> Result<serde_json::Value, String> {
    let mut jsons: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
        .collect();
    jsons.sort();
    for path in jsons {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        if json["components"].is_object() {
            return Ok(json);
        }
    }
    Err("no render model JSON (vr_controller_vive_1_5.json)".into())
}

fn motion_of(m: &serde_json::Value) -> Motion {
    let source = ["trigger_path", "pressed_path", "component_path"]
        .iter()
        .find_map(|k| m[*k].as_str())
        .map_or(Source::None, Source::of);
    let range = two(&m["value_mapping"]).unwrap_or([0.0; 2]);
    match m["type"].as_str() {
        Some("rotate") => Motion::Rotate {
            source,
            pivot: three(&m["pivot"]).unwrap_or([0.0; 3]),
            axis: normalize(three(&m["axis"]).unwrap_or([1.0, 0.0, 0.0])),
            range: range.map(f32::to_radians),
        },
        Some("translate") => Motion::Translate {
            source,
            axis: normalize(three(&m["axis"]).unwrap_or([0.0, -1.0, 0.0])),
            range,
        },
        Some("trackpad") => Motion::Trackpad {
            center: three(&m["center"]).unwrap_or([0.0; 3]),
            axes: axes_of(three(&m["rotate_xyz"]).unwrap_or([0.0; 3])),
            press_rotation_x: two(&m["press_rotation_x"]).unwrap_or([0.0; 2]).map(f32::to_radians),
            press_rotation_y: two(&m["press_rotation_y"]).unwrap_or([0.0; 2]).map(f32::to_radians),
            press_translate: three(&m["press_translate"]).unwrap_or([0.0; 3]),
            touch_x: two(&m["touch_translate_x"]),
            touch_y: two(&m["touch_translate_y"]),
        },
        _ => Motion::None,
    }
}

fn load_from(folder: &Path) -> Result<Model, String> {
    let json = model_json(folder)?;
    let components = json["components"].as_object().ok_or("no components")?;
    let mut names: Vec<&String> = components.keys().collect();
    names.sort();
    let mut textures: Vec<(String, Image)> = Vec::new();
    let mut parts = Vec::new();
    let mut pad = None;
    for name in names {
        let component = &components[name];
        let Some(file) = component["filename"].as_str() else {
            // Pose-only components (`tip`, `grip`, `base`, `openxr_*`): nothing to draw.
            continue;
        };
        let vis = &component["visibility"];
        let visibility = Visibility {
            default: vis["default"].as_bool().unwrap_or(true),
            touch: vis["touch"].as_bool(),
            press: vis["press"].as_bool(),
        };
        // Never shown here (`status` by default; the scroll-wheel parts only in scroll mode).
        if !visibility.default && visibility.touch != Some(true) && visibility.press != Some(true) {
            continue;
        }
        let motion = motion_of(&component["motion"]);
        let path = folder.join(file);
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))?;
        let obj = parse_obj(&text).map_err(|e| format!("{file}: {e}"))?;
        let mut meshes = Vec::new();
        for (material, corners) in obj.groups {
            if corners.is_empty() {
                continue;
            }
            let file = texture_for(folder, &obj.mtllibs, material.as_deref(), &stem)?;
            let texture = match textures.iter().position(|(f, _)| *f == file) {
                Some(i) => i,
                None => {
                    let bytes = std::fs::read(folder.join(&file)).map_err(|e| format!("{file}: {e}"))?;
                    let (w, h, rgba) = horizon_client_render::hud::decode_bytes(&bytes)
                        .map_err(|e| format!("{file}: {e}"))?;
                    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
                        return Err(format!("{file}: empty image"));
                    }
                    textures.push((file, Image { levels: mips(w, h, rgba) }));
                    textures.len() - 1
                }
            };
            meshes.push(Mesh { corners, texture });
        }
        if meshes.is_empty() {
            continue;
        }
        if name == "trackpad"
            && let Motion::Trackpad { center, axes, .. } = &motion
        {
            pad = Some((*center, *axes));
        }
        parts.push(Part { motion, visibility, is_touch: name == "trackpad_touch", meshes });
    }
    if !components.contains_key("body") || parts.is_empty() {
        return Err("no body".into());
    }
    // SteamVR's `grip` component: Guess, the pose its OpenXR runtime gives as the grip pose
    // (`/input/grip/pose`), so the model sits in the hand as on a Vive. `handgrip` is the
    // same turn 1.8 cm higher; `openxr_handmodel` is where a hand model goes.
    let grip = &components.get("grip").unwrap_or(&serde_json::Value::Null)["component_local"];
    let grip_origin = three(&grip["origin"]).unwrap_or([0.0, -0.015, 0.097]);
    let grip_axes = axes_of(three(&grip["rotate_xyz"]).unwrap_or([5.037, 0.0, 0.0]));
    Ok(Model {
        parts,
        textures: textures.into_iter().map(|(_, i)| i).collect(),
        grip_origin,
        grip_axes,
        pad,
        folder: folder.to_path_buf(),
    })
}

/// The texture file of a material: its `map_Kd` in the OBJ's `.mtl`, else `<component>.png`,
/// else the folder's colour texture (SteamVR's `onepointfive_texture.png`; not `*_spec` nor the
/// thumbnail).
fn texture_for(folder: &Path, mtllibs: &[String], material: Option<&str>, name: &str) -> Result<String, String> {
    for lib in mtllibs {
        let Ok(text) = std::fs::read_to_string(folder.join(lib)) else { continue };
        let mut current: Option<&str> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(m) = line.strip_prefix("newmtl ") {
                current = Some(m.trim());
            } else if let Some(file) = line.strip_prefix("map_Kd ")
                && (material.is_none() || current == material)
            {
                // The file name is the last word (options such as `-s` come before it).
                let file = file.split_whitespace().last().unwrap_or_default();
                let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
                if folder.join(file).is_file() {
                    return Ok(file.to_string());
                }
            }
        }
    }
    let own = format!("{name}.png");
    if folder.join(&own).is_file() {
        return Ok(own);
    }
    let mut pngs: Vec<String> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| {
            let f = f.to_ascii_lowercase();
            f.ends_with(".png") && !f.contains("spec") && !f.contains("thumbnail")
        })
        .collect();
    pngs.sort();
    pngs.into_iter().next().ok_or_else(|| format!("{name}: no texture"))
}

/// What the touch highlight lights in (linear), when there is no `trackpad_touch` mesh.
const LIT: [f32; 3] = [0.2, 0.5, 1.0];

impl Model {
    /// The controller as `input` has it now, in the grip pose's frame.
    pub(crate) fn pose(&self, input: &PadInput) -> Posed {
        let mut batches: Vec<Vec<TexCorner>> = (0..self.textures.len()).map(|_| Vec::new()).collect();
        let mut flat = Vec::new();
        let [sx, sy] = input.stick;
        let tilt = (sx * sx + sy * sy).sqrt();
        // The stick within the unit circle, as a trackpad's position.
        let k = if tilt > 1.0 { 1.0 / tilt } else { 1.0 };
        let (px, py) = (sx * k, sy * k);
        let pressed = input.stick_click;
        // Guess: a thumb on the stick (or the stick pushed, if the runtime reports no touch).
        let touched = input.stick_touch || tilt > 0.08 || pressed;
        let has_touch = self.parts.iter().any(|p| p.is_touch);
        for part in &self.parts {
            let v = part.visibility;
            let shown = if pressed && v.press.is_some() {
                v.press == Some(true)
            } else if touched && v.touch.is_some() {
                v.touch == Some(true)
            } else {
                v.default
            };
            if !shown {
                continue;
            }
            // The part's motion, as a map of points and one of directions.
            let moved: Box<dyn Fn([f32; 3], bool) -> [f32; 3]> = match part.motion.clone() {
                Motion::None => Box::new(|p, _| p),
                Motion::Rotate { source, pivot, axis, range } => {
                    let angle = lerp(range, source.value(input));
                    Box::new(move |p, dir| {
                        if dir {
                            rot_about(p, axis, angle)
                        } else {
                            add(rot_about(sub(p, pivot), axis, angle), pivot)
                        }
                    })
                }
                Motion::Translate { source, axis, range } => {
                    let shift = scale(axis, lerp(range, source.value(input)));
                    Box::new(move |p, dir| if dir { p } else { add(p, shift) })
                }
                Motion::Trackpad { center, axes, press_rotation_x, press_rotation_y, press_translate, touch_x, touch_y } => {
                    // In the pad's frame (x right, y up off the pad, z back): the dot moves to
                    // where the thumb is (`touch_translate_x` along x, `_y` along z); a press
                    // sinks it and tips the pad towards the side pressed. Guess:
                    // `press_rotation_x` turns about the pad's x by the thumb's y and
                    // `press_rotation_y` about its z by the thumb's x (as the signs, the side
                    // pressed going down, suggest); the touch and press shifts are in the
                    // frame turned by `rotate_xyz`.
                    let touch = match (touch_x, touch_y) {
                        (Some(tx), Some(ty)) => [lerp(tx, (px + 1.0) * 0.5), 0.0, lerp(ty, (py + 1.0) * 0.5)],
                        _ => [0.0; 3],
                    };
                    let (ax, az, shift) = if pressed {
                        (
                            lerp(press_rotation_x, (py + 1.0) * 0.5),
                            lerp(press_rotation_y, (px + 1.0) * 0.5),
                            press_translate,
                        )
                    } else {
                        (0.0, 0.0, [0.0; 3])
                    };
                    let [x, y, z] = axes;
                    Box::new(move |p, dir| {
                        let local = |d: [f32; 3]| [dot(d, x), dot(d, y), dot(d, z)];
                        let world = |l: [f32; 3]| add(add(scale(x, l[0]), scale(y, l[1])), scale(z, l[2]));
                        if dir {
                            return world(rot_x(rot_z(local(p), az), ax));
                        }
                        let q = add(local(sub(p, center)), touch);
                        let q = add(rot_x(rot_z(q, az), ax), shift);
                        add(center, world(q))
                    })
                }
            };
            for mesh in &part.meshes {
                let out = &mut batches[mesh.texture];
                out.reserve(mesh.corners.len());
                for (p, n, uv) in &mesh.corners {
                    out.push((self.to_grip(moved(*p, false)), self.dir_to_grip(moved(*n, true)), *uv));
                }
            }
        }
        if !has_touch
            && touched
            && let Some((centre, [x, y, z])) = self.pad
        {
            // A highlight disc where the thumb is, just over the pad's top. Guess: its sizes.
            let r = 0.004;
            let reach = 0.016;
            let sink = if pressed { -0.001 } else { 0.0 };
            let at = |lx: f32, lz: f32| add(add(centre, add(scale(x, lx), scale(z, lz))), scale(y, 0.0055 + sink));
            let (cx, cz) = (px * reach, -py * reach);
            let n = self.dir_to_grip(y);
            const SEGMENTS: usize = 16;
            for i in 0..SEGMENTS {
                let rim = |i: usize| {
                    let (s, c) = (i as f32 / SEGMENTS as f32 * std::f32::consts::TAU).sin_cos();
                    at(cx + c * r, cz + s * r)
                };
                for p in [at(cx, cz), rim(i), rim(i + 1)] {
                    flat.push((vec(self.to_grip(p)), vec(n), LIT));
                }
            }
        }
        Posed { batches, flat }
    }

    /// A point of the model's frame in the grip's.
    fn to_grip(&self, p: [f32; 3]) -> [f32; 3] {
        self.dir_to_grip(sub(p, self.grip_origin))
    }

    fn dir_to_grip(&self, d: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.grip_axes;
        [dot(d, x), dot(d, y), dot(d, z)]
    }
}

/// An OBJ's triangles by material, and its material libraries.
struct Obj {
    mtllibs: Vec<String>,
    groups: Vec<(Option<String>, Vec<TexCorner>)>,
}

/// Reads `v`, `vt`, `vn`, `f` (quads and polygons fanned into triangles; 1-based or negative
/// indices; `v`, `v/vt`, `v//vn`, `v/vt/vn`), `usemtl` and `mtllib`. A face with no normals
/// gets its own; `vt` is flipped to a top-left origin (checked: SteamVR's `led.obj` lands on
/// the texture's green LED only flipped).
fn parse_obj(text: &str) -> Result<Obj, String> {
    let (mut v, mut vt, mut vn) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new(), Vec::<[f32; 3]>::new());
    let mut obj = Obj { mtllibs: Vec::new(), groups: vec![(None, Vec::new())] };
    let floats = |words: &mut std::str::SplitWhitespace<'_>, n: usize| -> Result<Vec<f32>, String> {
        let out: Vec<f32> = words.take(n).map(|w| w.parse::<f32>().map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
        if out.len() < n.min(2) {
            return Err("short line".into());
        }
        Ok(out)
    };
    let index = |word: &str, len: usize| -> Result<Option<usize>, String> {
        if word.is_empty() {
            return Ok(None);
        }
        let i: i64 = word.parse().map_err(|_| format!("bad index {word}"))?;
        let i = if i < 0 { len as i64 + i } else { i - 1 };
        if i < 0 || i as usize >= len {
            return Err(format!("index {word} out of range"));
        }
        Ok(Some(i as usize))
    };
    for (number, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default();
        let mut words = line.split_whitespace();
        let Some(tag) = words.next() else { continue };
        let at = |e: String| format!("line {}: {e}", number + 1);
        match tag {
            "v" => {
                let f = floats(&mut words, 3).map_err(at)?;
                v.push([f[0], f[1], *f.get(2).unwrap_or(&0.0)]);
            }
            "vt" => {
                let f = floats(&mut words, 2).map_err(at)?;
                vt.push([f[0], 1.0 - f[1]]);
            }
            "vn" => {
                let f = floats(&mut words, 3).map_err(at)?;
                vn.push(normalize([f[0], f[1], *f.get(2).unwrap_or(&0.0)]));
            }
            "mtllib" => obj.mtllibs.extend(words.map(str::to_string)),
            "usemtl" => obj.groups.push((words.next().map(str::to_string), Vec::new())),
            "f" => {
                let mut face = Vec::new();
                for word in words {
                    let mut it = word.split('/');
                    let p = index(it.next().unwrap_or_default(), v.len()).map_err(at)?.ok_or_else(|| at("no position".into()))?;
                    let t = index(it.next().unwrap_or_default(), vt.len()).map_err(at)?;
                    let n = index(it.next().unwrap_or_default(), vn.len()).map_err(at)?;
                    face.push((v[p], n.map(|n| vn[n]), t.map_or([0.0; 2], |t| vt[t])));
                }
                if face.len() < 3 {
                    continue;
                }
                let own = normalize(cross(sub(face[1].0, face[0].0), sub(face[2].0, face[0].0)));
                let out = &mut obj.groups.last_mut().expect("a group").1;
                for i in 1..face.len() - 1 {
                    for c in [face[0], face[i], face[i + 1]] {
                        out.push((c.0, c.1.unwrap_or(own), c.2));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(obj)
}

/// `rgba`'s mip chain (2x2 box filter, sRGB values averaged as they are), largest first.
fn mips(w: u32, h: u32, rgba: Vec<u8>) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(w, h, rgba)];
    loop {
        let (w, h, src) = levels.last().expect("a level");
        let (w, h) = (*w, *h);
        if w == 1 && h == 1 {
            break;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for ch in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        sum += u32::from(src[((sy * w + sx) * 4 + ch) as usize]);
                    }
                    out[((y * nw + x) * 4 + ch) as usize] = (sum / 4) as u8;
                }
            }
        }
        levels.push((nw, nh, out));
    }
    levels
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 1e-9 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

fn vec(a: [f32; 3]) -> crate::math::Vec3 {
    crate::math::Vec3 { x: a[0], y: a[1], z: a[2] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_and_polygons_fan_into_triangles() {
        let text = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0.5 1.5 0\nvt 0 0\nvn 0 0 1\nf 1/1/1 2/1/1 3/1/1 4/1/1\nf -5//1 -4//1 -3//1 -2//1 -1//1\n";
        let obj = parse_obj(text).unwrap();
        let corners: usize = obj.groups.iter().map(|g| g.1.len()).sum();
        assert_eq!(corners, (2 + 3) * 3);
        assert_eq!(obj.groups[0].1[0].2, [0.0, 1.0]);
    }

    #[test]
    fn mips_end_at_one_texel() {
        let levels = mips(5, 3, vec![255; 5 * 3 * 4]);
        assert_eq!(levels.last().map(|l| (l.0, l.1)), Some((1, 1)));
        assert!(levels.iter().all(|l| l.2.len() == (l.0 * l.1 * 4) as usize));
    }
}
