# Neural Deformable Optimizer (NeDO) Pin

| Field | Value |
|---|---|
| Upstream repository | `https://github.com/zhojyu/nedo` |
| Pinned commit | `ef77a7c9738d705e24c7d5644e4ef968ea6f485a` (`2026-12-06T02:18:49Z`, "release simplified implementation") |
| Paper | Jingyu Zhou, Chenyang Zhou, Junjie Cao, Miles Macklin, Anka He Chen, *Neural Deformable Optimizer* (`https://zhoujingyu.com/nedo.pdf`, 2026) |
| Upstream license | Apache License 2.0 (`LICENSE`, 11,357 bytes, SHA-256 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`) |
| Pinned PyTorch checkpoint | `checkpoints/2026-12-05.pt` (462,235 bytes) |
| Checkpoint SHA-256 | `2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f` |
| Architecture | `LearnedOptimizer(width=96, depth=1, initial_scale=1e-4)`, `input_dim=9`, `layer_norm_eps=1e-5`, **113,574 `f32` parameters** (454,296 raw bytes) |
| Optional web demo binary (`NEDW` v1 gzip) | `weights_9d.nedo` (422,606 bytes, SHA-256 `65a502f432d8cf0c7b6e808d8eae5678dfa7688401ccf8ab3d35186d16562f09`; identical 113,574-parameter architecture) |

## Policy

- Converted `.ftxnedo` binaries and downloaded `.pt` checkpoints are external derived assets and stay outside git (`.gitignore`).
- Moving this pin is a deliberate event: record the new commit and checkpoint SHA-256 here, capture new oracle fixtures, and keep previous results.
- Never regenerate oracle fixtures from FrankenTextiles's Rust implementation; oracle fixtures are captured exclusively from upstream `zhojyu/nedo` (`nedo/nn/network.py` + `nedo/collision/separators.py`).

## Canonical Tensor Layout (24 tensors for `depth = 1`)

All tensors are serialized in row-major C order as IEEE-754 little-endian `f32`:

| Index | PyTorch Key | Shape | Elements | Flat Offset |
|---:|---|---|---:|---:|
| 0 | `input_encoder.0.weight` | `(96, 9)` | 864 | 0 |
| 1 | `input_encoder.0.bias` | `(96,)` | 96 | 864 |
| 2 | `input_encoder.2.weight` | `(96, 96)` | 9,216 | 960 |
| 3 | `input_encoder.2.bias` | `(96,)` | 96 | 10,176 |
| 4 | `blocks.0.norm1.weight` | `(96,)` | 96 | 10,272 |
| 5 | `blocks.0.norm1.bias` | `(96,)` | 96 | 10,368 |
| 6 | `blocks.0.projection.weight` | `(96, 96)` | 9,216 | 10,464 |
| 7 | `blocks.0.projection.bias` | `(96,)` | 96 | 19,680 |
| 8 | `blocks.0.norm2.weight` | `(96,)` | 96 | 19,776 |
| 9 | `blocks.0.norm2.bias` | `(96,)` | 96 | 19,872 |
| 10 | `blocks.0.mlp.0.weight` | `(384, 96)` | 36,864 | 19,968 |
| 11 | `blocks.0.mlp.0.bias` | `(384,)` | 384 | 56,832 |
| 12 | `blocks.0.mlp.2.weight` | `(96, 384)` | 36,864 | 57,216 |
| 13 | `blocks.0.mlp.2.bias` | `(96,)` | 96 | 94,080 |
| 14 | `output_norm.weight` | `(96,)` | 96 | 94,176 |
| 15 | `output_norm.bias` | `(96,)` | 96 | 94,272 |
| 16 | `direction_head.0.weight` | `(96, 96)` | 9,216 | 94,368 |
| 17 | `direction_head.0.bias` | `(96,)` | 96 | 103,584 |
| 18 | `direction_head.2.weight` | `(3, 96)` | 288 | 103,680 |
| 19 | `direction_head.2.bias` | `(3,)` | 3 | 103,968 |
| 20 | `scale_head.0.weight` | `(96, 96)` | 9,216 | 103,971 |
| 21 | `scale_head.0.bias` | `(96,)` | 96 | 113,187 |
| 22 | `scale_head.2.weight` | `(3, 96)` | 288 | 113,283 |
| 23 | `scale_head.2.bias` | `(3,)` | 3 | 113,571 |

## Commands

Convert the pinned PyTorch checkpoint to `.ftxnedo`:

```sh
python3 tools/nedo/convert_nedo.py \
  /path/to/nedo/checkpoints/2026-12-05.pt \
  /path/to/cache/nedo-2026-12-05.ftxnedo
```

Capture oracle fixtures from the pinned upstream checkout:

```sh
python3 tools/nedo/capture_nedo_oracle.py \
  --upstream /path/to/nedo \
  --checkpoint /path/to/nedo/checkpoints/2026-12-05.pt \
  --out-dir tests/fixtures/oracle/nedo
```

Run full pinned checkpoint parity verification:

```sh
FTX_NEDO_WEIGHTS=/path/to/cache/nedo-2026-12-05.ftxnedo \
  cargo test -p ftx-conformance --test nedo_conformance -- --nocapture
```
