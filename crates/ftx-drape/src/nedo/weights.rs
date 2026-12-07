//! Pure-Rust binary weight containers (`.ftxnedo` / `FTXNEDO1` and upstream `NEDW` v1)
//! with fail-closed SHA-256, schema, parameter-count, and finiteness validation.
//!
//! No Python, PyTorch, or FFI is used at runtime. External checkpoints are converted offline
//! via `tools/nedo/convert_nedo.py` and verified against `tools/nedo/PIN.md`.

use std::fs;
use std::io::Read;
use std::path::Path;

use ftx_core::receipt::sha256_hex;
use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::packed_gemm::PackedLinear;

/// Magic prefix of FrankenTextiles's versioned NeDO weight container (`.ftxnedo`).
pub const MAGIC_FTXNEDO1: &[u8; 8] = b"FTXNEDO1";
/// Magic prefix of the upstream NeDO web-demo weight container (`NEDW` v1).
pub const MAGIC_NEDW: &[u8; 4] = b"NEDW";
/// Maximum allowed JSON header size in `.ftxnedo` (64 KiB, fail-closed).
pub const MAX_HEADER_BYTES: usize = 65_536;
/// Maximum allowed weight file size read from disk by [`NedoWeights::from_file`] (32 MiB, fail-closed).
pub const MAX_WEIGHTS_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Expected input feature width for `learned_optimizer_v1` (3 current grad + 3 last grad + 3 last update).
pub const INPUT_DIM: usize = 9;
/// Minimum admitted hidden width.
pub const MIN_WIDTH: usize = 4;
/// Maximum admitted hidden width.
pub const MAX_WIDTH: usize = 512;
/// Minimum admitted graph-block depth.
pub const MIN_DEPTH: usize = 1;
/// Maximum admitted graph-block depth.
pub const MAX_DEPTH: usize = 8;

/// Provenance metadata carried by a `.ftxnedo` weight header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NedoUpstreamProvenance {
    /// Upstream repository URL.
    pub repo: String,
    /// Upstream commit SHA or tag (or `"synthetic"` / `"unpinned"`).
    pub commit: String,
    /// Upstream checkpoint path or identifier.
    pub checkpoint: String,
    /// Lowercase hex SHA-256 of the upstream checkpoint bytes.
    pub checkpoint_sha256: String,
    /// License identifier (e.g. `"Apache-2.0"`).
    pub license: String,
}

/// Payload compression mode in `.ftxnedo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NedoCompression {
    /// Raw uncompressed IEEE-754 little-endian `f32` bytes.
    None,
    /// RFC 1951 raw DEFLATE stream (inflated via `miniz_oxide`).
    Deflate,
}

/// Self-describing header of a `.ftxnedo` binary file (`FTXNEDO1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NedoWeightHeader {
    /// Container schema version (must be `1`).
    pub format_version: u32,
    /// Network architecture tag (must be `"learned_optimizer_v1"`).
    pub architecture: String,
    /// Hidden channel width `W` (96 for `2026-12-05.pt`).
    pub width: usize,
    /// Number of `MeanGraphBlock` layers `D` (1 for `2026-12-05.pt`).
    pub depth: usize,
    /// Input feature dimension (must be `9`).
    pub input_dim: usize,
    /// Initial multiplicative step scale `s_0` (`1e-4` for `2026-12-05.pt`).
    pub initial_scale: f64,
    /// `LayerNorm` variance epsilon (`1e-5` for PyTorch default).
    pub layer_norm_eps: f64,
    /// Payload compression algorithm.
    pub compression: NedoCompression,
    /// Total scalar `f32` parameter count (`113_574` for `W=96, D=1`).
    pub param_count: usize,
    /// Lowercase hex SHA-256 of the uncompressed little-endian `f32` payload bytes.
    pub payload_sha256: String,
    /// Upstream provenance metadata.
    pub upstream: NedoUpstreamProvenance,
}

/// Pre-packed linear layers and norm parameters for one `MeanGraphBlock`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PackedGraphBlock {
    pub norm1_w: Vec<f32>,
    pub norm1_b: Vec<f32>,
    pub proj: PackedLinear,
    /// `mlp.0` with `norm2.weight` & `norm2.bias` pre-folded in `f64` (`fused.py` technique).
    pub mlp0_folded: PackedLinear,
    pub mlp2: PackedLinear,
}

/// Validated, immutable `LearnedOptimizer` weights pre-packed into `k`-major `NR=8` register tiles
/// with `LayerNorm` affine parameters folded into downstream linear layers for fast, zero-allocation
/// deterministic CPU/WASM inference.
#[derive(Clone, Debug, PartialEq)]
pub struct NedoWeights {
    header: NedoWeightHeader,
    params: Vec<f32>,
    pub(crate) enc0: PackedLinear,
    pub(crate) enc2: PackedLinear,
    pub(crate) blocks: Vec<PackedGraphBlock>,
    /// `direction_head.0` with `output_norm` pre-folded in `f64`.
    pub(crate) dir0_folded: PackedLinear,
    pub(crate) dir2: PackedLinear,
    /// `scale_head.0` with `output_norm` pre-folded in `f64`.
    pub(crate) scale0_folded: PackedLinear,
    pub(crate) scale2: PackedLinear,
}

/// Exact parameter count of `LearnedOptimizer(width, depth, input_dim=9)`.
#[must_use]
pub const fn expected_param_count(width: usize, depth: usize) -> usize {
    let enc = width * INPUT_DIM + width + width * width + width;
    let block = width
        + width
        + width * width
        + width
        + width
        + width
        + (4 * width) * width
        + (4 * width)
        + width * (4 * width)
        + width;
    let out_norm = width + width;
    let head = width * width + width + 3 * width + 3;
    enc + depth * block + out_norm + 2 * head
}

impl NedoWeightHeader {
    /// Validates every architectural, numerical, and digest field of the header.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] or [`RefusalCode::OutOfRange`] on malformed fields.
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.format_version != 1 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "unsupported .ftxnedo format_version {} (expected 1)",
                    self.format_version
                ),
            ));
        }
        if self.architecture != "learned_optimizer_v1" {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "unsupported NeDO architecture {:?} (expected \"learned_optimizer_v1\")",
                    self.architecture
                ),
            ));
        }
        if self.input_dim != INPUT_DIM {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "unsupported NeDO input_dim {} (expected {INPUT_DIM})",
                    self.input_dim
                ),
            ));
        }
        if !(MIN_WIDTH..=MAX_WIDTH).contains(&self.width) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "NeDO width {} must lie in {MIN_WIDTH}..={MAX_WIDTH}",
                    self.width
                ),
            ));
        }
        if !(MIN_DEPTH..=MAX_DEPTH).contains(&self.depth) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "NeDO depth {} must lie in {MIN_DEPTH}..={MAX_DEPTH}",
                    self.depth
                ),
            ));
        }
        if !self.initial_scale.is_finite() || self.initial_scale <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "NeDO initial_scale {} must be finite and positive",
                    self.initial_scale
                ),
            ));
        }
        if !self.layer_norm_eps.is_finite() || self.layer_norm_eps <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "NeDO layer_norm_eps {} must be finite and positive",
                    self.layer_norm_eps
                ),
            ));
        }
        let expected = expected_param_count(self.width, self.depth);
        if self.param_count != expected {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "NeDO param_count {} does not match width={} depth={} (expected {expected})",
                    self.param_count, self.width, self.depth
                ),
            ));
        }
        if self.payload_sha256.len() != 64
            || !self
                .payload_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "NeDO payload_sha256 must be a 64-character lowercase hex digest",
            ));
        }
        Ok(())
    }
}

impl NedoWeights {
    /// Builds validated weights directly from raw `f32` parameters and architecture metadata
    /// (used by tests, oracle fixtures, and after parsing binary containers).
    ///
    /// # Errors
    /// Returns a [`Refusal`] if architecture parameters, parameter length, or finiteness checks fail.
    pub fn from_raw_params(
        width: usize,
        depth: usize,
        initial_scale: f64,
        layer_norm_eps: f64,
        params: Vec<f32>,
        upstream: NedoUpstreamProvenance,
    ) -> Result<Self, Refusal> {
        let expected = expected_param_count(width, depth);
        if params.len() != expected {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "NeDO raw parameter length {} does not match width={width} depth={depth} (expected {expected})",
                    params.len()
                ),
            ));
        }
        let mut raw_bytes = Vec::with_capacity(params.len() * 4);
        for (idx, &v) in params.iter().enumerate() {
            if !v.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("NeDO weight parameter {idx} is non-finite ({v})"),
                ));
            }
            raw_bytes.extend_from_slice(&v.to_le_bytes());
        }
        let payload_sha256 = sha256_hex(&raw_bytes);
        let header = NedoWeightHeader {
            format_version: 1,
            architecture: "learned_optimizer_v1".to_owned(),
            width,
            depth,
            input_dim: INPUT_DIM,
            initial_scale,
            layer_norm_eps,
            compression: NedoCompression::None,
            param_count: expected,
            payload_sha256,
            upstream,
        };
        Self::from_validated(header, params)
    }

    /// Loads and verifies a `.ftxnedo` (`FTXNEDO1`) weight file from bytes.
    ///
    /// # Errors
    /// Fails closed on bad magic, malformed JSON header, decompression overflow/error,
    /// wrong byte length, SHA-256 mismatch, or any non-finite parameter.
    pub fn from_ftxnedo_bytes(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() < 16 || &bytes[..8] != MAGIC_FTXNEDO1 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "not a valid .ftxnedo binary (missing FTXNEDO1 magic header)",
            ));
        }
        let hdr_len_u64 =
            u64::from_le_bytes(bytes[8..16].try_into().map_err(|_| {
                Refusal::new(RefusalCode::InvalidDocument, "truncated header length")
            })?);
        let hdr_len = usize::try_from(hdr_len_u64).map_err(|_| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                "header length overflows usize",
            )
        })?;
        if hdr_len == 0 || hdr_len > MAX_HEADER_BYTES {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("NeDO header length {hdr_len} exceeds 1..={MAX_HEADER_BYTES} bytes"),
            ));
        }
        let body_start = 16usize
            .checked_add(hdr_len)
            .ok_or_else(|| Refusal::new(RefusalCode::InvalidDocument, "header offset overflow"))?;
        if bytes.len() < body_start {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "truncated .ftxnedo header",
            ));
        }
        let header: NedoWeightHeader =
            serde_json::from_slice(&bytes[16..body_start]).map_err(|e| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("invalid .ftxnedo JSON header: {e}"),
                )
            })?;
        header.validate()?;

        let expected_bytes = header.param_count.checked_mul(4).ok_or_else(|| {
            Refusal::new(RefusalCode::OutOfRange, "NeDO payload byte count overflow")
        })?;
        let compressed = &bytes[body_start..];
        let raw_payload: Vec<u8> = match header.compression {
            NedoCompression::None => {
                if compressed.len() != expected_bytes {
                    return Err(Refusal::new(
                        RefusalCode::InvalidDocument,
                        format!(
                            "NeDO raw payload has {} bytes (expected {expected_bytes})",
                            compressed.len()
                        ),
                    ));
                }
                compressed.to_vec()
            }
            NedoCompression::Deflate => {
                let dec =
                    miniz_oxide::inflate::decompress_to_vec_with_limit(compressed, expected_bytes)
                        .map_err(|e| {
                            Refusal::new(
                                RefusalCode::InvalidDocument,
                                format!("failed to inflate .ftxnedo payload: {e:?}"),
                            )
                        })?;
                if dec.len() != expected_bytes {
                    return Err(Refusal::new(
                        RefusalCode::InvalidDocument,
                        format!(
                            "inflated .ftxnedo payload has {} bytes (expected {expected_bytes})",
                            dec.len()
                        ),
                    ));
                }
                dec
            }
        };

        let actual_sha = sha256_hex(&raw_payload);
        if actual_sha != header.payload_sha256 {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "NeDO payload SHA-256 mismatch: computed {actual_sha}, header declared {}",
                    header.payload_sha256
                ),
            ));
        }

        let params = decode_finite_f32_le(&raw_payload)?;
        Self::from_validated(header, params)
    }

    /// Loads and verifies an upstream NeDO web-demo binary (`NEDW` v1, either uncompressed or
    /// RFC 1952 gzipped).
    ///
    /// # Errors
    /// Fails closed on invalid gzip header/CRC32/length, bad `NEDW` magic/version/layout, or
    /// non-finite parameters.
    pub fn from_nedw_bytes(bytes: &[u8]) -> Result<Self, Refusal> {
        let source_sha = sha256_hex(bytes);
        let max_nedw_bytes = 20 + expected_param_count(96, 1) * 4;
        let decoded_owned;
        let dec = if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
            decoded_owned = gunzip_rfc1952(bytes, max_nedw_bytes)?;
            decoded_owned.as_slice()
        } else {
            bytes
        };
        if dec.len() < 20 || &dec[..4] != MAGIC_NEDW {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "not a valid NEDW binary (missing NEDW magic header)",
            ));
        }
        let version =
            u32::from_le_bytes(dec[4..8].try_into().map_err(|_| {
                Refusal::new(RefusalCode::InvalidDocument, "truncated NEDW version")
            })?);
        let nparams = u32::from_le_bytes(dec[8..12].try_into().map_err(|_| {
            Refusal::new(RefusalCode::InvalidDocument, "truncated NEDW param count")
        })?) as usize;
        let depth_f = f32::from_le_bytes(
            dec[12..16]
                .try_into()
                .map_err(|_| Refusal::new(RefusalCode::InvalidDocument, "truncated NEDW depth"))?,
        );
        let initial_scale = f64::from(f32::from_le_bytes(dec[16..20].try_into().map_err(
            |_| Refusal::new(RefusalCode::InvalidDocument, "truncated NEDW initial_scale"),
        )?));
        if version != 1 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unsupported NEDW version {version} (expected 1)"),
            ));
        }
        let width = 96usize;
        let depth = 1usize;
        if !depth_f.is_finite() || (depth_f - 1.0).abs() > 1e-6 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unsupported NEDW depth {depth_f} (expected 1.0)"),
            ));
        }
        let expected = expected_param_count(width, depth);
        if nparams != expected {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("unsupported NEDW param count {nparams} (expected {expected})"),
            ));
        }
        let raw_payload = &dec[20..];
        if raw_payload.len() != expected * 4 {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "NEDW payload has {} bytes (expected {})",
                    raw_payload.len(),
                    expected * 4
                ),
            ));
        }
        let params = decode_finite_f32_le(raw_payload)?;
        let header = NedoWeightHeader {
            format_version: 1,
            architecture: "learned_optimizer_v1".to_owned(),
            width,
            depth,
            input_dim: INPUT_DIM,
            initial_scale,
            layer_norm_eps: 1e-5,
            compression: NedoCompression::None,
            param_count: expected,
            payload_sha256: sha256_hex(raw_payload),
            upstream: NedoUpstreamProvenance {
                repo: "https://github.com/zhojyu/nedo".to_owned(),
                commit: "nedw-v1".to_owned(),
                checkpoint: "nedw".to_owned(),
                checkpoint_sha256: source_sha,
                license: "Apache-2.0".to_owned(),
            },
        };
        Self::from_validated(header, params)
    }

    /// Auto-detects and loads `.ftxnedo` (`FTXNEDO1`), raw `NEDW`, or gzipped `NEDW` bytes.
    ///
    /// # Errors
    /// Fails closed if the bytes match neither supported format or fail any integrity check.
    pub fn from_auto_bytes(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() >= 8 && &bytes[..8] == MAGIC_FTXNEDO1 {
            Self::from_ftxnedo_bytes(bytes)
        } else if (bytes.len() >= 4 && &bytes[..4] == MAGIC_NEDW)
            || (bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b)
        {
            Self::from_nedw_bytes(bytes)
        } else {
            Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "unrecognized NeDO weights format (expected FTXNEDO1 .ftxnedo or NEDW v1 binary)",
            )
            .repair("Convert a pinned PyTorch checkpoint via `python3 tools/nedo/convert_nedo.py <in.pt> <out.ftxnedo>`."))
        }
    }

    /// Reads and validates a `.ftxnedo` or `NEDW` weights file from disk.
    ///
    /// Enforces a regular-file check (refusing directories, FIFOs, and special device files) and
    /// caps reads at [`MAX_WEIGHTS_FILE_BYTES`] to prevent unbounded allocations.
    ///
    /// # Errors
    /// [`RefusalCode::Io`] if the file cannot be read; [`RefusalCode::InvalidDocument`] on
    /// non-regular paths; [`RefusalCode::BudgetExceeded`] if oversized; format/integrity errors as
    /// in [`Self::from_auto_bytes`].
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, Refusal> {
        let p = path.as_ref();
        let file = fs::File::open(p).map_err(|e| {
            Refusal::new(
                RefusalCode::Io,
                format!("cannot open NeDO weights file {}: {e}", p.display()),
            )
            .repair("Pass `--nedo-weights <path>` or set `FTX_NEDO_WEIGHTS` to a converted `.ftxnedo` file (see tools/nedo/PIN.md).")
        })?;
        let meta = file.metadata().map_err(|e| {
            Refusal::new(
                RefusalCode::Io,
                format!("cannot stat NeDO weights file {}: {e}", p.display()),
            )
        })?;
        if !meta.is_file() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!("NeDO weights path {} is not a regular file", p.display()),
            ));
        }
        if meta.len() > MAX_WEIGHTS_FILE_BYTES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "NeDO weights file {} ({} bytes) exceeds {MAX_WEIGHTS_FILE_BYTES}-byte limit",
                    p.display(),
                    meta.len()
                ),
            ));
        }
        let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
        file.take(MAX_WEIGHTS_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| {
                Refusal::new(
                    RefusalCode::Io,
                    format!("cannot read NeDO weights file {}: {e}", p.display()),
                )
            })?;
        if bytes.len() as u64 > MAX_WEIGHTS_FILE_BYTES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!(
                    "NeDO weights file {} exceeds {MAX_WEIGHTS_FILE_BYTES}-byte limit",
                    p.display()
                ),
            ));
        }
        Self::from_auto_bytes(&bytes)
    }

    /// Serializes these weights into canonical `.ftxnedo` (`FTXNEDO1`) bytes.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] if header serialization fails.
    pub fn to_ftxnedo_bytes(&self, compress: bool) -> Result<Vec<u8>, Refusal> {
        let mut raw = Vec::with_capacity(self.params.len() * 4);
        for &v in &self.params {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let mut header = self.header.clone();
        header.compression = if compress {
            NedoCompression::Deflate
        } else {
            NedoCompression::None
        };
        header.payload_sha256 = sha256_hex(&raw);
        let header_bytes = serde_json::to_vec(&header).map_err(|e| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("failed to serialize NeDO weight header: {e}"),
            )
        })?;
        if header_bytes.len() > MAX_HEADER_BYTES {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "NeDO weight header exceeds 64 KiB limit",
            ));
        }
        let body = if compress {
            miniz_oxide::deflate::compress_to_vec(&raw, 6)
        } else {
            raw
        };
        let mut out = Vec::with_capacity(16 + header_bytes.len() + body.len());
        out.extend_from_slice(MAGIC_FTXNEDO1);
        out.extend_from_slice(&(header_bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&header_bytes);
        out.extend_from_slice(&body);
        Ok(out)
    }

    fn from_validated(header: NedoWeightHeader, params: Vec<f32>) -> Result<Self, Refusal> {
        header.validate()?;
        let w = header.width;
        let d = header.depth;
        let mut off = 0usize;
        let mut take = |len: usize| -> &[f32] {
            let start = off;
            off += len;
            &params[start..off]
        };
        let enc0_w = take(w * INPUT_DIM);
        let enc0_b = take(w);
        let enc2_w = take(w * w);
        let enc2_b = take(w);
        let enc0 = PackedLinear::pack(enc0_w, enc0_b, w, INPUT_DIM);
        let enc2 = PackedLinear::pack(enc2_w, enc2_b, w, w);

        let mut blocks = Vec::with_capacity(d);
        for _ in 0..d {
            let norm1_w = take(w).to_vec();
            let norm1_b = take(w).to_vec();
            let proj_w = take(w * w);
            let proj_b = take(w);
            let norm2_w = take(w);
            let norm2_b = take(w);
            let mlp0_w = take(4 * w * w);
            let mlp0_b = take(4 * w);
            let mlp2_w = take(w * 4 * w);
            let mlp2_b = take(w);
            blocks.push(PackedGraphBlock {
                norm1_w,
                norm1_b,
                proj: PackedLinear::pack(proj_w, proj_b, w, w),
                mlp0_folded: PackedLinear::pack_with_folded_norm(
                    mlp0_w,
                    mlp0_b,
                    norm2_w,
                    norm2_b,
                    4 * w,
                    w,
                ),
                mlp2: PackedLinear::pack(mlp2_w, mlp2_b, w, 4 * w),
            });
        }

        let out_norm_w = take(w);
        let out_norm_b = take(w);
        let dir0_w = take(w * w);
        let dir0_b = take(w);
        let dir2_w = take(3 * w);
        let dir2_b = take(3);
        let scale0_w = take(w * w);
        let scale0_b = take(w);
        let scale2_w = take(3 * w);
        let scale2_b = take(3);
        debug_assert_eq!(off, params.len());

        let dir0_folded =
            PackedLinear::pack_with_folded_norm(dir0_w, dir0_b, out_norm_w, out_norm_b, w, w);
        let dir2 = PackedLinear::pack(dir2_w, dir2_b, 3, w);
        let scale0_folded =
            PackedLinear::pack_with_folded_norm(scale0_w, scale0_b, out_norm_w, out_norm_b, w, w);
        let scale2 = PackedLinear::pack(scale2_w, scale2_b, 3, w);

        Ok(Self {
            header,
            params,
            enc0,
            enc2,
            blocks,
            dir0_folded,
            dir2,
            scale0_folded,
            scale2,
        })
    }

    /// Validated weight header and provenance metadata.
    #[must_use]
    pub fn header(&self) -> &NedoWeightHeader {
        &self.header
    }

    /// Hidden feature width `W`.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.header.width
    }

    /// Graph-block depth `D`.
    #[must_use]
    pub const fn depth(&self) -> usize {
        self.header.depth
    }

    /// Initial multiplicative step scale `s_0`.
    #[must_use]
    pub const fn initial_scale(&self) -> f64 {
        self.header.initial_scale
    }

    /// `LayerNorm` variance epsilon.
    #[must_use]
    pub const fn layer_norm_eps(&self) -> f64 {
        self.header.layer_norm_eps
    }

    /// Canonical SHA-256 hex digest of the raw `f32` parameter payload.
    #[must_use]
    pub fn payload_sha256(&self) -> &str {
        &self.header.payload_sha256
    }

    /// Total scalar parameter count.
    #[must_use]
    pub fn param_count(&self) -> usize {
        self.params.len()
    }
}

fn decode_finite_f32_le(raw: &[u8]) -> Result<Vec<f32>, Refusal> {
    if !raw.len().is_multiple_of(4) {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "f32 payload length is not a multiple of 4 bytes",
        ));
    }
    let mut out = Vec::with_capacity(raw.len() / 4);
    for (idx, chunk) in raw.as_chunks::<4>().0.iter().enumerate() {
        let v = f32::from_le_bytes(*chunk);
        if !v.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                format!("NeDO weight parameter {idx} is non-finite ({v})"),
            ));
        }
        out.push(v);
    }
    Ok(out)
}

/// Pure-Rust RFC 1952 gzip decompressor using `miniz_oxide` raw DEFLATE + IEEE CRC32/ISIZE check.
fn gunzip_rfc1952(bytes: &[u8], max_out: usize) -> Result<Vec<u8>, Refusal> {
    if bytes.len() < 18 || bytes[0] != 0x1f || bytes[1] != 0x8b || bytes[2] != 8 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "invalid gzip header for NEDW binary",
        ));
    }
    let flg = bytes[3];
    if flg & 0xe0 != 0 {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "unsupported reserved gzip header flags",
        ));
    }
    let mut pos = 10usize;
    let body_end = bytes.len() - 8;
    if flg & 0x04 != 0 {
        if pos + 2 > body_end {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "truncated gzip FEXTRA field",
            ));
        }
        let xlen = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        pos = pos.saturating_add(2).saturating_add(xlen);
        if pos > body_end {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "truncated gzip FEXTRA payload",
            ));
        }
    }
    for flag in [0x08u8, 0x10u8] {
        if flg & flag != 0 {
            let Some(nul) = bytes[pos..body_end].iter().position(|&b| b == 0) else {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "unterminated gzip string field",
                ));
            };
            pos += nul + 1;
        }
    }
    if flg & 0x02 != 0 {
        if pos + 2 > body_end {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "truncated gzip FHCRC field",
            ));
        }
        let expected_fhcrc = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
        let actual_fhcrc = (ieee_crc32(&bytes[..pos]) & 0xffff) as u16;
        if actual_fhcrc != expected_fhcrc {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                format!(
                    "gzip header FHCRC mismatch (got {actual_fhcrc:#06x}, expected {expected_fhcrc:#06x})"
                ),
            ));
        }
        pos += 2;
    }
    if pos > body_end {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "truncated gzip header",
        ));
    }
    let inflated =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[pos..body_end], max_out)
            .map_err(|e| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("failed to gunzip NEDW payload: {e:?}"),
                )
            })?;
    let expected_crc = u32::from_le_bytes([
        bytes[body_end],
        bytes[body_end + 1],
        bytes[body_end + 2],
        bytes[body_end + 3],
    ]);
    let expected_isize = u32::from_le_bytes([
        bytes[body_end + 4],
        bytes[body_end + 5],
        bytes[body_end + 6],
        bytes[body_end + 7],
    ]);
    let actual_crc = ieee_crc32(&inflated);
    if actual_crc != expected_crc {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!("gzip CRC32 mismatch (got {actual_crc:#010x}, expected {expected_crc:#010x})"),
        ));
    }
    if (inflated.len() as u32) != expected_isize {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "gzip ISIZE mismatch (got {}, expected {expected_isize})",
                inflated.len()
            ),
        ));
    }
    Ok(inflated)
}

fn ieee_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320u32 & mask);
        }
    }
    !crc
}
