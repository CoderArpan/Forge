//! Deterministic fuzz & adversarial robustness tests for .forge, .svg, .obj, and .glb parsers.
//! None of these parsers may panic, hang, or OOM on malformed, truncated, or random inputs.

use forge_3d::{import_glb_bytes, import_obj_str};
use forge_io::load_forge_project;
use forge_vector::import_svg;
use std::io::Write;

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next_u64() & 0xff) as u8).collect()
    }

    fn next_ascii(&mut self, len: usize) -> String {
        const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789 <>=\"'/.-+MCZvf#\n\t,;()[]{}!@";
        (0..len)
            .map(|_| {
                let idx = (self.next_u64() as usize) % CHARS.len();
                CHARS[idx] as char
            })
            .collect()
    }
}

#[test]
fn fuzz_forge_zip_loader_never_panics() {
    let base_dir = std::env::temp_dir().join(format!("forge_fuzz_zip_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_dir);
    std::fs::create_dir_all(&base_dir).unwrap();
    let path = base_dir.join("malformed.forge");

    let mut rng = XorShift64(0x5eed_cafe_1234_5678);

    // 1. Random garbage bytes (128 iterations)
    for i in 0..128 {
        let bytes = rng.next_bytes((i * 17) % 512 + 1);
        std::fs::write(&path, &bytes).unwrap();
        assert!(
            load_forge_project(&path).is_err(),
            "random bytes should fail cleanly at iter {i}"
        );
    }

    // 2. Valid ZIP container with missing manifest.json
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("document.json", opts).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap();
    }
    assert!(load_forge_project(&path).is_err());

    // 3. Valid ZIP container with corrupt manifest.json
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(b"{not valid json").unwrap();
        zip.finish().unwrap();
    }
    assert!(load_forge_project(&path).is_err());

    let _ = std::fs::remove_dir_all(&base_dir);
}

#[test]
fn fuzz_svg_parser_never_panics() {
    let adversarial = [
        "",
        "<svg",
        "<svg><path d=\"M 0 0 L NaN Inf C 1 2 3\"/></svg>",
        "<svg><path d=\"M 1e300 -1e300 L 0 0 Z\" fill=\"#zzzzzz\" stroke-width=\"-5\"/></svg>",
        "<svg><path d=\"M 10,20 Q 30,40 50,60 A 1 2 3 4 5 6 7\"/></svg>",
        "<svg viewBox=\"0 0 0 0\"><path/></svg>",
    ];
    for case in adversarial {
        let _ = import_svg(case);
    }

    let mut rng = XorShift64(0xdead_beef_9988_7766);
    for _ in 0..256 {
        let mut body = String::from("<svg>");
        body.push_str(&rng.next_ascii(200));
        body.push_str("</svg>");
        let _ = import_svg(&body);
    }
}

#[test]
fn fuzz_obj_and_glb_parsers_never_panics() {
    let adversarial_obj = [
        "",
        "v 0 0",
        "v NaN Inf -Inf",
        "v 0 0 0\nf 1 2 999999",
        "v 0 0 0\nf -1 -2 -3",
        "f 1/2/3 4/5/6",
        "v 1 2 3\nv 4 5 6\nv 7 8 9\nf 1 2 3 4 5 6",
    ];
    for case in adversarial_obj {
        let _ = import_obj_str(case);
    }

    let mut rng = XorShift64(0x1337_babe_4242_0001);
    for _ in 0..256 {
        let obj = rng.next_ascii(256);
        let _ = import_obj_str(&obj);

        let glb = rng.next_bytes(256);
        let _ = import_glb_bytes(&glb);
    }

    // Crafted GLB header with huge JSON chunk length
    let mut crafted_glb = Vec::new();
    crafted_glb.extend_from_slice(b"glTF");
    crafted_glb.extend_from_slice(&2u32.to_le_bytes());
    crafted_glb.extend_from_slice(&1024u32.to_le_bytes());
    crafted_glb.extend_from_slice(&0x7fff_ffffu32.to_le_bytes());
    crafted_glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    assert!(import_glb_bytes(&crafted_glb).is_none());
}
