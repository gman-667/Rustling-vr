//! The runtime's own controller models (`XR_FB_render_model`): on a Quest 3 its Touch Plus
//! controllers, as binary glTF. Only the shapes are read (the meshes' triangles and normals,
//! and each material's base colour); the textures (KTX2) are left out, so the controllers are
//! drawn in their materials' flat colours, lit from above.

use openxr as xr;
use serde_json::Value;

use crate::math::Vec3;

/// A controller's model, in its grip pose's frame (metres).
pub(crate) struct Model {
    /// Triangle corners: the position, its normal and the material's colour.
    pub corners: Vec<(Vec3, Vec3, [f32; 3])>,
}

/// The models' paths, left then right.
const PATHS: [&str; 2] = ["/model_fb/controller/left", "/model_fb/controller/right"];

/// Loads each hand's model: None where the runtime has none (yet: a controller asleep has none
/// until it wakes).
pub(crate) fn load(session: &xr::Session<xr::Vulkan>) -> [Option<Model>; 2] {
    let instance = session.instance();
    if instance.exts().fb_render_model.is_none() {
        return [None, None];
    }
    // The runtime wants the paths listed before it is asked about one.
    if let Err(err) = session.enumerate_render_model_paths_fb() {
        log::warn!("Starling VR: controller models: {err}");
        return [None, None];
    }
    PATHS.map(|path| {
        let path = instance.string_to_path(path).ok()?;
        let properties = session
            .get_render_model_properties_fb(
                path,
                xr::RenderModelFlagsFB::SUPPORTS_GLTF_2_0_SUBSET_1
                    | xr::RenderModelFlagsFB::SUPPORTS_GLTF_2_0_SUBSET_2,
            )
            .ok()?;
        if properties.model_key == xr::sys::RenderModelKeyFB::NULL {
            return None;
        }
        let glb = match session.load_render_model_fb(properties.model_key) {
            Ok(glb) => glb,
            Err(err) => {
                log::warn!("Starling VR: controller model {}: {err}", properties.model_name);
                return None;
            }
        };
        match parse(&glb) {
            Ok(model) => {
                log::info!(
                    "Starling VR: controller model {} ({} triangles)",
                    properties.model_name,
                    model.corners.len() / 3
                );
                Some(model)
            }
            Err(err) => {
                log::warn!("Starling VR: controller model {}: {err}", properties.model_name);
                None
            }
        }
    })
}

/// A binary glTF's triangles, every mesh of the default scene at its node's place.
fn parse(glb: &[u8]) -> Result<Model, String> {
    let u32_at = |at: usize| -> Result<u32, String> {
        glb.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| "cut short".to_string())
    };
    if glb.get(0..4) != Some(b"glTF") {
        return Err("not binary glTF".into());
    }
    let json_len = u32_at(12)? as usize;
    if u32_at(16)? != 0x4E4F_534A {
        return Err("no JSON chunk".into());
    }
    let json: Value = serde_json::from_slice(glb.get(20..20 + json_len).ok_or("cut short")?)
        .map_err(|e| format!("JSON: {e}"))?;
    let bin_at = 20 + json_len;
    let bin = if glb.len() >= bin_at + 8 && u32_at(bin_at + 4)? == 0x004E_4942 {
        let len = u32_at(bin_at)? as usize;
        glb.get(bin_at + 8..bin_at + 8 + len).ok_or("cut short")?
    } else {
        &[][..]
    };
    let doc = Doc { json: &json, bin };
    let mut corners = Vec::new();
    let scene = json["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = match json["scenes"][scene]["nodes"].as_array() {
        Some(nodes) => nodes.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect(),
        None => (0..json["nodes"].as_array().map_or(0, Vec::len)).collect(),
    };
    for root in roots {
        doc.node(root, IDENTITY, &mut corners, 0)?;
    }
    if corners.is_empty() {
        return Err("no triangles".into());
    }
    Ok(Model { corners })
}

type Mat = [[f32; 4]; 4];
const IDENTITY: Mat = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Column-major product `a * b`.
fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

fn apply(m: &Mat, p: [f32; 3], w: f32) -> Vec3 {
    let v = |r: usize| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r] * w;
    Vec3 { x: v(0), y: v(1), z: v(2) }
}

/// A node's transform: its matrix, or its translation, rotation and scale.
fn local(node: &Value) -> Mat {
    let floats = |v: &Value| -> Option<Vec<f32>> {
        v.as_array().map(|a| a.iter().filter_map(Value::as_f64).map(|f| f as f32).collect())
    };
    if let Some(m) = floats(&node["matrix"]).filter(|m| m.len() == 16) {
        return [
            [m[0], m[1], m[2], m[3]],
            [m[4], m[5], m[6], m[7]],
            [m[8], m[9], m[10], m[11]],
            [m[12], m[13], m[14], m[15]],
        ];
    }
    let t = floats(&node["translation"]).filter(|t| t.len() == 3).unwrap_or(vec![0.0; 3]);
    let r = floats(&node["rotation"]).filter(|r| r.len() == 4).unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
    let s = floats(&node["scale"]).filter(|s| s.len() == 3).unwrap_or(vec![1.0; 3]);
    let (x, y, z, w) = (r[0], r[1], r[2], r[3]);
    let rot = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    [
        [rot[0][0] * s[0], rot[0][1] * s[0], rot[0][2] * s[0], 0.0],
        [rot[1][0] * s[1], rot[1][1] * s[1], rot[1][2] * s[1], 0.0],
        [rot[2][0] * s[2], rot[2][1] * s[2], rot[2][2] * s[2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

struct Doc<'a> {
    json: &'a Value,
    bin: &'a [u8],
}

impl Doc<'_> {
    fn node(
        &self,
        index: usize,
        parent: Mat,
        out: &mut Vec<(Vec3, Vec3, [f32; 3])>,
        depth: u32,
    ) -> Result<(), String> {
        if depth > 32 {
            return Err("nodes too deep".into());
        }
        let node = &self.json["nodes"][index];
        let world = mul(&parent, &local(node));
        if let Some(mesh) = node["mesh"].as_u64() {
            for primitive in self.json["meshes"][mesh as usize]["primitives"]
                .as_array()
                .into_iter()
                .flatten()
            {
                self.primitive(primitive, &world, out)?;
            }
        }
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_u64() {
                self.node(child as usize, world, out, depth + 1)?;
            }
        }
        Ok(())
    }

    fn primitive(
        &self,
        primitive: &Value,
        world: &Mat,
        out: &mut Vec<(Vec3, Vec3, [f32; 3])>,
    ) -> Result<(), String> {
        // Triangles only (mode 4, the default).
        if primitive["mode"].as_u64().unwrap_or(4) != 4 {
            return Ok(());
        }
        let attributes = &primitive["attributes"];
        let Some(position) = attributes["POSITION"].as_u64() else {
            return Ok(());
        };
        let positions = self.floats(position as usize, 3)?;
        let normals = match attributes["NORMAL"].as_u64() {
            Some(n) => Some(self.floats(n as usize, 3)?),
            None => None,
        };
        let indices: Vec<usize> = match primitive["indices"].as_u64() {
            Some(i) => self.indices(i as usize)?,
            None => (0..positions.len()).collect(),
        };
        let material = &self.json["materials"][primitive["material"].as_u64().unwrap_or(u64::MAX) as usize];
        let factor = material["pbrMetallicRoughness"]["baseColorFactor"].as_array();
        let textured = !material["pbrMetallicRoughness"]["baseColorTexture"].is_null();
        let color = match factor {
            Some(c) if c.len() >= 3 && !textured => {
                let c = |i: usize| c[i].as_f64().unwrap_or(1.0) as f32;
                [c(0), c(1), c(2)]
            }
            // A texture's colours are not read: the Touch controllers' plastic, near black.
            _ => [0.11, 0.11, 0.12],
        };
        for triangle in indices.chunks_exact(3) {
            let corner = |i: usize| -> Option<(Vec3, Vec3)> {
                let p = *positions.get(i)?;
                let n = normals.as_ref().and_then(|n| n.get(i).copied());
                Some((apply(world, [p[0], p[1], p[2]], 1.0), n.map_or(Vec3 { x: 0.0, y: 1.0, z: 0.0 }, |n| {
                    let v = apply(world, [n[0], n[1], n[2]], 0.0);
                    let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt().max(1e-6);
                    Vec3 { x: v.x / l, y: v.y / l, z: v.z / l }
                })))
            };
            let (Some(a), Some(b), Some(c)) = (corner(triangle[0]), corner(triangle[1]), corner(triangle[2]))
            else {
                return Err("an index past its vertices".into());
            };
            for (p, n) in [a, b, c] {
                out.push((p, n, color));
            }
        }
        Ok(())
    }

    /// An accessor's bytes: the slice of its buffer view, its element size and stride.
    fn view(&self, accessor: &Value, element: usize) -> Result<(&[u8], usize, usize), String> {
        if !accessor["sparse"].is_null() {
            return Err("sparse accessors".into());
        }
        let view = &self.json["bufferViews"][accessor["bufferView"].as_u64().ok_or("no buffer view")? as usize];
        if !view["extensions"].is_null() {
            return Err("compressed buffer views".into());
        }
        if view["buffer"].as_u64().unwrap_or(0) != 0 {
            return Err("an outside buffer".into());
        }
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
            + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().map_or(element, |s| s as usize);
        let count = accessor["count"].as_u64().ok_or("no count")? as usize;
        let end = start + stride * count.saturating_sub(1) + element;
        let bytes = self.bin.get(start..end).ok_or("past the buffer")?;
        Ok((bytes, stride, count))
    }

    fn floats(&self, accessor: usize, n: usize) -> Result<Vec<[f32; 4]>, String> {
        let accessor = &self.json["accessors"][accessor];
        let component = accessor["componentType"].as_u64().unwrap_or(0);
        let normalized = accessor["normalized"].as_bool().unwrap_or(false);
        let size = match component {
            5126 => 4,
            5122 | 5123 => 2,
            5120 | 5121 => 1,
            _ => return Err(format!("component type {component}")),
        };
        let (bytes, stride, count) = self.view(accessor, size * n)?;
        Ok((0..count)
            .map(|i| {
                let mut out = [0.0; 4];
                for (k, v) in out.iter_mut().take(n).enumerate() {
                    let at = i * stride + k * size;
                    let b = &bytes[at..at + size];
                    *v = match component {
                        5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                        5122 => {
                            let x = f32::from(i16::from_le_bytes([b[0], b[1]]));
                            if normalized { (x / 32767.0).max(-1.0) } else { x }
                        }
                        5123 => {
                            let x = f32::from(u16::from_le_bytes([b[0], b[1]]));
                            if normalized { x / 65535.0 } else { x }
                        }
                        5120 => {
                            let x = f32::from(b[0] as i8);
                            if normalized { (x / 127.0).max(-1.0) } else { x }
                        }
                        _ => {
                            let x = f32::from(b[0]);
                            if normalized { x / 255.0 } else { x }
                        }
                    };
                }
                out
            })
            .collect())
    }

    fn indices(&self, accessor: usize) -> Result<Vec<usize>, String> {
        let accessor = &self.json["accessors"][accessor];
        let component = accessor["componentType"].as_u64().unwrap_or(0);
        let size = match component {
            5125 => 4,
            5123 => 2,
            5121 => 1,
            _ => return Err(format!("index type {component}")),
        };
        let (bytes, stride, count) = self.view(accessor, size)?;
        Ok((0..count)
            .map(|i| {
                let b = &bytes[i * stride..i * stride + size];
                match size {
                    4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize,
                    2 => usize::from(u16::from_le_bytes([b[0], b[1]])),
                    _ => usize::from(b[0]),
                }
            })
            .collect())
    }
}
