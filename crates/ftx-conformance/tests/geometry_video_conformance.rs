//! Formal `.ftxgv` v2 Geometry Video conformance suite (`ftx-1s0h`):
//! 1. Parseval spectral energy conservation KAT (`< 1e-12` relative error) on non-square tiles.
//! 2. Canonical union-find seam welding (`0.0000 mm` crack) across 2-, 3-, and 4-panel junctions.
//! 3. Published exhibit (`showcase/public/exhibits/bolero.ftxgv`) standalone ZLIB decode &
//!    Four-Claims display-only boundary (`display_transport_only: true`,
//!    `measurement_or_contact_authority: false`).
//! 4. Adversarial hostile-container negative suite (ZLIB bomb > `MAX_FTGV_RAW_BYTES`, out-of-range
//!    atlas dimensions `0`, `7`, `MAX_ATLAS_DIM + 1`, bad magic, bad version, unknown flag bits,
//!    missing `FLAG_EMBED_FLAT_UV`, truncated headers/bitsets).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ftx_export::geometry_video::{
    FLAG_EMBED_FLAT_UV, FLAG_HARMONIC_GUTTER, FLAG_WELD_SEAMS, FTGV_HEADER_BYTES, FTGV_MAGIC,
    FTGV_VERSION, GarmentMeshInput, GeometryVideoOptions, MAX_ATLAS_DIM, MAX_FTGV_RAW_BYTES,
    build_pattern_atlas, dct2d, decode_sequence, decode_standalone_zlib,
    encode_and_verify_sequence, encode_sequence, idct2d,
};

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    ftx_core::det::sqrt(dx * dx + dy * dy + dz * dz)
}

#[test]
fn parseval_2d_dct_energy_conservation_and_inverse_kat() {
    for &(w, h) in &[(8usize, 8usize), (17, 13), (24, 16), (32, 20)] {
        let mut signal = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let xf = x as f64;
                let yf = y as f64;
                let v = 0.42
                    + 0.35 * ftx_core::det::sin(0.37 * xf + 0.29 * yf)
                    + 0.21 * ftx_core::det::cos(0.83 * xf - 0.51 * yf)
                    - 0.09 * ftx_core::det::sin(1.41 * xf * 0.5 + 0.13 * yf);
                signal.push(v);
            }
        }
        let spatial_energy: f64 = signal.iter().map(|&v| v * v).sum();
        let coeff = dct2d(&signal, w, h);
        let spectral_energy: f64 = coeff.iter().map(|&c| c * c).sum();
        let rel_energy_err = (spectral_energy - spatial_energy).abs() / spatial_energy.max(1e-18);
        assert!(
            rel_energy_err < 1e-12,
            "Parseval violation on {w}x{h}: spatial={spatial_energy:.16}, spectral={spectral_energy:.16}, rel_err={rel_energy_err:.3e}"
        );

        let rec = idct2d(&coeff, w, h);
        let max_rec_err = signal
            .iter()
            .zip(&rec)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_rec_err < 1e-12,
            "2D-IDCT inverse error on {w}x{h} = {max_rec_err:.3e} >= 1e-12"
        );
    }
}

type GarmentSequenceFixture = (GarmentMeshInput, Vec<[f64; 2]>, Vec<Vec<[f64; 3]>>);

/// Builds a 4-panel curved mesh (NW, NE, SW, SE quadrants, each 4×4 vertices) meeting at one
/// 4-way corner junction plus four 2-panel interior seams, proving transitive union-find welding
/// collapses all 4 corner vertices to one exact coordinate (`0.0000 mm` crack).
fn four_panel_junction_garment() -> GarmentSequenceFixture {
    let (nx, ny) = (4usize, 4usize);
    let per = nx * ny;
    let offsets = [
        ("nw", 0.0_f64, 0.20_f64),
        ("ne", 0.20_f64, 0.20_f64),
        ("sw", 0.0_f64, 0.0_f64),
        ("se", 0.20_f64, 0.0_f64),
    ];
    let mut flat_uv = Vec::with_capacity(4 * per);
    let mut triangles = Vec::new();
    let mut panels = BTreeMap::new();
    for (p_idx, &(name, u0, v0)) in offsets.iter().enumerate() {
        let base = p_idx * per;
        panels.insert(name.to_string(), (base, base + per));
        for j in 0..ny {
            for i in 0..nx {
                let u = u0 + 0.16 * (i as f64) / ((nx - 1) as f64);
                let v = v0 + 0.16 * (j as f64) / ((ny - 1) as f64);
                flat_uv.push([u, v]);
            }
        }
        for j in 0..(ny - 1) {
            for i in 0..(nx - 1) {
                let a = base + j * nx + i;
                let b = a + 1;
                let c = a + nx;
                let d = c + 1;
                triangles.push([a, b, d]);
                triangles.push([a, d, c]);
            }
        }
    }
    // Sew all four interior edges so the shared center corner forms a 4-vertex connected component:
    // nw(3,0)=3, ne(0,0)=16, sw(3,3)=47, se(0,3)=60.
    let v_id = |panel: usize, i: usize, j: usize| panel * per + j * nx + i;
    let mut seams = BTreeMap::new();
    seams.insert(
        "nw_ne".to_string(),
        (
            (0..ny).map(|j| v_id(0, nx - 1, j)).collect(),
            (0..ny).map(|j| v_id(1, 0, j)).collect(),
        ),
    );
    seams.insert(
        "sw_se".to_string(),
        (
            (0..ny).map(|j| v_id(2, nx - 1, j)).collect(),
            (0..ny).map(|j| v_id(3, 0, j)).collect(),
        ),
    );
    seams.insert(
        "nw_sw".to_string(),
        (
            (0..nx).map(|i| v_id(0, i, 0)).collect(),
            (0..nx).map(|i| v_id(2, i, ny - 1)).collect(),
        ),
    );
    seams.insert(
        "ne_se".to_string(),
        (
            (0..nx).map(|i| v_id(1, i, 0)).collect(),
            (0..nx).map(|i| v_id(3, i, ny - 1)).collect(),
        ),
    );

    // 4 smooth curved 3D frames where joined seam vertices share exact world positions on a
    // gently rippling cylinder patch (global (gx, gy) mapped continuously across all 4 panels).
    let mut frames = Vec::with_capacity(4);
    for f in 0..4 {
        let phase = 0.25 * f as f64;
        let mut pts = Vec::with_capacity(4 * per);
        for p_idx in 0..4 {
            let (px, py) = match p_idx {
                0 => (0.0_f64, 0.16_f64),
                1 => (0.16_f64, 0.16_f64),
                2 => (0.0_f64, 0.0_f64),
                _ => (0.16_f64, 0.0_f64),
            };
            for j in 0..ny {
                for i in 0..nx {
                    let gx = px + 0.16 * (i as f64) / ((nx - 1) as f64);
                    let gy = py + 0.16 * (j as f64) / ((ny - 1) as f64);
                    let x = gx;
                    let y = 0.03 * ftx_core::det::sin(std::f64::consts::PI * gx / 0.32 + phase)
                        + 0.015 * ftx_core::det::cos(std::f64::consts::PI * gy / 0.32);
                    let z = gy;
                    pts.push([x, y, z]);
                }
            }
        }
        frames.push(pts);
    }
    let mesh = GarmentMeshInput {
        vertices: 4 * per,
        triangles,
        panels,
        seams,
    };
    (mesh, flat_uv, frames)
}

#[test]
fn union_find_seam_welding_closes_four_panel_junction_to_exact_zero_mm() {
    let (mesh, flat_uv, frames) = four_panel_junction_garment();
    let atlas = build_pattern_atlas(&mesh, &flat_uv, 64, 64, Some(&frames[3])).unwrap();
    let opts = GeometryVideoOptions {
        freq_cutoff: 0.60,
        bits: 12,
        harmonic_gutter: true,
        weld_seams: true,
        embed_flat_uv: true,
        dct_quant_step: Some(0.01),
    };
    let (raw, _) = encode_sequence(&atlas, &mesh, &frames, opts).unwrap();
    let zlib_bytes = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let (standalone_atlas, dec_frames) = decode_standalone_zlib(&mesh, &zlib_bytes).unwrap();
    assert_eq!(dec_frames.len(), frames.len());
    assert_eq!(
        (standalone_atlas.width, standalone_atlas.height),
        (atlas.width, atlas.height)
    );

    // Every 2-panel seam pair AND the 4-panel center junction must have exact 0.0000 mm crack.
    let corner_4 = [3usize, 16, 47, 60];
    for (fi, frame) in dec_frames.iter().enumerate() {
        for &(a, b) in &standalone_atlas.seam_pairs {
            assert_eq!(
                dist3(frame[a], frame[b]),
                0.0,
                "frame {fi} seam pair ({a}, {b}) has non-zero crack"
            );
        }
        let c0 = frame[corner_4[0]];
        for &cid in &corner_4[1..] {
            assert_eq!(
                dist3(c0, frame[cid]),
                0.0,
                "frame {fi} 4-panel junction vertex {cid} diverged from canonical welded coordinate"
            );
        }
    }

    // Verify Four-Claims report flags stay strictly display-only.
    let (_zlib_rep, report) = encode_and_verify_sequence(&atlas, &mesh, &frames, opts).unwrap();
    assert!(report.display_transport_only);
    assert!(!report.measurement_or_contact_authority);
    assert_eq!(report.worst_seam_crack_mm, 0.0);
}

#[test]
fn published_bolero_ftxgv_decodes_standalone_with_zero_seam_crack() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let meta_path = root.join("showcase/public/exhibits/bolero.json");
    let gv_path = root.join("showcase/public/exhibits/bolero.ftxgv");
    let meta_val: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_path).expect("bolero.json")).unwrap();
    let gv_bytes = std::fs::read(&gv_path).expect("bolero.ftxgv");

    let vertices = meta_val["vertices"].as_u64().unwrap() as usize;
    let tri_flat: Vec<usize> = meta_val["triangles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as usize)
        .collect();
    let triangles: Vec<[usize; 3]> = tri_flat.as_chunks::<3>().0.to_vec();
    let mut panels = BTreeMap::new();
    for (name, arr) in meta_val["panels"].as_object().unwrap() {
        let lo = arr[0].as_u64().unwrap() as usize;
        let hi = arr[1].as_u64().unwrap() as usize;
        panels.insert(name.clone(), (lo, hi));
    }
    let mut seams = BTreeMap::new();
    for (name, obj) in meta_val["seams"].as_object().unwrap() {
        let sa: Vec<usize> = obj["side_a"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        let sb: Vec<usize> = obj["side_b"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        seams.insert(name.clone(), (sa, sb));
    }
    let mesh = GarmentMeshInput {
        vertices,
        triangles,
        panels,
        seams,
    };

    let (atlas, frames) = decode_standalone_zlib(&mesh, &gv_bytes).unwrap();
    let expected_frames = meta_val["frames"]
        .as_array()
        .map(Vec::len)
        .or_else(|| meta_val["frames"].as_u64().map(|n| n as usize))
        .expect("frames count");
    assert_eq!(frames.len(), expected_frames);
    assert_eq!(atlas.vertices, vertices);
    assert!(!atlas.seam_pairs.is_empty());

    // Final draped frame must be finite and have exact 0.0000 mm welded seam crack.
    let last = frames.last().unwrap();
    assert!(last.iter().all(|p| p.iter().all(|c| c.is_finite())));
    for &(a, b) in &atlas.seam_pairs {
        assert_eq!(dist3(last[a], last[b]), 0.0);
    }
}

#[test]
fn hostile_ftxgv_containers_refuse_fail_closed_without_panic_or_oom() {
    let (mesh, flat_uv, frames) = four_panel_junction_garment();
    let atlas = build_pattern_atlas(&mesh, &flat_uv, 48, 48, Some(&frames[3])).unwrap();

    let make_hdr = |magic: [u8; 4], ver: u16, w: u16, h: u16, bits: u8, flags: u8| {
        let mut buf = vec![0_u8; FTGV_HEADER_BYTES];
        buf[0..4].copy_from_slice(&magic);
        buf[4..6].copy_from_slice(&ver.to_le_bytes());
        buf[6..8].copy_from_slice(&w.to_le_bytes());
        buf[8..10].copy_from_slice(&h.to_le_bytes());
        buf[10] = bits;
        buf[11] = flags;
        buf
    };

    // 1. ZLIB decompression bomb exceeding MAX_FTGV_RAW_BYTES (64 MiB).
    let bomb_raw = vec![0_u8; MAX_FTGV_RAW_BYTES + 4096];
    let bomb_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&bomb_raw, 1);
    assert!(decode_standalone_zlib(&mesh, &bomb_zlib).is_err());

    // 2. Bad magic, unsupported version, zero dims, below-min dims, > MAX_ATLAS_DIM, unknown flags,
    //    and missing FLAG_EMBED_FLAT_UV on standalone decode.
    let bad_cases = [
        make_hdr(*b"NOPE", FTGV_VERSION, 48, 48, 12, FLAG_EMBED_FLAT_UV),
        make_hdr(FTGV_MAGIC, 99, 48, 48, 12, FLAG_EMBED_FLAT_UV),
        make_hdr(FTGV_MAGIC, FTGV_VERSION, 0, 48, 12, FLAG_EMBED_FLAT_UV),
        make_hdr(FTGV_MAGIC, FTGV_VERSION, 7, 48, 12, FLAG_EMBED_FLAT_UV),
        make_hdr(
            FTGV_MAGIC,
            FTGV_VERSION,
            (MAX_ATLAS_DIM + 1) as u16,
            48,
            12,
            FLAG_EMBED_FLAT_UV,
        ),
        make_hdr(
            FTGV_MAGIC,
            FTGV_VERSION,
            48,
            48,
            12,
            FLAG_EMBED_FLAT_UV | 0x80,
        ),
        make_hdr(
            FTGV_MAGIC,
            FTGV_VERSION,
            48,
            48,
            12,
            FLAG_HARMONIC_GUTTER | FLAG_WELD_SEAMS,
        ),
    ];
    for (idx, raw_hdr) in bad_cases.iter().enumerate() {
        let z = miniz_oxide::deflate::compress_to_vec_zlib(raw_hdr, 1);
        assert!(
            decode_standalone_zlib(&mesh, &z).is_err(),
            "hostile header case {idx} must refuse fail-closed"
        );
    }

    // 3. Truncated valid stream (cuts off inside embedded UVs / seam bitset / DCT payload).
    let (valid_raw, _) =
        encode_sequence(&atlas, &mesh, &frames, GeometryVideoOptions::default()).unwrap();
    for cut in [
        10usize,
        FTGV_HEADER_BYTES,
        FTGV_HEADER_BYTES + 12,
        valid_raw.len() / 2,
        valid_raw.len() - 3,
    ] {
        let trunc = &valid_raw[..cut];
        let z = miniz_oxide::deflate::compress_to_vec_zlib(trunc, 1);
        assert!(
            decode_standalone_zlib(&mesh, &z).is_err(),
            "truncated standalone stream at byte {cut} must refuse"
        );
        assert!(
            decode_sequence(&atlas, trunc).is_err(),
            "truncated raw stream at byte {cut} must refuse"
        );
    }
}
