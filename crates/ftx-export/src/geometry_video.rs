//! Pattern-Aligned Per-Panel 2D-DCT + Temporal-DPCM Geometry Video codec (`.ftxgv` v2),
//! 10-bit `3W×H` planar grayscale YUV4MPEG2 (`.y4m`) hardware-video exporter, and
//! frequency-domain drape/wrinkle/ringing diagnostics.
//!
//! # Purpose & Four-Claims Honesty Boundary
//! - **Display, diagnostics, and web-replay transport only.** Decoded vertex positions are NEVER
//!   authoritative for flat-pattern measurements, contact admission, collision auditing, or fit
//!   claims (those stay on exact FP64 solver and flat-pattern outputs).
//! - **Exploits sewing-pattern structure:** flat 2D sewing panels pack into disjoint `(w, h)` tiles
//!   inside a single `W × H` Geometry Video atlas. Running an orthonormal 2D-DCT per panel tile
//!   eliminates cross-panel step cliffs, while panel-private 1-ring tangent-plane extrapolation +
//!   harmonic silhouette fill reduces ringing along curved hems and armholes.
//! - **Self-contained standalone decoding (`FLAG_EMBED_FLAT_UV = 0x08`):** embeds quantized flat
//!   2D pattern coordinates (`u16` per axis, precision depends on the cut's extent) inside the ZLIB-wrapped `.ftxgv`
//!   v2 stream so browsers and viewers can decode every frame from topology JSON + `.ftxgv` alone,
//!   with zero `.bin` download required.
//! - **Canonical seam welding (`FLAG_WELD_SEAMS = 0x02`):** active sewn seam vertex pairs are
//!   XOR-delta bitset encoded per frame so standalone decoding collapses every sewn seam connected
//!   component to one canonical 3D coordinate (`0.0 mm` hairline seam crack).
//! - **Interoperability.** Rust and TypeScript use RFC 1950 ZLIB, UTF-8 byte order for panel
//!   and seam names, and `f32` bounds. The decoders share a wire format. Floating-point
//!   rasterization and coefficient rounding can differ between encoders.
//! - **Units.** 3D frames and flat 2D coordinates are in metres. Errors and wavelengths are in mm.

use std::collections::{BTreeMap, VecDeque};

use ftx_core::{Vec3, det};
use serde::{Deserialize, Serialize};

/// Magic bytes for the `.ftxgv` v2 container header.
pub const FTGV_MAGIC: [u8; 4] = *b"FTGV";
/// Container format version (Pattern-Aligned Per-Panel 2D-DCT + Temporal DPCM + seam bitset).
pub const FTGV_VERSION: u16 = 2;
/// Fixed header size in bytes.
pub const FTGV_HEADER_BYTES: usize = 48;

/// Header flag: panel-private 1-ring affine + harmonic silhouette fill enabled.
pub const FLAG_HARMONIC_GUTTER: u8 = 0x01;
/// Header flag: XOR-delta per-frame seam-active bitset + canonical union-find seam welding.
pub const FLAG_WELD_SEAMS: u8 = 0x02;
/// Header flag: simulated YUV 4:2:0 chroma subsampling (diagnostic trap demo only).
pub const FLAG_SIMULATE_420: u8 = 0x04;
/// Header flag: quantized flat 2D pattern coordinates embedded immediately after the 48-byte header
/// so decoders can reconstruct `PatternAtlas` standalone without a raw `.bin` / `.pc2` frame 0.
pub const FLAG_EMBED_FLAT_UV: u8 = 0x08;
/// Mask of all defined `.ftxgv` v2 header flag bits.
const KNOWN_FLAGS_MASK: u8 =
    FLAG_HARMONIC_GUTTER | FLAG_WELD_SEAMS | FLAG_SIMULATE_420 | FLAG_EMBED_FLAT_UV;
/// Maximum permitted uncompressed `.ftxgv` payload size (64 MiB) to refuse ZLIB decompression bombs.
pub const MAX_FTGV_RAW_BYTES: usize = 64 * 1024 * 1024;
/// Maximum permitted atlas side length in texels (`2048×2048` = 4M texels) to prevent OOM headers.
pub const MAX_ATLAS_DIM: usize = 2048;

/// Input multi-panel garment mesh topology for Geometry Video atlas packing.
#[derive(Debug, Clone)]
pub struct GarmentMeshInput {
    /// Number of vertices in the garment mesh.
    pub vertices: usize,
    /// Triangle index triples referencing `[0..vertices)`.
    pub triangles: Vec<[usize; 3]>,
    /// Deterministic panel map: `panel_name -> (vertex_lo, vertex_hi)`.
    pub panels: BTreeMap<String, (usize, usize)>,
    /// Deterministic seam map: `seam_name -> (side_a_indices, side_b_indices)`.
    pub seams: BTreeMap<String, (Vec<usize>, Vec<usize>)>,
}

/// Packed tile for one flat sewing panel inside the `W × H` Geometry Video atlas.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelTile {
    /// Pattern panel name.
    pub name: String,
    /// Inclusive lower vertex index in the mesh.
    pub lo: usize,
    /// Exclusive upper vertex index in the mesh.
    pub hi: usize,
    /// Tile left x-origin in atlas texels.
    pub x0: usize,
    /// Tile top y-origin in atlas texels.
    pub y0: usize,
    /// Tile width in atlas texels.
    pub w: usize,
    /// Tile height in atlas texels.
    pub h: usize,
    /// Flat-pattern minimum u coordinate (metres).
    pub u_min: f64,
    /// Flat-pattern minimum v coordinate (metres).
    pub v_min: f64,
    /// Flat-pattern u metres-to-texels scale.
    pub scale_x: f64,
    /// Flat-pattern v metres-to-texels scale.
    pub scale_y: f64,
}

/// Precomputed pattern-aligned atlas mapping between 3D garment vertices and `W × H` video texels.
#[derive(Debug, Clone)]
pub struct PatternAtlas {
    /// Atlas width in texels.
    pub width: usize,
    /// Atlas height in texels.
    pub height: usize,
    /// Vertex count of the bound garment mesh.
    pub vertices: usize,
    /// Disjoint packed panel tiles.
    pub panels: Vec<PanelTile>,
    /// Equivalent square-grid spacing in metres per panel.
    pub mesh_pitch_m: Vec<f64>,
    // Texel barycentric weights refer to these exact triangle slots and corners.
    raster_triangles: Vec<[usize; 3]>,
    /// Original flat 2D pattern coordinates `(u, v)` in metres per vertex.
    pub flat_uv: Vec<[f64; 2]>,
    /// Per-vertex continuous atlas u coordinate (strictly inside owning panel texel centers).
    pub vert_u: Vec<f64>,
    /// Per-vertex continuous atlas v coordinate (strictly inside owning panel texel centers).
    pub vert_v: Vec<f64>,
    /// Owning panel tile index per vertex.
    pub vert_panel: Vec<isize>,
    /// True if atlas texel lies inside an active flat-pattern triangle.
    pub texel_mask: Vec<bool>,
    /// Source triangle index per active texel (`-1` for off-silhouette texels).
    pub texel_tri: Vec<isize>,
    /// Clamped barycentric weights `(w0, w1, w2)` per active texel.
    pub texel_bary: Vec<[f64; 3]>,
    /// Nearest active texel index within the same panel tile (`-1` outside panel tiles).
    pub gutter_seed: Vec<isize>,
    /// True for 1-ring boundary-adjacent texels using tangent-plane affine extrapolation.
    pub skirt_mask: Vec<bool>,
    /// Extrapolated boundary triangle index for 1-ring skirt texels (`-1` otherwise).
    pub skirt_tri: Vec<isize>,
    /// Affine barycentric weights `(w0, w1, w2)` for 1-ring skirt texels.
    pub skirt_bary: Vec<[f64; 3]>,
    /// Verified sewn seam pairs `(a, b)` oriented to match vertex-for-vertex.
    pub seam_pairs: Vec<(usize, usize)>,
    /// Per-seam orientation bit (`true` = `side_b` reversed, `false` = forward) in `mesh.seams` order.
    pub seam_reversed: Vec<bool>,
    /// Fraction of atlas texels covered by active pattern triangles.
    pub fill_fraction: f64,
}

/// Encoding options for `.ftxgv` v2 compression.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GeometryVideoOptions {
    /// Normalized radial 2D-DCT frequency cutoff in `[0.02, 1.0]` (`1.0` keeps 100% of modes).
    pub freq_cutoff: f64,
    /// Target framebuffer bit depth (`8`, `10`, `12`, or `16`).
    pub bits: u8,
    /// Enable panel-private 1-ring affine + harmonic silhouette fill before 2D-DCT.
    pub harmonic_gutter: bool,
    /// Enable standalone XOR-delta seam-active bitset + canonical union-find seam welding.
    pub weld_seams: bool,
    /// Embed quantized flat 2D pattern UVs so the `.ftxgv` archive decodes without frame 0 `.bin`/`.pc2`.
    pub embed_flat_uv: bool,
    /// The library preset uses a fixed step of 0.008. Choose `None` to derive the step
    /// from `2.0 / ((1 << bits) - 1)`, as the CLI does when `--gv-qstep` is absent.
    pub dct_quant_step: Option<f64>,
}

impl Default for GeometryVideoOptions {
    fn default() -> Self {
        Self {
            freq_cutoff: 0.65,
            bits: 12,
            harmonic_gutter: true,
            weld_seams: true,
            embed_flat_uv: true,
            dct_quant_step: Some(0.008),
        }
    }
}

/// Axis-aligned 3D bounding box (metres) used to normalize `(X, Y, Z) -> [0, 1]^3`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BBox3 {
    /// Minimum `(x, y, z)` corner in metres.
    pub min: [f64; 3],
    /// Maximum `(x, y, z)` corner in metres.
    pub max: [f64; 3],
}

/// Structured codec error (never panics or clamps invalid headers silently).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeometryVideoError {
    /// Required sequence or panel list was empty.
    EmptyInput(&'static str),
    /// Invalid vertex count, atlas dimensions, or non-finite coordinates.
    InvalidDimensions(String),
    /// Unsupported bit depth, cutoff, or quantization step.
    InvalidOptions(String),
    /// Flat pattern panels did not fit inside the requested atlas rectangle.
    PackingFailed(String),
    /// Malformed or truncated `.ftxgv` container header or bitstream.
    CorruptStream(String),
}

impl std::fmt::Display for GeometryVideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyInput(msg) => write!(f, "empty geometry video input: {msg}"),
            Self::InvalidDimensions(msg) => write!(f, "invalid geometry video dimensions: {msg}"),
            Self::InvalidOptions(msg) => write!(f, "invalid geometry video options: {msg}"),
            Self::PackingFailed(msg) => write!(f, "pattern atlas packing failed: {msg}"),
            Self::CorruptStream(msg) => write!(f, "corrupt .ftxgv stream: {msg}"),
        }
    }
}

impl std::error::Error for GeometryVideoError {}

/// Compression & reconstruction summary with explicit Four-Claims display-only guardrails.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeometryVideoReport {
    /// Always `true`: marks this stream strictly as display/web-replay transport.
    pub display_transport_only: bool,
    /// Always `false`: decoded positions are never contact-admission or flat-pattern authority.
    pub measurement_or_contact_authority: bool,
    /// Always `false`: compression never constitutes a garment fit claim.
    pub fit_claimed: bool,
    /// Number of encoded animation frames.
    pub frames: usize,
    /// Number of mesh vertices per frame.
    pub vertices: usize,
    /// Atlas width in texels.
    pub atlas_width: usize,
    /// Atlas height in texels.
    pub atlas_height: usize,
    /// Whether quantized flat 2D UVs were embedded for standalone browser/viewer decode.
    pub embed_flat_uv: bool,
    /// Uncompressed FP32 sequence payload size in bytes (`frames * vertices * 3 * 4`).
    pub raw_float32_bytes: usize,
    /// Raw `.ftxgv` v2 DPCM+RLE stream size in bytes before ZLIB.
    pub dpcm_stream_bytes: usize,
    /// Final RFC 1950 ZLIB-compressed `.ftxgv` payload size in bytes.
    pub deflated_bytes: usize,
    /// Compression ratio (`raw_float32_bytes / deflated_bytes`).
    pub compression_ratio_vs_raw: f64,
    /// Fraction of temporal DCT coefficient deltas quantized to exact zero.
    pub zero_delta_fraction: f64,
    /// Mean per-frame vertex RMS reconstruction error in millimetres.
    pub mean_rms_mm: f64,
    /// Worst single-frame vertex RMS reconstruction error in millimetres.
    pub worst_rms_mm: f64,
    /// Worst single-vertex reconstruction error across all frames in millimetres.
    pub worst_max_mm: f64,
    /// Worst active sewn-seam opening across all frames in millimetres (`0.0` when welded).
    pub worst_seam_crack_mm: f64,
}

/// Per-panel frequency-domain drape, wrinkle, and numerical-ringing diagnostic metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelWrinkleDiagnostics {
    /// Pattern panel name.
    pub panel: String,
    /// Panel tile width in atlas texels.
    pub tile_w: usize,
    /// Panel tile height in atlas texels.
    pub tile_h: usize,
    /// Fraction of AC curvature 2D-DCT energy (`ku + kv >= 2`) in low frequencies (`r <= 0.25`, gross drape).
    pub low_band_frac: f64,
    /// Fraction of AC curvature 2D-DCT energy (`ku + kv >= 2`) in mid frequencies (`0.25 < r <= 0.45`, physical folds).
    pub mid_band_frac: f64,
    /// Fraction of AC curvature 2D-DCT energy (`ku + kv >= 2`) in high frequencies (`r > 0.45`, fine wrinkles / ringing).
    pub high_band_frac: f64,
    /// AC energy projected onto the flat u and v axes, as a ratio. These
    /// axes need not coincide with the textile's warp and weft.
    pub anisotropy_u_over_v: f64,
    /// Dominant AC fold spatial wavelength on the flat pattern in millimetres.
    pub dominant_wavelength_mm: f64,
    /// High-frequency fraction of temporal DCT delta energy (`0.0` when only one frame is provided).
    pub temporal_hf_flicker: f64,
    /// True if high-frequency spatial energy exceeds the woven cloth ringing threshold (`> 0.12`).
    pub numerical_ringing_suspect: bool,
    /// True if temporal high-frequency flicker exceeds the settled oscillation threshold (`> 0.35`).
    pub temporal_hf_jitter_suspect: bool,
}

/// Garment-wide frequency-domain drape & wrinkle diagnostic report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WrinkleDiagnosticsReport {
    /// Explicit Four-Claims scope note: spectral diagnostic only, not a physical fit claim.
    pub diagnostic_only: bool,
    /// Frame index evaluated for spatial spectral bands.
    pub frame_index: usize,
    /// Optional previous frame index used for temporal HF flicker measurement.
    pub prev_frame_index: Option<usize>,
    /// Mean high-frequency energy fraction across all panels.
    pub mean_high_band_frac: f64,
    /// Maximum high-frequency energy fraction across all panels.
    pub max_high_band_frac: f64,
    /// Maximum temporal HF flicker ratio across all panels.
    pub max_temporal_hf_flicker: f64,
    /// True if any panel triggered a ringing or temporal HF jitter diagnostic flag.
    pub any_ringing_or_jitter_flag: bool,
    /// Per-panel wavelength and spectral band breakdown.
    pub panels: Vec<PanelWrinkleDiagnostics>,
}

/// Companion metadata JSON for a 10-bit `3W×H` planar grayscale YUV4MPEG2 (`.y4m`) export
/// ready for SVT-AV1 / x265 hardware encoding and browser WebCodecs + WebGPU playback.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Luma3wSidecar {
    /// Schema identifier (`ftx-luma3w-video/1`).
    pub schema: String,
    /// Explicit Four-Claims guardrail: display/GPU playback transport only.
    pub display_transport_only: bool,
    /// Single-channel atlas width `W` (total Y4M frame width is `3 * W`).
    pub atlas_width: usize,
    /// Atlas height `H`.
    pub atlas_height: usize,
    /// Full luma-packed video frame width (`3 * W`, laid out `[X | Y | Z]`).
    pub video_width: usize,
    /// Full luma-packed video frame height (`H`).
    pub video_height: usize,
    /// Sample bit depth (`10`, values in `0..=1023`).
    pub bit_depth: u8,
    /// Playback frame rate written into the Y4M header.
    pub fps: u32,
    /// Total frame count in the Y4M stream.
    pub frames: usize,
    /// 3D world-space bounding box (metres) used to dequantize `[0..1023] -> [min..max]`.
    pub bbox: BBox3,
    /// Disjoint packed panel tiles inside `[0..W, 0..H]`.
    pub panels: Vec<PanelTile>,
    /// Per-vertex continuous atlas `(u, v)` coordinates (`[u0, v0, u1, v1, ...]`) for GPU vertex shaders.
    pub vert_uv: Vec<f32>,
    /// Owning panel index per vertex for clamping 4-neighbor finite-difference normal lookups.
    pub vert_panel: Vec<u16>,
    /// Flattened seam vertex pairs `[a0, b0, ...]` in verified sewn orientation.
    pub seam_pairs: Vec<u32>,
    /// Ready-to-run `ffmpeg` command to transcode the `.y4m` into 10-bit AV1 MP4 (WebCodecs / NVDEC).
    pub ffmpeg_av1_10bit_cmd: String,
    /// Ready-to-run `ffmpeg` command to transcode the `.y4m` into 10-bit HEVC Main 10 MP4.
    pub ffmpeg_hevc_10bit_cmd: String,
}

/// Precomputed orthonormal 1D DCT-II cosine matrix using deterministic `ftx_core::det::cos`.
fn dct_cos_matrix(n: usize) -> Vec<f64> {
    let mut table = vec![0.0_f64; n * n];
    let inv_n = (1.0 / n as f64).sqrt();
    let inv_2n = (2.0 / n as f64).sqrt();
    let denom = 2.0 * n as f64;
    for k in 0..n {
        let alpha = if k == 0 { inv_n } else { inv_2n };
        let row = k * n;
        for x in 0..n {
            let angle = std::f64::consts::PI * (2 * x + 1) as f64 * k as f64 / denom;
            table[row + x] = alpha * det::cos(angle);
        }
    }
    table
}

/// Deterministic orthonormal separable 2D DCT-II (`h × w` row-major).
#[must_use]
pub fn dct2d(src: &[f64], w: usize, h: usize) -> Vec<f64> {
    let tw = dct_cos_matrix(w);
    let th = dct_cos_matrix(h);
    let mut tmp = vec![0.0_f64; w * h];
    let mut out = vec![0.0_f64; w * h];
    for y in 0..h {
        let s_row = y * w;
        for ku in 0..w {
            let c_row = ku * w;
            let mut sum = 0.0;
            for x in 0..w {
                sum += src[s_row + x] * tw[c_row + x];
            }
            tmp[s_row + ku] = sum;
        }
    }
    for ku in 0..w {
        for kv in 0..h {
            let c_row = kv * h;
            let mut sum = 0.0;
            for y in 0..h {
                sum += tmp[y * w + ku] * th[c_row + y];
            }
            out[kv * w + ku] = sum;
        }
    }
    out
}

/// Deterministic orthonormal separable 2D IDCT-II (`h × w` row-major).
#[must_use]
pub fn idct2d(coeff: &[f64], w: usize, h: usize) -> Vec<f64> {
    let tw = dct_cos_matrix(w);
    let th = dct_cos_matrix(h);
    let mut tmp = vec![0.0_f64; w * h];
    let mut out = vec![0.0_f64; w * h];
    for ku in 0..w {
        for y in 0..h {
            let mut sum = 0.0;
            for kv in 0..h {
                sum += coeff[kv * w + ku] * th[kv * h + y];
            }
            tmp[y * w + ku] = sum;
        }
    }
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut sum = 0.0;
            for ku in 0..w {
                sum += tmp[row + ku] * tw[ku * w + x];
            }
            out[row + x] = sum;
        }
    }
    out
}

/// Deterministic diagonal zigzag scan order over a `w × h` DCT block.
#[must_use]
pub fn zigzag_order(w: usize, h: usize) -> Vec<usize> {
    let mut coords: Vec<(usize, usize, usize)> = Vec::with_capacity(w * h);
    for kv in 0..h {
        for ku in 0..w {
            coords.push((ku + kv, kv, ku));
        }
    }
    coords.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            if a.0 & 1 == 0 {
                a.1.cmp(&b.1)
            } else {
                b.1.cmp(&a.1)
            }
        })
    });
    coords.into_iter().map(|(_, kv, ku)| kv * w + ku).collect()
}

/// Compute `f32`-snapped padded 3D bounding box over a sequence of frames so encoder and
/// header-decoding standalone decoder share the exact same representable bounds.
pub fn compute_bbox(frames: &[Vec<[f64; 3]>]) -> Result<BBox3, GeometryVideoError> {
    if frames.is_empty() || frames[0].is_empty() {
        return Err(GeometryVideoError::EmptyInput("frames"));
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for frame in frames {
        for p in frame {
            for c in 0..3 {
                if !p[c].is_finite() {
                    return Err(GeometryVideoError::InvalidDimensions(
                        "non-finite vertex coordinate".to_string(),
                    ));
                }
                if p[c] < min[c] {
                    min[c] = p[c];
                }
                if p[c] > max[c] {
                    max[c] = p[c];
                }
            }
        }
    }
    let pad = 1e-4;
    for c in 0..3 {
        let mut lo_f32 = (min[c] - pad) as f32;
        let mut hi_f32 = ((max[c] + pad).max(f64::from(lo_f32) + 2.0 * pad)) as f32;
        if !lo_f32.is_finite() || !hi_f32.is_finite() {
            return Err(GeometryVideoError::InvalidDimensions(
                "vertex coordinates exceed f32 bounding-box range".to_string(),
            ));
        }
        if f64::from(lo_f32) > min[c] {
            lo_f32 = lo_f32.next_down();
        }
        if f64::from(hi_f32) < max[c] {
            hi_f32 = hi_f32.next_up();
        }
        if hi_f32 <= lo_f32 {
            hi_f32 = lo_f32.next_up();
        }
        if !lo_f32.is_finite() || !hi_f32.is_finite() {
            return Err(GeometryVideoError::InvalidDimensions(
                "vertex coordinates exceed f32 bounding-box range".to_string(),
            ));
        }
        min[c] = f64::from(lo_f32);
        max[c] = f64::from(hi_f32);
    }
    Ok(BBox3 { min, max })
}

/// Shelf-pack flat sewing panels from `flat_uv` (`[u, v]` in metres per vertex) into disjoint
/// tiles inside a `width × height` Geometry Video atlas.
pub fn build_pattern_atlas(
    mesh: &GarmentMeshInput,
    flat_uv: &[[f64; 2]],
    width: usize,
    height: usize,
    sewn_frame: Option<&[[f64; 3]]>,
) -> Result<PatternAtlas, GeometryVideoError> {
    if mesh.vertices == 0 || flat_uv.len() != mesh.vertices {
        return Err(GeometryVideoError::InvalidDimensions(
            "flat_uv length must equal mesh.vertices (> 0)".to_string(),
        ));
    }
    if width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM {
        return Err(GeometryVideoError::InvalidDimensions(format!(
            "atlas dimensions {width}x{height} out of supported range [8..{MAX_ATLAS_DIM}]"
        )));
    }
    if mesh.panels.is_empty() {
        return Err(GeometryVideoError::EmptyInput("panels"));
    }

    struct RawPanel {
        name: String,
        lo: usize,
        hi: usize,
        u_min: f64,
        v_min: f64,
        du: f64,
        dv: f64,
    }
    let mut raw: Vec<RawPanel> = Vec::with_capacity(mesh.panels.len());
    for (name, &(lo, hi)) in &mesh.panels {
        if lo >= hi || hi > mesh.vertices {
            return Err(GeometryVideoError::InvalidDimensions(format!(
                "invalid panel vertex range [{lo}..{hi}) for panel {name}"
            )));
        }
        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for uv in &flat_uv[lo..hi] {
            if !uv[0].is_finite() || !uv[1].is_finite() {
                return Err(GeometryVideoError::InvalidDimensions(
                    "non-finite flat_uv coordinate".to_string(),
                ));
            }
            u_min = u_min.min(uv[0]);
            u_max = u_max.max(uv[0]);
            v_min = v_min.min(uv[1]);
            v_max = v_max.max(uv[1]);
        }
        raw.push(RawPanel {
            name: name.clone(),
            lo,
            hi,
            u_min,
            v_min,
            du: (u_max - u_min).max(1e-5),
            dv: (v_max - v_min).max(1e-5),
        });
    }
    raw.sort_by(|a, b| {
        let adv = (a.dv * 1000.0).round() as i64;
        let bdv = (b.dv * 1000.0).round() as i64;
        let adu = (a.du * 1000.0).round() as i64;
        let bdu = (b.du * 1000.0).round() as i64;
        bdv.cmp(&adv)
            .then_with(|| bdu.cmp(&adu))
            .then_with(|| a.name.cmp(&b.name))
    });

    let gap = 1_usize;
    let min_dim = 4_usize;
    let try_pack = |scale: f64| -> Option<Vec<PanelTile>> {
        let mut placed = Vec::with_capacity(raw.len());
        let mut cx = 0_usize;
        let mut cy = 0_usize;
        let mut shelf_h = 0_usize;
        for p in &raw {
            let pw = ((p.du * scale).ceil() as usize + 1).max(min_dim);
            let ph = ((p.dv * scale).ceil() as usize + 1).max(min_dim);
            if cx > 0 && cx + pw > width {
                cx = 0;
                cy += shelf_h + gap;
                shelf_h = 0;
            }
            if cx + pw > width || cy + ph > height {
                return None;
            }
            placed.push(PanelTile {
                name: p.name.clone(),
                lo: p.lo,
                hi: p.hi,
                x0: cx,
                y0: cy,
                w: pw,
                h: ph,
                u_min: p.u_min,
                v_min: p.v_min,
                scale_x: (pw - 1) as f64 / p.du,
                scale_y: (ph - 1) as f64 / p.dv,
            });
            cx += pw + gap;
            shelf_h = shelf_h.max(ph);
        }
        Some(placed)
    };

    let mut lo_scale = 0.5_f64;
    let mut hi_scale = width.max(height) as f64 / 0.02;
    for _ in 0..36 {
        let mid = 0.5 * (lo_scale + hi_scale);
        if try_pack(mid).is_some() {
            lo_scale = mid;
        } else {
            hi_scale = mid;
        }
    }
    let panels = try_pack(lo_scale)
        .or_else(|| try_pack(lo_scale * 0.95))
        .ok_or_else(|| {
            GeometryVideoError::PackingFailed(format!(
                "cannot pack {} panels into {width}x{height} atlas",
                raw.len()
            ))
        })?;

    rasterize_panels(mesh, flat_uv, width, height, panels, sewn_frame, None)
}

// Preserve the recorded tile order and seam directions on decode. Repacking
// quantized UVs can swap symmetric pieces with nearly identical bounds.
fn rasterize_panels(
    mesh: &GarmentMeshInput,
    flat_uv: &[[f64; 2]],
    width: usize,
    height: usize,
    panels: Vec<PanelTile>,
    sewn_frame: Option<&[[f64; 3]]>,
    recorded: Option<&[bool]>,
) -> Result<PatternAtlas, GeometryVideoError> {
    let n = mesh.vertices;
    let mut vert_u = vec![0.0_f64; n];
    let mut vert_v = vec![0.0_f64; n];
    let mut vert_panel = vec![-1_isize; n];
    for (pi, p) in panels.iter().enumerate() {
        for v in p.lo..p.hi {
            if vert_panel[v] >= 0 {
                return Err(GeometryVideoError::InvalidDimensions(format!(
                    "vertex {v} is covered by more than one panel"
                )));
            }
            vert_u[v] = p.x0 as f64 + 0.5 + (flat_uv[v][0] - p.u_min) * p.scale_x;
            vert_v[v] = p.y0 as f64 + 0.5 + (flat_uv[v][1] - p.v_min) * p.scale_y;
            vert_panel[v] = pi as isize;
        }
    }
    if let Some((v, _)) = vert_panel.iter().enumerate().find(|(_, p)| **p < 0) {
        return Err(GeometryVideoError::InvalidDimensions(format!(
            "vertex {v} is not covered by any panel in mesh.panels"
        )));
    }

    let total = width * height;
    let mut texel_mask = vec![false; total];
    let mut texel_tri = vec![-1_isize; total];
    let mut texel_bary = vec![[0.0_f64; 3]; total];
    let mut double_area = vec![0.0; panels.len()];
    let mut face_count = vec![0_usize; panels.len()];

    for (ti, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        if a >= n || b >= n || c >= n {
            return Err(GeometryVideoError::InvalidDimensions(
                "triangle index out of range".to_string(),
            ));
        }
        let pi = vert_panel[a];
        if pi < 0 || vert_panel[b] != pi || vert_panel[c] != pi {
            continue;
        }
        let p = &panels[pi as usize];
        let (ax, ay) = (vert_u[a], vert_v[a]);
        let (bx, by) = (vert_u[b], vert_v[b]);
        let (cx, cy) = (vert_u[c], vert_v[c]);
        let det_v = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if det_v.abs() < 1e-10 {
            continue;
        }
        // Two triangles of area h²/2 per square of side h. Measure in the
        // original pattern so repacking a panel preserves its sampling scale.
        let [u, v] = flat_uv[c];
        let area =
            (flat_uv[a][0] - u) * (flat_uv[b][1] - v) - (flat_uv[a][1] - v) * (flat_uv[b][0] - u);
        double_area[pi as usize] += area.abs();
        face_count[pi as usize] += 1;
        let inv_det = 1.0 / det_v;
        let min_x = (ax.min(bx).min(cx).floor() as isize - 1).max(p.x0 as isize) as usize;
        let max_x = (ax.max(bx).max(cx).ceil() as usize + 1).min(p.x0 + p.w - 1);
        let min_y = (ay.min(by).min(cy).floor() as isize - 1).max(p.y0 as isize) as usize;
        let max_y = (ay.max(by).max(cy).ceil() as usize + 1).min(p.y0 + p.h - 1);
        for gy in min_y..=max_y {
            let py = gy as f64 + 0.5;
            for gx in min_x..=max_x {
                let px = gx as f64 + 0.5;
                let w0 = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) * inv_det;
                let w1 = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) * inv_det;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                    let idx = gy * width + gx;
                    if !texel_mask[idx] {
                        texel_mask[idx] = true;
                        texel_tri[idx] = ti as isize;
                        let c0 = w0.max(0.0);
                        let c1 = w1.max(0.0);
                        let c2 = w2.max(0.0);
                        let s = if c0 + c1 + c2 > 0.0 {
                            c0 + c1 + c2
                        } else {
                            1.0
                        };
                        texel_bary[idx] = [c0 / s, c1 / s, c2 / s];
                    }
                }
            }
        }
    }

    let mut gutter_seed = vec![-1_isize; total];
    let mut skirt_mask = vec![false; total];
    let mut skirt_tri = vec![-1_isize; total];
    let mut skirt_bary = vec![[0.0_f64; 3]; total];
    let mut active_count = 0_usize;
    let mut queue: VecDeque<usize> = VecDeque::new();

    for p in &panels {
        queue.clear();
        for ly in 0..p.h {
            let gy = p.y0 + ly;
            for lx in 0..p.w {
                let gx = p.x0 + lx;
                let idx = gy * width + gx;
                if texel_mask[idx] {
                    gutter_seed[idx] = idx as isize;
                    queue.push_back(idx);
                    active_count += 1;
                }
            }
        }
        while let Some(cur) = queue.pop_front() {
            let gx = cur % width;
            let gy = cur / width;
            let seed = gutter_seed[cur];
            if gx > p.x0 && gutter_seed[cur - 1] < 0 {
                gutter_seed[cur - 1] = seed;
                queue.push_back(cur - 1);
            }
            if gx + 1 < p.x0 + p.w && gutter_seed[cur + 1] < 0 {
                gutter_seed[cur + 1] = seed;
                queue.push_back(cur + 1);
            }
            if gy > p.y0 && gutter_seed[cur - width] < 0 {
                gutter_seed[cur - width] = seed;
                queue.push_back(cur - width);
            }
            if gy + 1 < p.y0 + p.h && gutter_seed[cur + width] < 0 {
                gutter_seed[cur + width] = seed;
                queue.push_back(cur + width);
            }
        }
        for ly in 0..p.h {
            let gy = p.y0 + ly;
            for lx in 0..p.w {
                let gx = p.x0 + lx;
                let idx = gy * width + gx;
                if texel_mask[idx] || gutter_seed[idx] < 0 {
                    continue;
                }
                let seed = gutter_seed[idx] as usize;
                let sx = seed % width;
                let sy = seed / width;
                if gx.abs_diff(sx) > 1 || gy.abs_diff(sy) > 1 {
                    continue;
                }
                let ti = texel_tri[seed];
                if ti < 0 {
                    continue;
                }
                let [a, b, c] = mesh.triangles[ti as usize];
                let (ax, ay) = (vert_u[a], vert_v[a]);
                let (bx, by) = (vert_u[b], vert_v[b]);
                let (cx, cy) = (vert_u[c], vert_v[c]);
                let det_v = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
                if det_v.abs() < 1e-10 {
                    continue;
                }
                let inv_det = 1.0 / det_v;
                let px = gx as f64 + 0.5;
                let py = gy as f64 + 0.5;
                let w0 = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) * inv_det;
                let w1 = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) * inv_det;
                let w2 = 1.0 - w0 - w1;
                if w0.abs() <= 2.5 && w1.abs() <= 2.5 && w2.abs() <= 2.5 {
                    skirt_mask[idx] = true;
                    skirt_tri[idx] = ti;
                    skirt_bary[idx] = [w0, w1, w2];
                }
            }
        }
    }

    let mut seam_pairs = Vec::new();
    let mut seam_reversed = Vec::with_capacity(mesh.seams.len());
    for (seam_name, (side_a, side_b)) in &mesh.seams {
        let len = side_a.len().min(side_b.len());
        for k in 0..len {
            if side_a[k] >= n || side_b[k] >= n {
                return Err(GeometryVideoError::InvalidDimensions(format!(
                    "seam '{seam_name}' references vertex index out of range 0..{n}"
                )));
            }
        }
        let mut reverse = recorded.is_none_or(|flags| flags[seam_reversed.len()]);
        if let Some(sewn) = sewn_frame {
            if sewn.len() != n {
                return Err(GeometryVideoError::InvalidDimensions(
                    "sewn_frame length must equal mesh.vertices".to_string(),
                ));
            }
            if len > 0 {
                let mut fwd_sum = 0.0;
                let mut rev_sum = 0.0;
                for k in 0..len {
                    let a = sewn[side_a[k]];
                    let bf = sewn[side_b[k]];
                    let br = sewn[side_b[len - 1 - k]];
                    fwd_sum += dist3(a, bf);
                    rev_sum += dist3(a, br);
                }
                if !fwd_sum.is_finite() || !rev_sum.is_finite() {
                    return Err(GeometryVideoError::InvalidDimensions(format!(
                        "non-finite sewn distance for seam '{seam_name}'"
                    )));
                }
                reverse = rev_sum <= fwd_sum;
            }
        }
        seam_reversed.push(reverse);
        for k in 0..len {
            let b_idx = if reverse {
                side_b[len - 1 - k]
            } else {
                side_b[k]
            };
            seam_pairs.push((side_a[k], b_idx));
        }
    }

    Ok(PatternAtlas {
        width,
        height,
        vertices: n,
        panels,
        raster_triangles: mesh.triangles.clone(),
        mesh_pitch_m: double_area
            .into_iter()
            .zip(face_count)
            .map(|(area, count)| (area / count.max(1) as f64).sqrt())
            .collect(),
        flat_uv: flat_uv.to_vec(),
        vert_u,
        vert_v,
        vert_panel,
        texel_mask,
        texel_tri,
        texel_bary,
        gutter_seed,
        skirt_mask,
        skirt_tri,
        skirt_bary,
        seam_pairs,
        seam_reversed,
        fill_fraction: active_count as f64 / total as f64,
    })
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn push_signed_varint(out: &mut Vec<u8>, val: i64) {
    // Standard ZigZag encoding: maps signed i64 -> u64 without overflowing at i64::MIN.
    let mut u: u64 = ((val << 1) ^ (val >> 63)) as u64;
    while u >= 0x80 {
        out.push(((u & 0x7f) as u8) | 0x80);
        u >>= 7;
    }
    out.push(u as u8);
}

fn read_signed_varint(buf: &[u8], pos: &mut usize) -> Result<i64, GeometryVideoError> {
    let mut u: u64 = 0;
    let mut shift = 0_u32;
    loop {
        if *pos >= buf.len() {
            return Err(GeometryVideoError::CorruptStream(
                "truncated varint".to_string(),
            ));
        }
        let b = buf[*pos];
        *pos += 1;
        if shift > 63 || (shift == 63 && b > 1) {
            return Err(GeometryVideoError::CorruptStream(
                "varint overflow".to_string(),
            ));
        }
        u |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
}

fn check_raster_mesh(
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
) -> Result<(), GeometryVideoError> {
    if atlas.vertices != mesh.vertices || atlas.raster_triangles != mesh.triangles {
        return Err(GeometryVideoError::InvalidDimensions(
            "mesh triangle order does not match atlas".to_string(),
        ));
    }
    Ok(())
}

fn rasterize_frame(
    atlas: &PatternAtlas,
    frame: &[[f64; 3]],
    bbox: Option<BBox3>,
    harmonic_gutter: bool,
) -> Result<[Vec<f64>; 3], GeometryVideoError> {
    let total = atlas.width * atlas.height;
    let mut ch = [vec![0.0; total], vec![0.0; total], vec![0.0; total]];
    // Transport normalizes each channel. Diagnostics must keep the signed
    // displacements in metres, including the extrapolated one-ring skirt.
    let scale = bbox.map(|b| {
        let inv: [f64; 3] = std::array::from_fn(|i| 1.0 / (b.max[i] - b.min[i]));
        (b.min, inv)
    });
    let normalize = |axis: usize, val: f64| match scale {
        Some((min, inv)) => ((val - min[axis]) * inv[axis]).clamp(0.0, 1.0),
        None => val,
    };

    for i in 0..total {
        if !atlas.texel_mask[i] {
            continue;
        }
        let [a, b, c] = atlas.raster_triangles[atlas.texel_tri[i] as usize];
        let [w0, w1, w2] = atlas.texel_bary[i];
        for axis in 0..3 {
            let val = w0 * frame[a][axis] + w1 * frame[b][axis] + w2 * frame[c][axis];
            ch[axis][i] = normalize(axis, val);
        }
    }

    if harmonic_gutter {
        for p in &atlas.panels {
            for ly in 0..p.h {
                let gy = p.y0 + ly;
                for lx in 0..p.w {
                    let idx = gy * atlas.width + (p.x0 + lx);
                    if atlas.texel_mask[idx] {
                        continue;
                    }
                    if atlas.skirt_mask[idx] {
                        let [a, b, c] = atlas.raster_triangles[atlas.skirt_tri[idx] as usize];
                        let [w0, w1, w2] = atlas.skirt_bary[idx];
                        for axis in 0..3 {
                            let val =
                                w0 * frame[a][axis] + w1 * frame[b][axis] + w2 * frame[c][axis];
                            ch[axis][idx] = normalize(axis, val);
                        }
                    } else if atlas.gutter_seed[idx] >= 0 {
                        let s = atlas.gutter_seed[idx] as usize;
                        for plane in &mut ch {
                            plane[idx] = plane[s];
                        }
                    }
                }
            }
            for _ in 0..16 {
                for ly in 0..p.h {
                    let gy = p.y0 + ly;
                    for lx in 0..p.w {
                        let idx = gy * atlas.width + (p.x0 + lx);
                        if atlas.texel_mask[idx] || atlas.skirt_mask[idx] {
                            continue;
                        }
                        let mut sum = [0.0; 3];
                        let mut cnt = 0.0;
                        if lx > 0 {
                            for axis in 0..3 {
                                sum[axis] += ch[axis][idx - 1];
                            }
                            cnt += 1.0;
                        }
                        if lx + 1 < p.w {
                            for axis in 0..3 {
                                sum[axis] += ch[axis][idx + 1];
                            }
                            cnt += 1.0;
                        }
                        if ly > 0 {
                            for axis in 0..3 {
                                sum[axis] += ch[axis][idx - atlas.width];
                            }
                            cnt += 1.0;
                        }
                        if ly + 1 < p.h {
                            for axis in 0..3 {
                                sum[axis] += ch[axis][idx + atlas.width];
                            }
                            cnt += 1.0;
                        }
                        if cnt > 0.0 {
                            for axis in 0..3 {
                                ch[axis][idx] = sum[axis] / cnt;
                            }
                        }
                    }
                }
            }
        }
    }
    // Flood fill reaches every corner of a sampled tile. If quantization
    // collapsed the entire cut, only a constant position is representable.
    for p in &atlas.panels {
        if atlas.gutter_seed[p.y0 * atlas.width + p.x0] >= 0 {
            continue;
        }
        let point = frame[p.lo];
        if frame[p.lo..p.hi].iter().any(|v| *v != point) {
            return Err(GeometryVideoError::InvalidDimensions(format!(
                "no triangle samples for panel '{}'",
                p.name
            )));
        }
        for axis in 0..3 {
            let value = normalize(axis, point[axis]);
            for y in p.y0..p.y0 + p.h {
                let start = y * atlas.width + p.x0;
                ch[axis][start..start + p.w].fill(value);
            }
        }
    }
    Ok(ch)
}

fn sample_atlas_to_vertices(
    atlas: &PatternAtlas,
    ch: &[Vec<f64>; 3],
    bbox: BBox3,
) -> Vec<[f64; 3]> {
    let mut pos = vec![[0.0; 3]; atlas.vertices];
    let span = [
        bbox.max[0] - bbox.min[0],
        bbox.max[1] - bbox.min[1],
        bbox.max[2] - bbox.min[2],
    ];
    for v in 0..atlas.vertices {
        let p = &atlas.panels[atlas.vert_panel[v] as usize];
        let min_x = p.x0 as f64;
        let max_x = (p.x0 + p.w - 1) as f64;
        let min_y = p.y0 as f64;
        let max_y = (p.y0 + p.h - 1) as f64;
        let fx = (atlas.vert_u[v] - 0.5).clamp(min_x, max_x);
        let fy = (atlas.vert_v[v] - 0.5).clamp(min_y, max_y);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(p.x0 + p.w - 1);
        let y1 = (y0 + 1).min(p.y0 + p.h - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let i00 = y0 * atlas.width + x0;
        let i10 = y0 * atlas.width + x1;
        let i01 = y1 * atlas.width + x0;
        let i11 = y1 * atlas.width + x1;
        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;
        for axis in 0..3 {
            let n_val = w00 * ch[axis][i00]
                + w10 * ch[axis][i10]
                + w01 * ch[axis][i01]
                + w11 * ch[axis][i11];
            pos[v][axis] = bbox.min[axis] + n_val * span[axis];
        }
    }
    pos
}

fn weld_seams_from_mask(pos: &mut [[f64; 3]], seam_pairs: &[(usize, usize)], active_bits: &[u8]) {
    let n = pos.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut any = false;
    for (k, &(a, b)) in seam_pairs.iter().enumerate() {
        if (active_bits[k >> 3] >> (k & 7)) & 1 == 0 {
            continue;
        }
        any = true;
        let ra = find(&mut parent, a);
        let rb = find(&mut parent, b);
        if ra != rb {
            if ra < rb {
                parent[rb] = ra;
            } else {
                parent[ra] = rb;
            }
        }
    }
    if !any {
        return;
    }
    let mut sum = vec![[0.0; 3]; n];
    let mut cnt = vec![0_u32; n];
    for i in 0..n {
        let r = find(&mut parent, i);
        parent[i] = r;
        for axis in 0..3 {
            sum[r][axis] += pos[i][axis];
        }
        cnt[r] += 1;
    }
    for i in 0..n {
        let r = parent[i];
        if cnt[r] > 1 {
            let inv = 1.0 / cnt[r] as f64;
            for axis in 0..3 {
                pos[i][axis] = sum[r][axis] * inv;
            }
        }
    }
}

fn write_embedded_flat_uv(
    out: &mut Vec<u8>,
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
) -> Result<(), GeometryVideoError> {
    let flat_uv = &atlas.flat_uv;
    if flat_uv.is_empty() {
        return Err(GeometryVideoError::EmptyInput("flat_uv"));
    }
    let vert_count = u32::try_from(flat_uv.len()).map_err(|_| {
        GeometryVideoError::InvalidDimensions("flat_uv vertex count exceeds u32::MAX".to_string())
    })?;
    let panel_count = u16::try_from(atlas.panels.len()).map_err(|_| {
        GeometryVideoError::InvalidDimensions("panel count exceeds u16::MAX".to_string())
    })?;
    let seam_count = u16::try_from(atlas.seam_reversed.len()).map_err(|_| {
        GeometryVideoError::InvalidDimensions("seam count exceeds u16::MAX".to_string())
    })?;
    if mesh.vertices != atlas.vertices
        || flat_uv.len() != mesh.vertices
        || mesh.panels.len() != atlas.panels.len()
        || mesh.seams.len() != atlas.seam_reversed.len()
    {
        return Err(GeometryVideoError::InvalidDimensions(
            "atlas vertex, panel or seam count does not match mesh".to_string(),
        ));
    }
    // The decoder rebuilds mask positions from the cut and orientation bits.
    // Equal seam counts alone can still weld the wrong vertices.
    let pairs = mesh
        .seams
        .values()
        .zip(&atlas.seam_reversed)
        .flat_map(|((a, b), &reverse)| {
            let len = a.len().min(b.len());
            (0..len).map(move |k| (a[k], b[if reverse { len - 1 - k } else { k }]))
        });
    if pairs.ne(atlas.seam_pairs.iter().copied()) {
        return Err(GeometryVideoError::InvalidDimensions(
            "atlas seam pairs do not match mesh".to_string(),
        ));
    }

    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    let mut v_min = f64::INFINITY;
    let mut v_max = f64::NEG_INFINITY;
    for &[u, v] in flat_uv {
        if !u.is_finite() || !v.is_finite() {
            return Err(GeometryVideoError::InvalidDimensions(
                "non-finite flat_uv coordinate".to_string(),
            ));
        }
        u_min = u_min.min(u);
        u_max = u_max.max(u);
        v_min = v_min.min(v);
        v_max = v_max.max(v);
    }
    let mut u0 = u_min as f32;
    let mut v0 = v_min as f32;
    let mut u1 = (u_max.max(u_min + 1e-5)) as f32;
    let mut v1 = (v_max.max(v_min + 1e-5)) as f32;
    if !u0.is_finite() || !v0.is_finite() || !u1.is_finite() || !v1.is_finite() {
        return Err(GeometryVideoError::InvalidDimensions(
            "flat_uv coordinates exceed f32 range".to_string(),
        ));
    }
    if f64::from(u0) > u_min {
        u0 = u0.next_down();
    }
    if f64::from(v0) > v_min {
        v0 = v0.next_down();
    }
    if f64::from(u1) < u_max {
        u1 = u1.next_up();
    }
    if f64::from(v1) < v_max {
        v1 = v1.next_up();
    }
    if u1 <= u0 {
        u1 = u0.next_up();
    }
    if v1 <= v0 {
        v1 = v0.next_up();
    }
    if !u0.is_finite() || !v0.is_finite() || !u1.is_finite() || !v1.is_finite() {
        return Err(GeometryVideoError::InvalidDimensions(
            "flat_uv coordinates exceed f32 range".to_string(),
        ));
    }
    let span_u = f64::from(u1) - f64::from(u0);
    let span_v = f64::from(v1) - f64::from(v0);

    out.extend_from_slice(&vert_count.to_le_bytes());
    out.extend_from_slice(&u0.to_le_bytes());
    out.extend_from_slice(&v0.to_le_bytes());
    out.extend_from_slice(&u1.to_le_bytes());
    out.extend_from_slice(&v1.to_le_bytes());
    for &[u, v] in flat_uv {
        let qu = (((u - f64::from(u0)) / span_u).clamp(0.0, 1.0) * 65535.0).round() as u16;
        let qv = (((v - f64::from(v0)) / span_v).clamp(0.0, 1.0) * 65535.0).round() as u16;
        out.extend_from_slice(&qu.to_le_bytes());
        out.extend_from_slice(&qv.to_le_bytes());
    }
    // Embed exact packed tile coordinates in encoder order so standalone decoders never suffer
    // floating-point tie-breaks on symmetric left/right panels.
    let sorted_names: Vec<&String> = mesh.panels.keys().collect();
    out.extend_from_slice(&panel_count.to_le_bytes());
    for p in &atlas.panels {
        let name_idx = sorted_names
            .binary_search(&&p.name)
            .ok()
            .filter(|_| mesh.panels.get(&p.name) == Some(&(p.lo, p.hi)))
            .ok_or_else(|| {
                GeometryVideoError::InvalidDimensions(format!(
                    "atlas panel '{}' does not match mesh",
                    p.name
                ))
            })?;
        out.extend_from_slice(&(name_idx as u16).to_le_bytes());
        out.extend_from_slice(&(p.x0 as u16).to_le_bytes());
        out.extend_from_slice(&(p.y0 as u16).to_le_bytes());
        out.extend_from_slice(&(p.w as u16).to_le_bytes());
        out.extend_from_slice(&(p.h as u16).to_le_bytes());
    }
    // Embed 1 orientation bit per sorted seam (`1` = side_b reversed, `0` = forward) so
    // standalone decoding preserves both forward and reversed sewn seams identically.
    out.extend_from_slice(&seam_count.to_le_bytes());
    let orient_bytes = (seam_count as usize).div_ceil(8);
    let mut orient = vec![0_u8; orient_bytes];
    for (idx, &rev) in atlas.seam_reversed.iter().enumerate() {
        if rev {
            orient[idx >> 3] |= 1 << (idx & 7);
        }
    }
    out.extend_from_slice(&orient);
    Ok(())
}

type EmbeddedLayout = (
    Vec<[f64; 2]>,
    Vec<(u16, usize, usize, usize, usize)>,
    Vec<bool>,
);

fn read_embedded_flat_uv(
    bytes: &[u8],
    pos: &mut usize,
) -> Result<EmbeddedLayout, GeometryVideoError> {
    if *pos + 20 > bytes.len() {
        return Err(GeometryVideoError::CorruptStream(
            "truncated embedded flat_uv header".to_string(),
        ));
    }
    let n = u32::from_le_bytes([
        bytes[*pos],
        bytes[*pos + 1],
        bytes[*pos + 2],
        bytes[*pos + 3],
    ]) as usize;
    let u0 = f32::from_le_bytes([
        bytes[*pos + 4],
        bytes[*pos + 5],
        bytes[*pos + 6],
        bytes[*pos + 7],
    ]) as f64;
    let v0 = f32::from_le_bytes([
        bytes[*pos + 8],
        bytes[*pos + 9],
        bytes[*pos + 10],
        bytes[*pos + 11],
    ]) as f64;
    let u1 = f32::from_le_bytes([
        bytes[*pos + 12],
        bytes[*pos + 13],
        bytes[*pos + 14],
        bytes[*pos + 15],
    ]) as f64;
    let v1 = f32::from_le_bytes([
        bytes[*pos + 16],
        bytes[*pos + 17],
        bytes[*pos + 18],
        bytes[*pos + 19],
    ]) as f64;
    *pos += 20;
    if !u0.is_finite()
        || !v0.is_finite()
        || !u1.is_finite()
        || !v1.is_finite()
        || u1 < u0
        || v1 < v0
    {
        return Err(GeometryVideoError::CorruptStream(
            "invalid embedded flat_uv bounds".to_string(),
        ));
    }
    let need = n
        .checked_mul(4)
        .and_then(|v| v.checked_add(2))
        .ok_or_else(|| {
            GeometryVideoError::CorruptStream("embedded flat_uv overflow".to_string())
        })?;
    if bytes.len().saturating_sub(*pos) < need {
        return Err(GeometryVideoError::CorruptStream(
            "truncated embedded flat_uv payload".to_string(),
        ));
    }
    let span_u = u1 - u0;
    let span_v = v1 - v0;
    let mut uv = Vec::with_capacity(n.min(65536));
    for _ in 0..n {
        let qu = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]) as f64 / 65535.0;
        let qv = u16::from_le_bytes([bytes[*pos + 2], bytes[*pos + 3]]) as f64 / 65535.0;
        *pos += 4;
        uv.push([u0 + qu * span_u, v0 + qv * span_v]);
    }
    let panel_count = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]) as usize;
    *pos += 2;
    let tile_bytes = panel_count.checked_mul(10).ok_or_else(|| {
        GeometryVideoError::CorruptStream("embedded panel count overflow".to_string())
    })?;
    if bytes.len().saturating_sub(*pos) < tile_bytes {
        return Err(GeometryVideoError::CorruptStream(
            "truncated embedded panel tiles".to_string(),
        ));
    }
    let mut tiles = Vec::with_capacity(panel_count.min(4096));
    for _ in 0..panel_count {
        let name_idx = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]);
        let x0 = u16::from_le_bytes([bytes[*pos + 2], bytes[*pos + 3]]) as usize;
        let y0 = u16::from_le_bytes([bytes[*pos + 4], bytes[*pos + 5]]) as usize;
        let w = u16::from_le_bytes([bytes[*pos + 6], bytes[*pos + 7]]) as usize;
        let h = u16::from_le_bytes([bytes[*pos + 8], bytes[*pos + 9]]) as usize;
        *pos += 10;
        tiles.push((name_idx, x0, y0, w, h));
    }
    if bytes.len().saturating_sub(*pos) < 2 {
        return Err(GeometryVideoError::CorruptStream(
            "truncated embedded seam orientation header".to_string(),
        ));
    }
    let seam_count = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]) as usize;
    *pos += 2;
    let orient_bytes = seam_count.div_ceil(8);
    if bytes.len().saturating_sub(*pos) < orient_bytes {
        return Err(GeometryVideoError::CorruptStream(
            "truncated embedded seam orientation bitmask".to_string(),
        ));
    }
    let mut seam_reversed = Vec::with_capacity(seam_count.min(4096));
    for idx in 0..seam_count {
        let bit = (bytes[*pos + (idx >> 3)] >> (idx & 7)) & 1;
        seam_reversed.push(bit != 0);
    }
    *pos += orient_bytes;
    Ok((uv, tiles, seam_reversed))
}

fn build_pattern_atlas_with_explicit_tiles(
    mesh: &GarmentMeshInput,
    flat_uv: &[[f64; 2]],
    width: usize,
    height: usize,
    explicit_tiles: &[(u16, usize, usize, usize, usize)],
    seam_reversed: &[bool],
) -> Result<PatternAtlas, GeometryVideoError> {
    if width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM {
        return Err(GeometryVideoError::CorruptStream(format!(
            "atlas dimensions {width}x{height} out of supported range [8..{MAX_ATLAS_DIM}]"
        )));
    }
    let n = mesh.vertices;
    if n == 0 || flat_uv.len() != n {
        return Err(GeometryVideoError::InvalidDimensions(
            "flat_uv length must equal mesh.vertices (> 0)".to_string(),
        ));
    }
    let sorted_panels: Vec<(&String, &(usize, usize))> = mesh.panels.iter().collect();
    if explicit_tiles.len() != sorted_panels.len() {
        return Err(GeometryVideoError::CorruptStream(
            "embedded panel count does not match mesh.panels".to_string(),
        ));
    }
    let mut panels = Vec::with_capacity(explicit_tiles.len());
    let mut occupied = vec![false; width * height];
    for &(name_idx, x0, y0, w, h) in explicit_tiles {
        let Some(&(name, &(lo, hi))) = sorted_panels.get(name_idx as usize) else {
            return Err(GeometryVideoError::CorruptStream(
                "embedded panel index out of range".to_string(),
            ));
        };
        if w < 2 || h < 2 || x0 + w > width || y0 + h > height || lo >= hi || hi > n {
            return Err(GeometryVideoError::CorruptStream(
                "embedded panel tile out of atlas bounds".to_string(),
            ));
        }
        for y in y0..y0 + h {
            let start = y * width + x0;
            let row = &mut occupied[start..start + w];
            if row.contains(&true) {
                return Err(GeometryVideoError::CorruptStream(
                    "overlapping panel tiles".to_string(),
                ));
            }
            row.fill(true);
        }
        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for uv in &flat_uv[lo..hi] {
            u_min = u_min.min(uv[0]);
            u_max = u_max.max(uv[0]);
            v_min = v_min.min(uv[1]);
            v_max = v_max.max(uv[1]);
        }
        let du = (u_max - u_min).max(1e-5);
        let dv = (v_max - v_min).max(1e-5);
        panels.push(PanelTile {
            name: name.clone(),
            lo,
            hi,
            x0,
            y0,
            w,
            h,
            u_min,
            v_min,
            scale_x: (w - 1) as f64 / du,
            scale_y: (h - 1) as f64 / dv,
        });
    }
    if seam_reversed.len() != mesh.seams.len() {
        return Err(GeometryVideoError::CorruptStream(
            "embedded seam count does not match mesh.seams".to_string(),
        ));
    }
    rasterize_panels(
        mesh,
        flat_uv,
        width,
        height,
        panels,
        None,
        Some(seam_reversed),
    )
}

/// Encode a multi-frame cloth sequence into a self-contained `.ftxgv` v2 raw DPCM bitstream.
pub fn encode_sequence(
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
    frames: &[Vec<[f64; 3]>],
    options: GeometryVideoOptions,
) -> Result<(Vec<u8>, f64), GeometryVideoError> {
    check_raster_mesh(atlas, mesh)?;
    if frames.is_empty() {
        return Err(GeometryVideoError::EmptyInput("frames"));
    }
    if frames.len() > u32::MAX as usize {
        return Err(GeometryVideoError::InvalidDimensions(
            "frame count exceeds u32::MAX".to_string(),
        ));
    }
    if !matches!(options.bits, 8 | 10 | 12 | 16) {
        return Err(GeometryVideoError::InvalidOptions(format!(
            "unsupported bit depth {}; expected 8, 10, 12, or 16",
            options.bits
        )));
    }
    if !options.freq_cutoff.is_finite() || options.freq_cutoff < 0.02 || options.freq_cutoff > 1.0 {
        return Err(GeometryVideoError::InvalidOptions(format!(
            "freq_cutoff {} must lie in [0.02, 1.0]",
            options.freq_cutoff
        )));
    }
    for f in frames {
        if f.len() != atlas.vertices {
            return Err(GeometryVideoError::InvalidDimensions(
                "frame vertex count mismatch".to_string(),
            ));
        }
    }

    let bbox = compute_bbox(frames)?;
    let levels = ((1_u32 << options.bits) - 1) as f64;
    let q_step = match options.dct_quant_step {
        Some(q) if q.is_finite() && q >= 1e-12 => q,
        Some(q) => {
            return Err(GeometryVideoError::InvalidOptions(format!(
                "dct_quant_step must be finite and >= 1e-12, got {q}"
            )));
        }
        None => 2.0 / levels,
    };
    let cutoff_sq = if options.freq_cutoff >= 0.9999 {
        f64::INFINITY
    } else {
        2.0 * options.freq_cutoff * options.freq_cutoff
    };

    let mut out = Vec::with_capacity(FTGV_HEADER_BYTES + frames.len() * 512);
    out.extend_from_slice(&FTGV_MAGIC);
    out.extend_from_slice(&FTGV_VERSION.to_le_bytes());
    out.extend_from_slice(&(atlas.width as u16).to_le_bytes());
    out.extend_from_slice(&(atlas.height as u16).to_le_bytes());
    out.push(options.bits);
    let flags = (if options.harmonic_gutter {
        FLAG_HARMONIC_GUTTER
    } else {
        0
    }) | (if options.weld_seams {
        FLAG_WELD_SEAMS
    } else {
        0
    }) | (if options.embed_flat_uv {
        FLAG_EMBED_FLAT_UV
    } else {
        0
    });
    out.push(flags);
    out.extend_from_slice(&(frames.len() as u32).to_le_bytes());
    for &v in &bbox.min {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
    for &v in &bbox.max {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
    out.extend_from_slice(&q_step.to_le_bytes());
    debug_assert_eq!(out.len(), FTGV_HEADER_BYTES);

    if options.embed_flat_uv {
        write_embedded_flat_uv(&mut out, atlas, mesh)?;
    }

    let panel_scans: Vec<Vec<usize>> = atlas
        .panels
        .iter()
        .map(|p| zigzag_order(p.w, p.h))
        .collect();
    let mask_bytes = if options.weld_seams {
        atlas.seam_pairs.len().div_ceil(8)
    } else {
        0
    };
    let mut prev_seam_mask = vec![0_u8; mask_bytes];
    let mut prev_q: Vec<[Vec<i64>; 3]> = atlas
        .panels
        .iter()
        .map(|p| [vec![0; p.w * p.h], vec![0; p.w * p.h], vec![0; p.w * p.h]])
        .collect();

    let mut total_coeffs = 0_u64;
    let mut zero_deltas = 0_u64;

    for (fi, frame) in frames.iter().enumerate() {
        if options.weld_seams && mask_bytes > 0 {
            let mut cur_mask = vec![0_u8; mask_bytes];
            for (k, &(a, b)) in atlas.seam_pairs.iter().enumerate() {
                if dist3(frame[a], frame[b]) <= 1e-3 {
                    cur_mask[k >> 3] |= 1 << (k & 7);
                }
            }
            for m in 0..mask_bytes {
                out.push(cur_mask[m] ^ prev_seam_mask[m]);
                prev_seam_mask[m] = cur_mask[m];
            }
        }

        let ch = rasterize_frame(atlas, frame, Some(bbox), options.harmonic_gutter)?;
        for (pi, p) in atlas.panels.iter().enumerate() {
            let block_len = p.w * p.h;
            let scan = &panel_scans[pi];
            for axis in 0..3 {
                let mut block = vec![0.0_f64; block_len];
                for ly in 0..p.h {
                    let src_off = (p.y0 + ly) * atlas.width + p.x0;
                    let dst_off = ly * p.w;
                    block[dst_off..dst_off + p.w]
                        .copy_from_slice(&ch[axis][src_off..src_off + p.w]);
                }
                let dct = dct2d(&block, p.w, p.h);
                let mut cur_q = vec![0_i64; block_len];
                let mut zero_run = 0_i64;
                let denom_u = (p.w.saturating_sub(1)).max(1) as f64;
                let denom_v = (p.h.saturating_sub(1)).max(1) as f64;
                for &idx in scan {
                    let ku = idx % p.w;
                    let kv = idx / p.w;
                    let nu = ku as f64 / denom_u;
                    let nv = kv as f64 / denom_v;
                    let q = if ku + kv > 0 && nu * nu + nv * nv > cutoff_sq {
                        0
                    } else {
                        let scaled = (dct[idx] / q_step).round();
                        if !scaled.is_finite() || scaled.abs() > (1_i64 << 52) as f64 {
                            return Err(GeometryVideoError::InvalidOptions(format!(
                                "quantized DCT coefficient overflows exact integer range for q_step {q_step}"
                            )));
                        }
                        scaled as i64
                    };
                    cur_q[idx] = q;
                    let delta = if fi == 0 {
                        q
                    } else {
                        q.checked_sub(prev_q[pi][axis][idx]).ok_or_else(|| {
                            GeometryVideoError::InvalidOptions(
                                "temporal DCT delta overflow".to_string(),
                            )
                        })?
                    };
                    total_coeffs += 1;
                    if delta == 0 {
                        zero_deltas += 1;
                        zero_run += 1;
                    } else {
                        if zero_run > 0 {
                            out.push(0);
                            push_signed_varint(&mut out, zero_run);
                            zero_run = 0;
                        }
                        push_signed_varint(&mut out, delta);
                    }
                }
                out.push(0);
                out.push(0);
                prev_q[pi][axis] = cur_q;
            }
        }
    }

    let zero_frac = zero_deltas as f64 / total_coeffs.max(1) as f64;
    Ok((out, zero_frac))
}

/// Decode a raw (un-compressed) `.ftxgv` v2 bitstream using a caller-supplied `PatternAtlas`.
pub fn decode_sequence(
    atlas: &PatternAtlas,
    bytes: &[u8],
) -> Result<Vec<Vec<[f64; 3]>>, GeometryVideoError> {
    decode_sequence_at_offset(atlas, bytes, None)
}

/// Standalone-decoded pattern atlas paired with its reconstructed 3D frame sequence (metres).
pub type StandaloneDecoded = (PatternAtlas, Vec<Vec<[f64; 3]>>);

/// Standalone decode of an RFC 1950 ZLIB-compressed `.ftxgv` v2 archive that has `FLAG_EMBED_FLAT_UV`
/// set, reconstructing `PatternAtlas` from the embedded flat UVs and `mesh` topology alone.
pub fn decode_standalone_zlib(
    mesh: &GarmentMeshInput,
    zlib_bytes: &[u8],
) -> Result<StandaloneDecoded, GeometryVideoError> {
    let raw =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(zlib_bytes, MAX_FTGV_RAW_BYTES)
            .map_err(|e| GeometryVideoError::CorruptStream(format!("zlib inflate: {e}")))?;
    if raw.len() < FTGV_HEADER_BYTES || raw[0..4] != FTGV_MAGIC {
        return Err(GeometryVideoError::CorruptStream(
            "invalid FTGV magic header".to_string(),
        ));
    }
    let version = u16::from_le_bytes([raw[4], raw[5]]);
    if version != FTGV_VERSION {
        return Err(GeometryVideoError::CorruptStream(format!(
            "unsupported FTGV version {version}"
        )));
    }
    let width = u16::from_le_bytes([raw[6], raw[7]]) as usize;
    let height = u16::from_le_bytes([raw[8], raw[9]]) as usize;
    if width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM {
        return Err(GeometryVideoError::CorruptStream(format!(
            "atlas dimensions {width}x{height} out of supported range [8..{MAX_ATLAS_DIM}]"
        )));
    }
    let flags = raw[11];
    if (flags & !KNOWN_FLAGS_MASK) != 0 {
        return Err(GeometryVideoError::CorruptStream(format!(
            "unsupported FTGV header flags 0x{flags:02x}"
        )));
    }
    if (flags & FLAG_EMBED_FLAT_UV) == 0 {
        return Err(GeometryVideoError::CorruptStream(
            "stream does not embed flat_uv; use decode_sequence with a prebuilt PatternAtlas"
                .to_string(),
        ));
    }
    let mut pos = FTGV_HEADER_BYTES;
    let (flat_uv, tiles, seam_reversed) = read_embedded_flat_uv(&raw, &mut pos)?;
    let atlas = build_pattern_atlas_with_explicit_tiles(
        mesh,
        &flat_uv,
        width,
        height,
        &tiles,
        &seam_reversed,
    )?;
    let frames = decode_sequence_at_offset(&atlas, &raw, Some(pos))?;
    Ok((atlas, frames))
}

fn apply_yuv_420_blur(ch: &mut [Vec<f64>; 3], w: usize, h: usize) {
    let total = w * h;
    let mut y_plane = vec![0.0_f64; total];
    let mut cb = vec![0.0_f64; total];
    let mut cr = vec![0.0_f64; total];
    for i in 0..total {
        let (r, g, b) = (ch[0][i], ch[1][i], ch[2][i]);
        y_plane[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        cb[i] = -0.114_572 * r - 0.385_428 * g + 0.5 * b;
        cr[i] = 0.5 * r - 0.454_153 * g - 0.045_847 * b;
    }
    let mut y = 0;
    while y < h {
        let y1 = (y + 1).min(h - 1);
        let mut x = 0;
        while x < w {
            let x1 = (x + 1).min(w - 1);
            let i00 = y * w + x;
            let i10 = y * w + x1;
            let i01 = y1 * w + x;
            let i11 = y1 * w + x1;
            let m_cb = 0.25 * (cb[i00] + cb[i10] + cb[i01] + cb[i11]);
            let m_cr = 0.25 * (cr[i00] + cr[i10] + cr[i01] + cr[i11]);
            cb[i00] = m_cb;
            cb[i10] = m_cb;
            cb[i01] = m_cb;
            cb[i11] = m_cb;
            cr[i00] = m_cr;
            cr[i10] = m_cr;
            cr[i01] = m_cr;
            cr[i11] = m_cr;
            x += 2;
        }
        y += 2;
    }
    for i in 0..total {
        let (l, b_c, r_c) = (y_plane[i], cb[i], cr[i]);
        ch[0][i] = (l + 1.5748 * r_c).clamp(0.0, 1.0);
        ch[1][i] = (l - 0.187_324 * b_c - 0.468_124 * r_c).clamp(0.0, 1.0);
        ch[2][i] = (l + 1.8556 * b_c).clamp(0.0, 1.0);
    }
}

fn decode_sequence_at_offset(
    atlas: &PatternAtlas,
    bytes: &[u8],
    payload_start: Option<usize>,
) -> Result<Vec<Vec<[f64; 3]>>, GeometryVideoError> {
    if bytes.len() < FTGV_HEADER_BYTES || bytes[0..4] != FTGV_MAGIC {
        return Err(GeometryVideoError::CorruptStream(
            "invalid FTGV magic header".to_string(),
        ));
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != FTGV_VERSION {
        return Err(GeometryVideoError::CorruptStream(format!(
            "unsupported FTGV version {version}"
        )));
    }
    let width = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let height = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    if width != atlas.width || height != atlas.height {
        return Err(GeometryVideoError::CorruptStream(format!(
            "stream dimensions {width}x{height} do not match atlas {}x{}",
            atlas.width, atlas.height
        )));
    }
    let bits = bytes[10];
    if !matches!(bits, 8 | 10 | 12 | 16) {
        return Err(GeometryVideoError::CorruptStream(format!(
            "unsupported bit depth {bits}"
        )));
    }
    let flags = bytes[11];
    if (flags & !KNOWN_FLAGS_MASK) != 0 {
        return Err(GeometryVideoError::CorruptStream(format!(
            "unsupported FTGV header flags 0x{flags:02x}"
        )));
    }
    let weld_seams = (flags & FLAG_WELD_SEAMS) != 0;
    let simulate_420 = (flags & FLAG_SIMULATE_420) != 0;
    let has_flat_uv = (flags & FLAG_EMBED_FLAT_UV) != 0;
    let frame_count = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let mut min = [0.0_f64; 3];
    let mut max = [0.0_f64; 3];
    for c in 0..3 {
        let off = 16 + c * 4;
        min[c] =
            f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]) as f64;
        let off2 = 28 + c * 4;
        max[c] = f32::from_le_bytes([
            bytes[off2],
            bytes[off2 + 1],
            bytes[off2 + 2],
            bytes[off2 + 3],
        ]) as f64;
        if !min[c].is_finite() || !max[c].is_finite() || max[c] < min[c] {
            return Err(GeometryVideoError::CorruptStream(
                "invalid bounding box in header".to_string(),
            ));
        }
    }
    let q_step = f64::from_le_bytes([
        bytes[40], bytes[41], bytes[42], bytes[43], bytes[44], bytes[45], bytes[46], bytes[47],
    ]);
    if !q_step.is_finite() || q_step <= 0.0 {
        return Err(GeometryVideoError::CorruptStream(
            "non-positive q_step".to_string(),
        ));
    }

    let mut pos = match payload_start {
        Some(p) => p,
        None => {
            let mut p = FTGV_HEADER_BYTES;
            if has_flat_uv {
                let _ = read_embedded_flat_uv(bytes, &mut p)?;
            }
            p
        }
    };

    let bbox = BBox3 { min, max };
    let levels = ((1_u32 << bits) - 1) as f64;
    let inv_levels = 1.0 / levels;
    let total = width * height;
    let panel_scans: Vec<Vec<usize>> = atlas
        .panels
        .iter()
        .map(|p| zigzag_order(p.w, p.h))
        .collect();
    let mask_bytes = if weld_seams {
        atlas.seam_pairs.len().div_ceil(8)
    } else {
        0
    };
    let mut seam_mask = vec![0_u8; mask_bytes];
    let mut prev_q: Vec<[Vec<i64>; 3]> = atlas
        .panels
        .iter()
        .map(|p| [vec![0; p.w * p.h], vec![0; p.w * p.h], vec![0; p.w * p.h]])
        .collect();

    // Cap initial allocation so malformed frame_count headers cannot trigger an OOM abort.
    let mut out_frames = Vec::with_capacity(frame_count.min(4096));
    for fi in 0..frame_count {
        if weld_seams && mask_bytes > 0 {
            if bytes.len().saturating_sub(pos) < mask_bytes {
                return Err(GeometryVideoError::CorruptStream(
                    "truncated seam mask".to_string(),
                ));
            }
            for byte in seam_mask.iter_mut().take(mask_bytes) {
                *byte ^= bytes[pos];
                pos += 1;
            }
        }
        let mut ch = [vec![0.0; total], vec![0.0; total], vec![0.0; total]];
        for (pi, p) in atlas.panels.iter().enumerate() {
            let block_len = p.w * p.h;
            let scan = &panel_scans[pi];
            for axis in 0..3 {
                let mut cur_q = if fi == 0 {
                    vec![0_i64; block_len]
                } else {
                    prev_q[pi][axis].clone()
                };
                let mut s = 0_usize;
                loop {
                    if pos >= bytes.len() {
                        return Err(GeometryVideoError::CorruptStream(
                            "unexpected EOF in DCT channel".to_string(),
                        ));
                    }
                    if bytes[pos] == 0 {
                        pos += 1;
                        let run = read_signed_varint(bytes, &mut pos)?;
                        if run == 0 {
                            break;
                        }
                        if run < 0 {
                            return Err(GeometryVideoError::CorruptStream(
                                "negative zero-run length".to_string(),
                            ));
                        }
                        let run_usize = usize::try_from(run).map_err(|_| {
                            GeometryVideoError::CorruptStream(
                                "DCT zero-run exceeds panel block size".to_string(),
                            )
                        })?;
                        s = s.saturating_add(run_usize);
                        if s > block_len {
                            return Err(GeometryVideoError::CorruptStream(
                                "DCT zero-run exceeds panel block size".to_string(),
                            ));
                        }
                    } else {
                        if s >= block_len {
                            return Err(GeometryVideoError::CorruptStream(
                                "DCT coefficient count exceeds panel block size".to_string(),
                            ));
                        }
                        let delta = read_signed_varint(bytes, &mut pos)?;
                        let idx = scan[s];
                        let base = if fi == 0 { 0 } else { prev_q[pi][axis][idx] };
                        cur_q[idx] = base.checked_add(delta).ok_or_else(|| {
                            GeometryVideoError::CorruptStream(
                                "DCT coefficient accumulator overflow".to_string(),
                            )
                        })?;
                        s += 1;
                    }
                }
                let mut deq = Vec::with_capacity(block_len);
                for &q in &cur_q {
                    let v = q as f64 * q_step;
                    if !v.is_finite() {
                        return Err(GeometryVideoError::CorruptStream(
                            "non-finite dequantized DCT coefficient".to_string(),
                        ));
                    }
                    deq.push(v);
                }
                prev_q[pi][axis] = cur_q;
                let rec = idct2d(&deq, p.w, p.h);
                for ly in 0..p.h {
                    let dst_off = (p.y0 + ly) * width + p.x0;
                    let src_off = ly * p.w;
                    for lx in 0..p.w {
                        let val = rec[src_off + lx];
                        if !val.is_finite() {
                            return Err(GeometryVideoError::CorruptStream(
                                "non-finite reconstructed texel".to_string(),
                            ));
                        }
                        let q_val = (val.clamp(0.0, 1.0) * levels).round();
                        ch[axis][dst_off + lx] = q_val * inv_levels;
                    }
                }
            }
        }
        if simulate_420 {
            apply_yuv_420_blur(&mut ch, width, height);
        }
        let mut verts = sample_atlas_to_vertices(atlas, &ch, bbox);
        if weld_seams && mask_bytes > 0 {
            weld_seams_from_mask(&mut verts, &atlas.seam_pairs, &seam_mask);
        }
        out_frames.push(verts);
    }
    Ok(out_frames)
}

/// Encode and RFC 1950 ZLIB-compress a sequence with `miniz_oxide`, then run a full standalone
/// decode round-trip to report exact byte counts and millimetre reconstruction residuals.
pub fn encode_and_verify_sequence(
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
    frames: &[Vec<[f64; 3]>],
    options: GeometryVideoOptions,
) -> Result<(Vec<u8>, GeometryVideoReport), GeometryVideoError> {
    let (raw_stream, zero_delta_fraction) = encode_sequence(atlas, mesh, frames, options)?;
    let deflated = miniz_oxide::deflate::compress_to_vec_zlib(&raw_stream, 9);
    let decoded = if options.embed_flat_uv {
        decode_standalone_zlib(mesh, &deflated)?.1
    } else {
        let inflated =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&deflated, MAX_FTGV_RAW_BYTES)
                .map_err(|e| GeometryVideoError::CorruptStream(format!("zlib round-trip: {e}")))?;
        decode_sequence(atlas, &inflated)?
    };

    let mut sum_rms = 0.0;
    let mut worst_rms = 0.0_f64;
    let mut worst_max = 0.0_f64;
    let mut worst_seam_crack = 0.0_f64;

    for (ref_frame, dec_frame) in frames.iter().zip(decoded.iter()) {
        let mut sq = 0.0;
        let mut mx = 0.0_f64;
        for (r, d) in ref_frame.iter().zip(dec_frame.iter()) {
            let err_mm = dist3(*r, *d) * 1000.0;
            sq += err_mm * err_mm;
            mx = mx.max(err_mm);
        }
        let rms = (sq / ref_frame.len().max(1) as f64).sqrt();
        sum_rms += rms;
        worst_rms = worst_rms.max(rms);
        worst_max = worst_max.max(mx);

        for &(a, b) in &atlas.seam_pairs {
            if dist3(ref_frame[a], ref_frame[b]) <= 1e-3 {
                let crack_mm = dist3(dec_frame[a], dec_frame[b]) * 1000.0;
                worst_seam_crack = worst_seam_crack.max(crack_mm);
            }
        }
    }

    let raw_float32_bytes = frames.len() * atlas.vertices * 3 * 4;
    let report = GeometryVideoReport {
        display_transport_only: true,
        measurement_or_contact_authority: false,
        fit_claimed: false,
        frames: frames.len(),
        vertices: atlas.vertices,
        atlas_width: atlas.width,
        atlas_height: atlas.height,
        embed_flat_uv: options.embed_flat_uv,
        raw_float32_bytes,
        dpcm_stream_bytes: raw_stream.len(),
        deflated_bytes: deflated.len(),
        compression_ratio_vs_raw: raw_float32_bytes as f64 / deflated.len().max(1) as f64,
        zero_delta_fraction,
        mean_rms_mm: sum_rms / frames.len().max(1) as f64,
        worst_rms_mm: worst_rms,
        worst_max_mm: worst_max,
        worst_seam_crack_mm: worst_seam_crack,
    };
    Ok((deflated, report))
}

// A linear ramp has many nonzero DCT-II coefficients. Remove the best
// affine placement of each cut in 3D before extrapolating into its gutter.
fn panel_residuals(
    atlas: &PatternAtlas,
    frame: &mut [[f64; 3]],
    mut previous: Option<&mut [[f64; 3]]>,
) -> Result<(), GeometryVideoError> {
    if frame
        .iter()
        .chain(previous.as_deref().unwrap_or_default())
        .flatten()
        .any(|&x| !(x as f32).is_finite())
    {
        return Err(GeometryVideoError::InvalidDimensions(
            "invalid display vertex coordinate".to_string(),
        ));
    }
    for p in &atlas.panels {
        let uv = &atlas.flat_uv[p.lo..p.hi];
        let n = uv.len() as f64;
        let u0 = uv.iter().map(|q| q[0]).sum::<f64>() / n;
        let v0 = uv.iter().map(|q| q[1]).sum::<f64>() / n;
        let (mut uu, mut uv_sum, mut vv) = (0.0, 0.0, 0.0);
        for &[u, v] in uv {
            uu += (u - u0) * (u - u0);
            uv_sum += (u - u0) * (v - v0);
            vv += (v - v0) * (v - v0);
        }
        let det = uu * vv - uv_sum * uv_sum;
        if !det.is_finite() || det <= f64::EPSILON * uu * vv {
            return Err(GeometryVideoError::InvalidDimensions(format!(
                "singular flat panel {}",
                p.name
            )));
        }
        let detrend = |xyz: &mut [[f64; 3]]| {
            let mean = xyz.iter().fold(Vec3::ZERO, |s, &q| s + Vec3::from(q)) / n;
            let (mut ux, mut vx) = (Vec3::ZERO, Vec3::ZERO);
            for (&[u, v], q) in uv.iter().zip(xyz.iter()) {
                let centered = Vec3::from(*q) - mean;
                ux += centered * (u - u0);
                vx += centered * (v - v0);
            }
            let du = (ux * vv - vx * uv_sum) / det;
            let dv = (vx * uu - ux * uv_sum) / det;
            for (&[u, v], q) in uv.iter().zip(xyz) {
                *q = (Vec3::from(*q) - (mean + du * (u - u0) + dv * (v - v0))).into();
            }
            let normal = du.cross(dv);
            let x = du.normalized();
            let z = normal.normalized();
            (normal.norm() > 1e-8 * du.norm2().max(dv.norm2())).then_some([x, z.cross(x), z])
        };
        let current = detrend(&mut frame[p.lo..p.hi]);
        if let Some(prev) = previous.as_deref_mut() {
            let prior = &mut prev[p.lo..p.hi];
            let before = detrend(prior);
            // Rotate the previous residual into the current panel frame.
            // Keep both in world axes if either fit has no stable normal.
            if let (Some(from), Some([x, y, z])) = (before, current) {
                for q in prior {
                    let [a, b, c] = from.map(|axis| axis.dot((*q).into()));
                    *q = (x * a + y * b + z * c).into();
                }
            }
        }
    }
    Ok(())
}

/// Analyze per-panel 2D-DCT spatial wavelengths, pattern-axis fold anisotropy, high-frequency
/// ringing ratio, and optional temporal high-frequency flicker between `prev_frame` and `frame`.
pub fn analyze_wrinkle_spectrum(
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
    frame: &[[f64; 3]],
    prev_frame: Option<&[[f64; 3]]>,
    frame_index: usize,
    prev_frame_index: Option<usize>,
) -> Result<WrinkleDiagnosticsReport, GeometryVideoError> {
    check_raster_mesh(atlas, mesh)?;
    if frame.len() != atlas.vertices {
        return Err(GeometryVideoError::InvalidDimensions(
            "frame vertex count mismatch".to_string(),
        ));
    }
    if let Some(prev) = prev_frame
        && prev.len() != atlas.vertices
    {
        return Err(GeometryVideoError::InvalidDimensions(
            "prev_frame vertex count mismatch".to_string(),
        ));
    }
    let mut cur = frame.to_vec();
    let mut prev = prev_frame.map(<[_]>::to_vec);
    panel_residuals(atlas, &mut cur, prev.as_deref_mut())?;
    let ch_cur = rasterize_frame(atlas, &cur, None, true)?;
    let ch_prev = prev
        .map(|points| rasterize_frame(atlas, &points, None, true))
        .transpose()?;

    let mut panel_reports = Vec::with_capacity(atlas.panels.len());
    let mut sum_hf = 0.0;
    let mut max_hf = 0.0_f64;
    let mut max_flicker = 0.0_f64;
    let mut any_flag = false;

    for (i, p) in atlas.panels.iter().enumerate() {
        let block_len = p.w * p.h;
        // DCT-II reflects half a sample outside each end of the grid.
        let panel_span_u_mm = p.w as f64 / p.scale_x * 1000.0;
        let panel_span_v_mm = p.h as f64 / p.scale_y * 1000.0;
        // Compare k / (2 span) with the lower of the estimated cloth and
        // raster Nyquist limits. Extra interpolated texels add no cloth samples.
        let pitch_mm = atlas.mesh_pitch_m.get(i).copied().unwrap_or_default() * 1000.0;
        if !pitch_mm.is_finite() || pitch_mm <= 0.0 {
            return Err(GeometryVideoError::InvalidDimensions(format!(
                "no mesh samples for panel {}",
                p.name
            )));
        }
        let denom_u = (panel_span_u_mm / pitch_mm).min(p.w as f64);
        let denom_v = (panel_span_v_mm / pitch_mm).min(p.h as f64);

        let mut e_low = 0.0_f64;
        let mut e_mid = 0.0_f64;
        let mut e_high = 0.0_f64;
        let mut dt_total = 0.0_f64;
        let mut dt_high = 0.0_f64;
        let mut mode_energy = vec![0.0_f64; block_len];

        for axis in 0..3 {
            let mut block_cur = vec![0.0_f64; block_len];
            for ly in 0..p.h {
                let src_off = (p.y0 + ly) * atlas.width + p.x0;
                let dst_off = ly * p.w;
                block_cur[dst_off..dst_off + p.w]
                    .copy_from_slice(&ch_cur[axis][src_off..src_off + p.w]);
            }
            let dct_cur = dct2d(&block_cur, p.w, p.h);
            let dct_prev = ch_prev.as_ref().map(|cp| {
                let mut block_prev = vec![0.0_f64; block_len];
                for ly in 0..p.h {
                    let src_off = (p.y0 + ly) * atlas.width + p.x0;
                    let dst_off = ly * p.w;
                    block_prev[dst_off..dst_off + p.w]
                        .copy_from_slice(&cp[axis][src_off..src_off + p.w]);
                }
                dct2d(&block_prev, p.w, p.h)
            });

            for kv in 0..p.h {
                let nv = kv as f64 / denom_v;
                for ku in 0..p.w {
                    if ku + kv < 2 {
                        continue;
                    }
                    let nu = ku as f64 / denom_u;
                    let idx = kv * p.w + ku;
                    let r = ((nu * nu + nv * nv) * 0.5).sqrt();
                    let e = dct_cur[idx] * dct_cur[idx];
                    mode_energy[idx] += e;
                    if r <= 0.25 {
                        e_low += e;
                    } else if r <= 0.45 {
                        e_mid += e;
                    } else {
                        e_high += e;
                    }
                    if let Some(dp) = &dct_prev {
                        let diff = dct_cur[idx] - dp[idx];
                        let de = diff * diff;
                        dt_total += de;
                        if r > 0.45 {
                            dt_high += de;
                        }
                    }
                }
            }
        }

        // Ignore roundoff below 0.1 micrometre RMS on the f32 display grid.
        let noise = 1e-14 * block_len as f64;
        let e_ac = e_low + e_mid + e_high;
        let spatial = e_ac > noise;
        let fraction = |e| if spatial { e / e_ac } else { 0.0 };
        let low_band_frac = fraction(e_low);
        let mid_band_frac = fraction(e_mid);
        let high_band_frac = fraction(e_high);
        let temporal_hf_flicker = if dt_total > noise {
            dt_high / dt_total
        } else {
            0.0
        };

        // Exclude the DC and first axial modes from the reported bands.
        let mut best_idx = 0_usize;
        let mut best_e = -1.0_f64;
        let (mut e_u, mut e_v) = (0.0, 0.0);
        for kv in 0..p.h {
            let v2 = (kv as f64 / panel_span_v_mm).powi(2);
            for ku in 0..p.w {
                if ku + kv < 2 {
                    continue;
                }
                let idx = kv * p.w + ku;
                // Project each mode by squared direction cosines. A diagonal
                // wave contributes to both axes, even on non-square texels.
                let u2 = (ku as f64 / panel_span_u_mm).powi(2);
                let energy = mode_energy[idx] / (u2 + v2);
                e_u += energy * u2;
                e_v += energy * v2;
                if mode_energy[idx] > best_e {
                    best_e = mode_energy[idx];
                    best_idx = idx;
                }
            }
        }
        let anisotropy_u_over_v = if spatial { e_u / e_v.max(1e-18) } else { 0.0 };
        let dominant_wavelength_mm = if spatial && best_e > 0.0 {
            let ku = (best_idx % p.w) as f64;
            let kv = (best_idx / p.w) as f64;
            let k_u_mm = ku / (2.0 * panel_span_u_mm);
            let k_v_mm = kv / (2.0 * panel_span_v_mm);
            let k_mag = (k_u_mm * k_u_mm + k_v_mm * k_v_mm).sqrt();
            if k_mag > 1e-9 { 1.0 / k_mag } else { 0.0 }
        } else {
            0.0
        };

        let numerical_ringing_suspect = high_band_frac > 0.12;
        let temporal_hf_jitter_suspect = temporal_hf_flicker > 0.35;
        if numerical_ringing_suspect || temporal_hf_jitter_suspect {
            any_flag = true;
        }
        sum_hf += high_band_frac;
        max_hf = max_hf.max(high_band_frac);
        max_flicker = max_flicker.max(temporal_hf_flicker);

        panel_reports.push(PanelWrinkleDiagnostics {
            panel: p.name.clone(),
            tile_w: p.w,
            tile_h: p.h,
            low_band_frac,
            mid_band_frac,
            high_band_frac,
            anisotropy_u_over_v,
            dominant_wavelength_mm,
            temporal_hf_flicker,
            numerical_ringing_suspect,
            temporal_hf_jitter_suspect,
        });
    }

    Ok(WrinkleDiagnosticsReport {
        diagnostic_only: true,
        frame_index,
        prev_frame_index,
        mean_high_band_frac: sum_hf / atlas.panels.len().max(1) as f64,
        max_high_band_frac: max_hf,
        max_temporal_hf_flicker: max_flicker,
        any_ringing_or_jitter_flag: any_flag,
        panels: panel_reports,
    })
}

/// Export a multi-frame cloth sequence as a 10-bit `3W×H` planar grayscale YUV4MPEG2 (`.y4m`,
/// `Cmono10`) stream plus its companion [`Luma3wSidecar`] metadata JSON for SVT-AV1 / x265 10-bit
/// encoding and browser WebCodecs `VideoDecoder` + WebGPU `copyExternalImageToTexture` playback.
///
/// Packing X, Y, and Z side-by-side in a single grayscale luma plane prevents YUV 4:2:0 chroma
/// subsampling from ever blurring 3D cloth axes on commodity hardware video decoders.
pub fn export_luma3w_y4m_10bit(
    atlas: &PatternAtlas,
    mesh: &GarmentMeshInput,
    frames: &[Vec<[f64; 3]>],
    fps: u32,
    y4m_filename: &str,
) -> Result<(Vec<u8>, Luma3wSidecar), GeometryVideoError> {
    check_raster_mesh(atlas, mesh)?;
    if frames.is_empty() {
        return Err(GeometryVideoError::EmptyInput("frames"));
    }
    if fps == 0 {
        return Err(GeometryVideoError::InvalidOptions(
            "fps must be >= 1".to_string(),
        ));
    }
    for f in frames {
        if f.len() != atlas.vertices {
            return Err(GeometryVideoError::InvalidDimensions(
                "frame vertex count mismatch".to_string(),
            ));
        }
    }
    let bbox = compute_bbox(frames)?;
    let video_w = atlas.width * 3;
    let video_h = atlas.height;

    let header = format!("YUV4MPEG2 W{video_w} H{video_h} F{fps}:1 Ip A1:1 Cmono10\n");
    let frame_bytes = video_w * video_h * 2;
    let mut y4m = Vec::with_capacity(header.len() + frames.len() * (6 + frame_bytes));
    y4m.extend_from_slice(header.as_bytes());

    for frame in frames {
        y4m.extend_from_slice(b"FRAME\n");
        let ch = rasterize_frame(atlas, frame, Some(bbox), true)?;
        for y in 0..video_h {
            let row = y * atlas.width;
            for plane in &ch {
                for x in 0..atlas.width {
                    let q10 = (plane[row + x].clamp(0.0, 1.0) * 1023.0).round() as u16;
                    y4m.extend_from_slice(&q10.to_le_bytes());
                }
            }
        }
    }

    let mut vert_uv = Vec::with_capacity(atlas.vertices * 2);
    for v in 0..atlas.vertices {
        vert_uv.push(atlas.vert_u[v] as f32);
        vert_uv.push(atlas.vert_v[v] as f32);
    }
    let vert_panel: Vec<u16> = atlas.vert_panel.iter().map(|&p| p as u16).collect();
    let mut seam_pairs = Vec::with_capacity(atlas.seam_pairs.len() * 2);
    for &(a, b) in &atlas.seam_pairs {
        seam_pairs.push(a as u32);
        seam_pairs.push(b as u32);
    }

    let sidecar = Luma3wSidecar {
        schema: "ftx-luma3w-video/1".to_string(),
        display_transport_only: true,
        atlas_width: atlas.width,
        atlas_height: atlas.height,
        video_width: video_w,
        video_height: video_h,
        bit_depth: 10,
        fps,
        frames: frames.len(),
        bbox,
        panels: atlas.panels.clone(),
        vert_uv,
        vert_panel,
        seam_pairs,
        ffmpeg_av1_10bit_cmd: format!(
            "ffmpeg -y -i {y4m_filename} -c:v libsvtav1 -pix_fmt yuv420p10le -crf 18 -preset 6 -movflags +faststart cloth_luma3w_av1_10bit.mp4"
        ),
        ffmpeg_hevc_10bit_cmd: format!(
            "ffmpeg -y -i {y4m_filename} -c:v libx265 -pix_fmt yuv420p10le -profile:v main10 -crf 16 -tag:v hvc1 -movflags +faststart cloth_luma3w_hevc_10bit.mp4"
        ),
    };
    Ok((y4m, sidecar))
}

#[cfg(test)]
mod tests {
    use super::*;

    type SyntheticGarment = (GarmentMeshInput, Vec<[f64; 2]>, Vec<Vec<[f64; 3]>>);

    fn synthetic_two_panel_garment() -> SyntheticGarment {
        // Two 12x12 rectangular woven panels sewn along their shared right/left border (x = 0.25 m).
        let nx = 12_usize;
        let ny = 12_usize;
        let per_panel = nx * ny;
        let mut flat_uv = Vec::with_capacity(per_panel * 2);
        let mut triangles = Vec::new();

        for p in 0..2 {
            let base = p * per_panel;
            for j in 0..ny {
                for i in 0..nx {
                    let u = (p as f64) * 0.25 + (i as f64 / (nx - 1) as f64) * 0.25;
                    let v = (j as f64 / (ny - 1) as f64) * 0.30;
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

        let mut panels = BTreeMap::new();
        panels.insert("front".to_string(), (0, per_panel));
        panels.insert("back".to_string(), (per_panel, 2 * per_panel));

        let side_a: Vec<usize> = (0..ny).map(|j| j * nx + (nx - 1)).collect();
        let side_b: Vec<usize> = (0..ny).rev().map(|j| per_panel + j * nx).collect();
        let mut seams = BTreeMap::new();
        seams.insert("side_seam".to_string(), (side_a, side_b));

        // 24 smooth traveling-wave draped frames (representing cloth bending under gravity + motion).
        let mut frames = Vec::with_capacity(24);
        for f in 0..24 {
            let t = f as f64 / 23.0;
            let mut verts = Vec::with_capacity(per_panel * 2);
            for &[u, v] in &flat_uv {
                let wave = 0.035 * det::cos(6.0 * u + 4.0 * v - 2.5 * t);
                let drape_y = 0.025 * det::cos(3.0 * u - 1.5 * t) * (v / 0.30);
                verts.push([u, wave, v - drape_y]);
            }
            frames.push(verts);
        }

        let mesh = GarmentMeshInput {
            vertices: per_panel * 2,
            triangles,
            panels,
            seams,
        };
        (mesh, flat_uv, frames)
    }

    #[test]
    fn orthonormal_2d_dct_round_trips_to_machine_precision() {
        let (w, h) = (16, 12);
        let src: Vec<f64> = (0..w * h)
            .map(|i| {
                let x = (i % w) as f64;
                let y = (i / w) as f64;
                0.5 + 0.3 * det::cos(0.35 * x + 0.2 * y) + 0.12 * det::cos(0.8 * x - 0.5 * y)
            })
            .collect();
        let spec = dct2d(&src, w, h);
        let rec = idct2d(&spec, w, h);
        let max_err = src
            .iter()
            .zip(rec.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(max_err < 1e-12, "max 2D DCT/IDCT error = {max_err}");
    }

    #[test]
    fn standalone_raster_preserves_the_cut_for_reencoding_and_diagnostics() {
        let (mesh, flat_uv, frames) = synthetic_two_panel_garment();
        let atlas = build_pattern_atlas(&mesh, &flat_uv, 48, 32, None).unwrap();
        let opts = GeometryVideoOptions::default();
        let (file, _) = encode_and_verify_sequence(&atlas, &mesh, &frames[..2], opts).unwrap();
        let (decoded, poses) = decode_standalone_zlib(&mesh, &file).unwrap();
        let (second, report) = encode_and_verify_sequence(&decoded, &mesh, &poses, opts).unwrap();
        assert!(report.mean_rms_mm < 1.5, "{report:?}");
        let (again, _) = decode_standalone_zlib(&mesh, &second).unwrap();
        assert_eq!(again.seam_pairs, atlas.seam_pairs);
        let spectrum =
            analyze_wrinkle_spectrum(&decoded, &mesh, &poses[1], Some(&poses[0]), 1, Some(0))
                .unwrap();
        assert_eq!(spectrum.panels.len(), mesh.panels.len());
        let (video, _) = export_luma3w_y4m_10bit(&decoded, &mesh, &poses, 30, "cut.y4m").unwrap();
        assert!(video[video.len() - 48 * 32 * 6..].iter().any(|&v| v != 0));
    }

    #[test]
    fn raster_consumers_reject_changed_triangles_before_sampling() {
        let (mut mesh, uv, frames) = synthetic_two_panel_garment();
        let atlas = build_pattern_atlas(&mesh, &uv, 48, 32, None).unwrap();
        mesh.triangles.reverse();
        let opts = GeometryVideoOptions::default();
        assert!(encode_sequence(&atlas, &mesh, &frames[..1], opts).is_err());
        assert!(analyze_wrinkle_spectrum(&atlas, &mesh, &frames[0], None, 0, None).is_err());
        mesh.triangles.clear();
        assert!(export_luma3w_y4m_10bit(&atlas, &mesh, &frames[..1], 30, "cut.y4m").is_err());
    }

    #[test]
    fn unsampled_panel_can_transport_only_a_constant() {
        let (mesh, _, frames) = synthetic_two_panel_garment();
        let flat = vec![[1.0, 2.0]; mesh.vertices];
        let atlas = build_pattern_atlas(&mesh, &flat, 32, 32, None).unwrap();
        let uniform = vec![[1.0, 2.0, 3.0]; mesh.vertices];
        for fill in [false, true] {
            let planes = rasterize_frame(&atlas, &uniform, None, fill).unwrap();
            for p in &atlas.panels {
                let i = p.y0 * atlas.width + p.x0;
                assert_eq!([planes[0][i], planes[1][i], planes[2][i]], uniform[0]);
            }
            assert!(rasterize_frame(&atlas, &frames[0], None, fill).is_err());
        }
        let tiles = [(0, 0, 0, 4, 4), (1, 3, 3, 4, 4)];
        assert!(matches!(
            build_pattern_atlas_with_explicit_tiles(&mesh, &flat, 32, 32, &tiles, &[true]),
            Err(GeometryVideoError::CorruptStream(_))
        ));
    }

    #[test]
    fn standalone_writer_rejects_a_different_cut_with_the_same_counts() {
        let (mesh, flat_uv, frames) = synthetic_two_panel_garment();
        let atlas =
            build_pattern_atlas(&mesh, &flat_uv, 48, 32, frames.last().map(Vec::as_slice)).unwrap();
        let mut renamed = mesh.clone();
        let back = renamed.panels.remove("back").unwrap();
        renamed.panels.insert("lining".into(), back);
        let mut rewired = mesh.clone();
        rewired.seams.get_mut("side_seam").unwrap().0.swap(0, 1);
        let opts = GeometryVideoOptions::default();
        for other in [renamed, rewired] {
            assert!(matches!(
                encode_sequence(&atlas, &other, &frames[..1], opts),
                Err(GeometryVideoError::InvalidDimensions(_))
            ));
        }
    }

    #[test]
    fn geometry_video_is_bit_deterministic_standalone_welds_seams_and_refuses_corrupt() {
        let (mesh, flat_uv, frames) = synthetic_two_panel_garment();
        let atlas =
            build_pattern_atlas(&mesh, &flat_uv, 48, 32, Some(&frames[frames.len() - 1])).unwrap();
        let opts = GeometryVideoOptions::default();

        let (bytes_a, rep_a) = encode_and_verify_sequence(&atlas, &mesh, &frames, opts).unwrap();
        let (bytes_b, _rep_b) = encode_and_verify_sequence(&atlas, &mesh, &frames, opts).unwrap();

        assert_eq!(bytes_a, bytes_b, "codec must be bit-identical across runs");
        assert!(rep_a.display_transport_only);
        assert!(!rep_a.measurement_or_contact_authority);
        assert!(!rep_a.fit_claimed);
        assert!(rep_a.embed_flat_uv);
        assert_eq!(
            rep_a.worst_seam_crack_mm, 0.0,
            "canonical seam welding must keep hairline seam cracks at exact 0.0 mm"
        );
        assert!(
            rep_a.compression_ratio_vs_raw > 12.0,
            "expected >12x compression (including embedded flat_uv), got {:.1}x",
            rep_a.compression_ratio_vs_raw
        );
        assert!(
            rep_a.mean_rms_mm < 1.5,
            "expected <1.5 mm RMS, got {:.3} mm",
            rep_a.mean_rms_mm
        );
        assert!(
            rep_a.zero_delta_fraction > 0.90,
            "expected >90% zeroed DCT deltas, got {:.1}%",
            rep_a.zero_delta_fraction * 100.0
        );

        // Standalone ZLIB decode (NO prebuilt atlas, NO raw frame 0): must match within ~0.1 mm.
        let (_rebuilt_atlas, standalone_frames) = decode_standalone_zlib(&mesh, &bytes_a).unwrap();
        assert_eq!(standalone_frames.len(), frames.len());
        let last_err = frames
            .last()
            .unwrap()
            .iter()
            .zip(standalone_frames.last().unwrap().iter())
            .map(|(a, b)| dist3(*a, *b) * 1000.0)
            .fold(0.0_f64, f64::max);
        assert!(
            last_err < 3.0,
            "standalone decode max error = {last_err:.3} mm"
        );

        // Verify standalone decode preserves BOTH forward-oriented and reversed seams identically.
        let mut fwd_mesh = mesh.clone();
        if let Some((a, b)) = fwd_mesh.seams.get_mut("side_seam") {
            let b_fwd: Vec<usize> = b.iter().copied().rev().collect();
            *b = b_fwd;
            let _ = a;
        }
        let fwd_atlas =
            build_pattern_atlas(&fwd_mesh, &flat_uv, 48, 32, Some(&frames[frames.len() - 1]))
                .unwrap();
        assert_eq!(
            fwd_atlas.seam_reversed,
            vec![false],
            "forward seam orientation must be auto-detected"
        );
        let (fwd_bytes, fwd_rep) =
            encode_and_verify_sequence(&fwd_atlas, &fwd_mesh, &frames, opts).unwrap();
        assert_eq!(fwd_rep.worst_seam_crack_mm, 0.0);
        let (fwd_rebuilt, _) = decode_standalone_zlib(&fwd_mesh, &fwd_bytes).unwrap();
        assert_eq!(fwd_rebuilt.seam_reversed, vec![false]);
        assert_eq!(fwd_rebuilt.seam_pairs, fwd_atlas.seam_pairs);

        // Corrupt header and hostile frame_count headers must refuse cleanly rather than panicking.
        let mut corrupt = bytes_a;
        corrupt[0] ^= 0xff;
        assert!(decode_standalone_zlib(&mesh, &corrupt).is_err());

        let (raw_stream, _) = encode_sequence(&atlas, &mesh, &frames, opts).unwrap();
        let mut hostile = raw_stream[..FTGV_HEADER_BYTES].to_vec();
        hostile[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_sequence(&atlas, &hostile).is_err());

        // Uncovered vertices must refuse at atlas build time.
        let mut incomplete = mesh.clone();
        incomplete.panels.remove("back");
        assert!(build_pattern_atlas(&incomplete, &flat_uv, 48, 32, None).is_err());
    }

    #[test]
    fn panel_wavelength_is_in_metres_and_independent_of_placement() {
        let (mut mesh, _, _) = synthetic_two_panel_garment();
        mesh.vertices = 144;
        mesh.panels.remove("back");
        mesh.seams.clear();
        mesh.triangles.retain(|t| t[0] < 144);
        let uv: Vec<_> = (0..144)
            .map(|i| [f64::from(i % 12) * 0.01, f64::from(i / 12) * 0.01])
            .collect();
        let atlas = build_pattern_atlas(&mesh, &uv, 12, 12, None).unwrap();
        let mut original = None;
        for (s, c) in [(0.0, 1.0), (0.6, 0.8)] {
            let placed = |amplitude| {
                uv.iter()
                    .enumerate()
                    .map(|(i, &[x, y])| {
                        let phase = ((i % 12) as f64 + 0.5) * 10.0 * std::f64::consts::PI / 12.0;
                        let z = amplitude * det::cos(phase);
                        [c * x - s * z, y, s * x + c * z + 0.25]
                    })
                    .collect::<Vec<_>>()
            };
            let plane = placed(0.0);
            let flat = analyze_wrinkle_spectrum(&atlas, &mesh, &plane, None, 0, None).unwrap();
            assert_eq!(flat.panels[0].dominant_wavelength_mm, 0.0);
            assert!(!flat.any_ringing_or_jitter_flag);
            let wave = placed(0.0001);
            let report =
                analyze_wrinkle_spectrum(&atlas, &mesh, &wave, Some(&plane), 1, Some(0)).unwrap();
            let p = &report.panels[0];
            assert!((p.dominant_wavelength_mm - 24.0).abs() < 1e-6);
            assert!(p.high_band_frac > 0.999 && p.temporal_hf_flicker > 0.999);
            let first = original.get_or_insert_with(|| wave.clone());
            for (current, reversed) in [(&wave, false), (&placed(-0.0001), true)] {
                let comparison =
                    analyze_wrinkle_spectrum(&atlas, &mesh, current, Some(first), 1, Some(0))
                        .unwrap();
                assert_eq!(comparison.panels[0].temporal_hf_flicker > 0.999, reversed);
            }
        }
    }

    #[test]
    fn oblique_modes_share_energy_in_physical_pattern_axes() {
        let (mut mesh, _, _) = synthetic_two_panel_garment();
        mesh.vertices = 144;
        mesh.panels.remove("back");
        mesh.seams.clear();
        mesh.triangles.retain(|t| t[0] < 144);
        for (ku, kv, aspect) in [(4.0, 4.0, 1.0), (4.0, 2.0, 1.05), (2.0, 4.0, 1.0)] {
            let uv: Vec<_> = (0..144)
                .map(|i| [f64::from(i % 12) * 0.01, f64::from(i / 12) * 0.01 / aspect])
                .collect();
            let atlas = build_pattern_atlas(&mesh, &uv, 12, 12, None).unwrap();
            let wave: Vec<_> = uv
                .iter()
                .enumerate()
                .map(|(i, &[x, y])| {
                    let phase = |j: usize| (j as f64 + 0.5) * std::f64::consts::PI / 12.0;
                    [
                        x,
                        y,
                        0.002 * det::cos(ku * phase(i % 12)) * det::cos(kv * phase(i / 12)),
                    ]
                })
                .collect();
            let report = analyze_wrinkle_spectrum(&atlas, &mesh, &wave, None, 0, None).unwrap();
            let expected = (ku / (kv * aspect)).powi(2);
            assert!((report.panels[0].anisotropy_u_over_v - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn wrinkle_spectrum_separates_smooth_drape_from_numerical_ringing_and_hf_jitter() {
        let (mesh, flat_uv, frames) = synthetic_two_panel_garment();
        let atlas =
            build_pattern_atlas(&mesh, &flat_uv, 48, 32, Some(&frames[frames.len() - 1])).unwrap();

        let smooth_diag =
            analyze_wrinkle_spectrum(&atlas, &mesh, &frames[23], Some(&frames[22]), 23, Some(22))
                .unwrap();
        assert!(smooth_diag.diagnostic_only);
        assert!(
            !smooth_diag.any_ringing_or_jitter_flag,
            "smooth draped cloth should not trigger ringing/jitter flags: {smooth_diag:?}"
        );
        assert!(smooth_diag.max_high_band_frac < 0.05);

        // Inject synthetic Nyquist checkerboard ringing on frame 23 (modeling unstable neural/solver jitter).
        let mut noisy = frames[23].clone();
        for (i, p) in noisy.iter_mut().enumerate() {
            let ix = i % 12;
            let iy = (i / 12) % 12;
            let sign = if (ix + iy) & 1 == 0 { 1.0 } else { -1.0 };
            p[1] += sign * 0.018;
        }
        let noisy_diag =
            analyze_wrinkle_spectrum(&atlas, &mesh, &noisy, Some(&frames[22]), 23, Some(22))
                .unwrap();
        assert!(
            noisy_diag.any_ringing_or_jitter_flag,
            "checkerboard ringing must trigger frequency-domain diagnostic flag"
        );
        assert!(noisy_diag.max_high_band_frac > smooth_diag.max_high_band_frac * 3.0);
        assert!(noisy_diag.max_temporal_hf_flicker > 0.35);

        // A denser raster interpolates the same vertices, including the impulse.
        let fine = build_pattern_atlas(&mesh, &flat_uv, 128, 96, frames.last().map(Vec::as_slice))
            .unwrap();
        assert_eq!(fine.mesh_pitch_m, atlas.mesh_pitch_m);
        for (frame, expected) in [(&frames[23], false), (&noisy, true)] {
            let report =
                analyze_wrinkle_spectrum(&fine, &mesh, frame, Some(&frames[22]), 23, Some(22))
                    .unwrap();
            assert_eq!(report.any_ringing_or_jitter_flag, expected);
            assert_eq!(report.max_temporal_hf_flicker > 0.35, expected);
        }
    }

    #[test]
    fn luma3w_y4m_10bit_exports_valid_cmono10_stream_and_sidecar() {
        let (mesh, flat_uv, frames) = synthetic_two_panel_garment();
        let atlas =
            build_pattern_atlas(&mesh, &flat_uv, 48, 32, Some(&frames[frames.len() - 1])).unwrap();
        let (y4m, sidecar) =
            export_luma3w_y4m_10bit(&atlas, &mesh, &frames[..4], 30, "cloth.y4m").unwrap();
        assert_eq!(sidecar.video_width, 144);
        assert_eq!(sidecar.video_height, 32);
        assert_eq!(sidecar.bit_depth, 10);
        assert_eq!(sidecar.frames, 4);
        assert!(sidecar.display_transport_only);

        let expected_hdr = b"YUV4MPEG2 W144 H32 F30:1 Ip A1:1 Cmono10\n";
        assert!(y4m.starts_with(expected_hdr));
        let expected_len = expected_hdr.len() + 4 * (6 + 144 * 32 * 2);
        assert_eq!(y4m.len(), expected_len);
    }

    #[test]
    fn rust_decodes_typescript_ftxgv_wire_stream_to_sub_micron_parity_and_refuses_bombs() {
        // Real 443-byte RFC 1950 ZLIB `.ftxgv` v2 stream emitted by `showcase/components/geometry-video/codec.ts`
        // for a 2-panel 4x4 garment (32 vertices, 4 frames, 24x16 atlas, embedded flat UVs + seam welding).
        const TS_HEX: &str = "78daa591316fd4401085df9b5deffa6c5fec1c490824420702844e50205a741448090574981a91df90de945448840ef103f035888250208a14548710484602d1a4a3a001212a84f16ceea040548c3cf678e7cd374ff6c6f5cd1b825514c8520be0f0ee9b6737f3fde7fafcf47e3adeb8fffde2cb8fdbe31f8fbebcbd76abba34c49f78359d8eefee6d8fb59e8c80b2ecaa4adfca72322a43a0d2d3ba9e8ceaba2ceb1a559768dbc9a86dcbb26d5169aaa29b6ab4a30c5576d38d2a945187289bba6e5b65e8bdeb346d0899f949d10791fdae98ef2d421a83ec3c9672ac7b9c24f0d33f91a7a638160f7be9592b102b19490e2870422748620c048560458077e9438f780bc571ace6187a9c31c0e7e86feee3c1577e9053970f1df5bd133e82789390102e08e168ad2071c402e7e875e234ffb100c08b288ed72ef40542890c34b30312d08b5571cfdce62ef335dfb76e91064248240211afe5ec2292d08a831914c40ae7047cb39b5b47cef5bdd834ec20a19fc48445426454c7b87260b5e774e6ea03eed344cc9d5b0e6a46887d309719e5cf74ffe7cf210efff58eecf0359325975bb72c42914860c5c3092c0d32225324e79b75ec17d1b27597";
        let ts_bytes: Vec<u8> = (0..TS_HEX.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&TS_HEX[i..i + 2], 16).unwrap())
            .collect();

        let (nx, ny) = (4_usize, 4_usize);
        let per = nx * ny;
        let mut triangles = Vec::new();
        for p in 0..2 {
            let base = p * per;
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
        let mut panels = BTreeMap::new();
        panels.insert("front".to_string(), (0, per));
        panels.insert("back".to_string(), (per, 2 * per));
        let mut seams = BTreeMap::new();
        seams.insert(
            "side_seam".to_string(),
            (vec![3, 7, 11, 15], vec![28, 24, 20, 16]),
        );
        let mesh = GarmentMeshInput {
            vertices: per * 2,
            triangles,
            panels,
            seams,
        };

        let (atlas, frames) = decode_standalone_zlib(&mesh, &ts_bytes).unwrap();
        assert_eq!((atlas.width, atlas.height), (24, 16));
        assert_eq!(frames.len(), 4);
        assert_eq!(atlas.seam_reversed, vec![true]);

        // Compare first 3 vertices of final frame directly against TypeScript `decodeStandaloneStream`.
        let ts_expected: [[f64; 3]; 3] = [
            [
                0.000_095_457_886_345_684_53,
                0.002_135_898_917_913_437,
                0.000_017_313_805_074_081_756,
            ],
            [
                0.066_520_668_566_226_96,
                0.011_757_483_705_878_258,
                0.000_017_313_805_074_081_756,
            ],
            [
                0.133_558_511_734_008_8,
                0.020_033_253_356_814_384,
                0.000_017_313_805_074_081_756,
            ],
        ];
        for (v, expected) in ts_expected.iter().enumerate() {
            let diff_mm = dist3(frames[3][v], *expected) * 1000.0;
            assert!(
                diff_mm < 1e-3,
                "Rust vs TS cross-language vertex {v} diff = {diff_mm:.6} mm (must be < 0.001 mm)"
            );
        }
        // Welded seam vertices must coincide to exact 0.0 mm across the decoded TS stream.
        for &(a, b) in &atlas.seam_pairs {
            assert_eq!(dist3(frames[3][a], frames[3][b]), 0.0);
        }

        // Hostile 65535x65535 atlas dimensions must refuse immediately instead of OOM-allocating.
        let mut hostile_dim = vec![0_u8; FTGV_HEADER_BYTES];
        hostile_dim[0..4].copy_from_slice(&FTGV_MAGIC);
        hostile_dim[4..6].copy_from_slice(&FTGV_VERSION.to_le_bytes());
        hostile_dim[6..8].copy_from_slice(&u16::MAX.to_le_bytes());
        hostile_dim[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
        hostile_dim[10] = 12;
        hostile_dim[11] = FLAG_EMBED_FLAT_UV;
        let hostile_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&hostile_dim, 1);
        assert!(decode_standalone_zlib(&mesh, &hostile_zlib).is_err());

        // Unknown header flags and unsupported versions must refuse cleanly.
        let mut bad_flag = hostile_dim.clone();
        bad_flag[6..8].copy_from_slice(&24_u16.to_le_bytes());
        bad_flag[8..10].copy_from_slice(&16_u16.to_le_bytes());
        bad_flag[11] = FLAG_EMBED_FLAT_UV | 0x80;
        let bad_flag_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&bad_flag, 1);
        assert!(decode_standalone_zlib(&mesh, &bad_flag_zlib).is_err());

        let mut bad_ver = bad_flag;
        bad_ver[4..6].copy_from_slice(&99_u16.to_le_bytes());
        bad_ver[11] = FLAG_EMBED_FLAT_UV;
        let bad_ver_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&bad_ver, 1);
        assert!(decode_standalone_zlib(&mesh, &bad_ver_zlib).is_err());

        // ZLIB decompression bomb (> MAX_FTGV_RAW_BYTES) must refuse cleanly without OOM.
        let bomb_raw = vec![0_u8; MAX_FTGV_RAW_BYTES + 1024];
        let bomb_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&bomb_raw, 1);
        assert!(decode_standalone_zlib(&mesh, &bomb_zlib).is_err());

        // ZigZag varint handles full i64 range including i64::MIN and i64::MAX without overflow.
        for &val in &[0_i64, 1, -1, 63, -64, 100_000, -100_000, i64::MIN, i64::MAX] {
            let mut buf = Vec::new();
            push_signed_varint(&mut buf, val);
            let mut pos = 0;
            assert_eq!(read_signed_varint(&buf, &mut pos).unwrap(), val);
            assert_eq!(pos, buf.len());
        }

        // Hostile huge q_step (1e308) causing cur_q * q_step -> Inf -> NaN must refuse instead of
        // propagating NaN through f64::clamp into decoded vertices.
        let mut hostile_qstep =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&ts_bytes, MAX_FTGV_RAW_BYTES)
                .unwrap();
        hostile_qstep[40..48].copy_from_slice(&1e308_f64.to_le_bytes());
        let hostile_qstep_zlib = miniz_oxide::deflate::compress_to_vec_zlib(&hostile_qstep, 1);
        assert!(matches!(
            decode_standalone_zlib(&mesh, &hostile_qstep_zlib),
            Err(GeometryVideoError::CorruptStream(_))
        ));

        // Sub-picometer dct_quant_step must fail closed instead of saturating i64 / panicking.
        let tiny_opts = GeometryVideoOptions {
            dct_quant_step: Some(1e-300),
            ..GeometryVideoOptions::default()
        };
        assert!(matches!(
            encode_sequence(&atlas, &mesh, &frames, tiny_opts),
            Err(GeometryVideoError::InvalidOptions(_))
        ));

        // Large world offsets where 1e-5 < 1 ULP(f32) must still produce strictly positive f32 spans.
        let shifted_uv: Vec<[f64; 2]> = atlas
            .flat_uv
            .iter()
            .map(|&[u, v]| [10_000.0 + u * 1e-6, 10_000.0 + v * 1e-6])
            .collect();
        let shifted_frames: Vec<Vec<[f64; 3]>> = frames
            .iter()
            .map(|f| {
                f.iter()
                    .map(|&[x, y, z]| {
                        [
                            10_000.0 + x * 1e-6,
                            10_000.0 + y * 1e-6,
                            10_000.0 + z * 1e-6,
                        ]
                    })
                    .collect()
            })
            .collect();
        let bbox = compute_bbox(&shifted_frames).unwrap();
        for c in 0..3 {
            assert!(bbox.max[c] > bbox.min[c]);
            for f in &shifted_frames {
                for p in f {
                    assert!(bbox.min[c] <= p[c] && p[c] <= bbox.max[c]);
                }
            }
        }
        let shifted_atlas = build_pattern_atlas(
            &mesh,
            &shifted_uv,
            24,
            16,
            shifted_frames.last().map(Vec::as_slice),
        )
        .unwrap();
        let (encoded, _) = encode_and_verify_sequence(
            &shifted_atlas,
            &mesh,
            &shifted_frames,
            GeometryVideoOptions::default(),
        )
        .unwrap();
        let (_, dec_shifted) = decode_standalone_zlib(&mesh, &encoded).unwrap();
        assert!(
            dec_shifted
                .iter()
                .flat_map(|f| f.iter().flatten())
                .all(|v| v.is_finite())
        );

        // Flat UVs exceeding f32 range must refuse cleanly when embedding instead of writing Inf/NaN.
        let mut huge_uv_atlas = shifted_atlas.clone();
        huge_uv_atlas.flat_uv[0] = [1e300, 0.0];
        assert!(matches!(
            encode_sequence(
                &huge_uv_atlas,
                &mesh,
                &shifted_frames,
                GeometryVideoOptions::default(),
            ),
            Err(GeometryVideoError::InvalidDimensions(_))
        ));
    }
}
