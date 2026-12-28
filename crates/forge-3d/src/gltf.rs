//! Pure-Rust binary glTF 2.0 (`.glb`) mesh importer for FORGE 3D.

use crate::MeshPrimitive;
use glam::Vec3;
use serde::Deserialize;

#[derive(Deserialize)]
struct GltfRoot {
    #[serde(default)]
    meshes: Vec<GltfMesh>,
    #[serde(default)]
    accessors: Vec<GltfAccessor>,
    #[serde(default, rename = "bufferViews")]
    buffer_views: Vec<GltfBufferView>,
}

#[derive(Deserialize)]
struct GltfMesh {
    #[serde(default)]
    primitives: Vec<GltfPrimitive>,
}

#[derive(Deserialize)]
struct GltfPrimitive {
    attributes: GltfAttributes,
    indices: Option<usize>,
}

#[derive(Deserialize)]
struct GltfAttributes {
    #[serde(rename = "POSITION")]
    position: Option<usize>,
}

#[derive(Deserialize)]
struct GltfAccessor {
    #[serde(rename = "bufferView")]
    buffer_view: Option<usize>,
    #[serde(default, rename = "byteOffset")]
    byte_offset: usize,
    #[serde(rename = "componentType")]
    component_type: u32,
    count: usize,
}

#[derive(Deserialize)]
struct GltfBufferView {
    #[serde(default, rename = "byteOffset")]
    byte_offset: usize,
    #[serde(rename = "byteLength")]
    byte_length: usize,
    #[serde(rename = "byteStride")]
    byte_stride: Option<usize>,
}

/// Parse a binary glTF 2.0 (`.glb`) file into a normalized [`MeshPrimitive::Custom`].
#[must_use]
pub fn import_glb_bytes(bytes: &[u8]) -> Option<MeshPrimitive> {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return None;
    }

    let mut offset = 12usize;
    let mut json_slice: Option<&[u8]> = None;
    let mut bin_slice: Option<&[u8]> = None;

    while offset + 8 <= bytes.len() {
        let chunk_len = u32::from_le_bytes(bytes[offset..offset + 4].try_into().ok()?) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        offset += 8;
        if offset + chunk_len > bytes.len() {
            break;
        }
        let payload = &bytes[offset..offset + chunk_len];
        if chunk_type == b"JSON" {
            json_slice = Some(payload);
        } else if chunk_type == b"BIN\0" {
            bin_slice = Some(payload);
        }
        offset += chunk_len;
    }

    let root: GltfRoot = serde_json::from_slice(json_slice?).ok()?;
    let bin = bin_slice?;
    let mut triangles: Vec<[Vec3; 3]> = Vec::new();

    for mesh in &root.meshes {
        for prim in &mesh.primitives {
            let Some(pos_acc_idx) = prim.attributes.position else {
                continue;
            };
            let positions = read_vec3_accessor(&root, bin, pos_acc_idx)?;
            if let Some(idx_acc_idx) = prim.indices {
                let indices = read_index_accessor(&root, bin, idx_acc_idx)?;
                for tri in indices.as_chunks::<3>().0 {
                    if let (Some(&a), Some(&b), Some(&c)) = (
                        positions.get(tri[0]),
                        positions.get(tri[1]),
                        positions.get(tri[2]),
                    ) {
                        triangles.push([a, b, c]);
                    }
                }
            } else {
                for tri in positions.as_chunks::<3>().0 {
                    triangles.push(*tri);
                }
            }
        }
    }

    if triangles.is_empty() {
        return None;
    }

    // Auto-center and normalize scale
    let mut min_v = Vec3::splat(f32::INFINITY);
    let mut max_v = Vec3::splat(f32::NEG_INFINITY);
    for tri in &triangles {
        for v in tri {
            min_v = min_v.min(*v);
            max_v = max_v.max(*v);
        }
    }
    let center = (min_v + max_v) * 0.5;
    let extent = (max_v - min_v).max_element().max(1e-4);
    let scale = 1.6 / extent;
    for tri in &mut triangles {
        for v in tri {
            *v = (*v - center) * scale;
        }
    }

    Some(MeshPrimitive::Custom { triangles })
}

fn read_vec3_accessor(root: &GltfRoot, bin: &[u8], acc_idx: usize) -> Option<Vec<Vec3>> {
    let acc = root.accessors.get(acc_idx)?;
    let bv = root.buffer_views.get(acc.buffer_view?)?;
    if acc.component_type != 5126 {
        return None;
    }
    let stride = bv.byte_stride.unwrap_or(12).max(12);
    let start = bv.byte_offset + acc.byte_offset;
    let end = (bv.byte_offset + bv.byte_length).min(bin.len());
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let p = start + i * stride;
        if p + 12 > end {
            break;
        }
        let x = f32::from_le_bytes(bin[p..p + 4].try_into().ok()?);
        let y = f32::from_le_bytes(bin[p + 4..p + 8].try_into().ok()?);
        let z = f32::from_le_bytes(bin[p + 8..p + 12].try_into().ok()?);
        out.push(Vec3::new(x, y, z));
    }
    Some(out)
}

fn read_index_accessor(root: &GltfRoot, bin: &[u8], acc_idx: usize) -> Option<Vec<usize>> {
    let acc = root.accessors.get(acc_idx)?;
    let bv = root.buffer_views.get(acc.buffer_view?)?;
    let start = bv.byte_offset + acc.byte_offset;
    let end = (bv.byte_offset + bv.byte_length).min(bin.len());
    let mut out = Vec::with_capacity(acc.count);
    match acc.component_type {
        5123 => {
            for i in 0..acc.count {
                let p = start + i * 2;
                if p + 2 > end {
                    break;
                }
                out.push(u16::from_le_bytes(bin[p..p + 2].try_into().ok()?) as usize);
            }
        }
        5125 => {
            for i in 0..acc.count {
                let p = start + i * 4;
                if p + 4 > end {
                    break;
                }
                out.push(u32::from_le_bytes(bin[p..p + 4].try_into().ok()?) as usize);
            }
        }
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glb_importer_parses_minimal_triangle() {
        let json = br#"{"asset":{"version":"2.0"},"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],"bufferViews":[{"byteOffset":0,"byteLength":36}]}"#;
        let mut json_padded = json.to_vec();
        while !json_padded.len().is_multiple_of(4) {
            json_padded.push(b' ');
        }

        let mut bin = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }

        let total_len = 12 + 8 + json_padded.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());

        glb.extend_from_slice(&(json_padded.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json_padded);

        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&bin);

        let prim = import_glb_bytes(&glb).unwrap();
        assert_eq!(prim.label(), "Custom Mesh");
    }
}
