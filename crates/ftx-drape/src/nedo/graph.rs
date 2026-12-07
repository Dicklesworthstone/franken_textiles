//! Canonical 1-ring mesh graph in CSR form for NeDO mean aggregation.
//!
//! Matches `zhojyu/nedo/nedo/solver/solver.py:43-46`: every undirected mesh edge `(u, v)` adds
//! both directed arcs `u -> v` and `v -> u`, and every vertex `v in 0..num_verts` carries an
//! explicit self-loop `v -> v`. Neighbor lists are deduplicated and sorted in strictly ascending
//! vertex index order so reductions are bit-identical across runs, platforms, and thread counts.

use ftx_core::receipt::Sha256;
use ftx_core::{Refusal, RefusalCode};

use crate::cloth::ClothModel;

/// Canonical 1-ring adjacency CSR graph with explicit self-loops.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshGraph {
    num_verts: usize,
    row_ptr: Vec<u32>,
    neighbors: Vec<u32>,
    inv_degree: Vec<f64>,
    fingerprint: [u8; 32],
}

impl MeshGraph {
    /// Builds a canonical 1-ring CSR graph with self-loops from `(num_verts, undirected_edges)`.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] if any edge endpoint is `>= num_verts` or if
    /// `num_verts` exceeds `u32::MAX`.
    pub fn from_edges(num_verts: usize, undirected_edges: &[[usize; 2]]) -> Result<Self, Refusal> {
        if num_verts > u32::MAX as usize {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "mesh vertex count exceeds u32::MAX",
            ));
        }
        let mut adj: Vec<Vec<u32>> = (0..num_verts).map(|v| vec![v as u32]).collect();
        for &[u, v] in undirected_edges {
            if u >= num_verts || v >= num_verts {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("mesh graph edge ({u}, {v}) out of bounds for {num_verts} vertices"),
                ));
            }
            if u != v {
                adj[u].push(v as u32);
                adj[v].push(u as u32);
            }
        }
        let mut row_ptr = Vec::with_capacity(num_verts + 1);
        let mut neighbors = Vec::new();
        let mut inv_degree = Vec::with_capacity(num_verts);
        let mut hasher = Sha256::new();
        hasher.update(&(num_verts as u64).to_le_bytes());

        row_ptr.push(0u32);
        for list in &mut adj {
            list.sort_unstable();
            list.dedup();
            let deg = list.len();
            debug_assert!(deg >= 1, "every vertex carries its self-loop");
            inv_degree.push(1.0 / (deg as f64));
            neighbors.extend_from_slice(list);
            let next_ptr = u32::try_from(neighbors.len()).map_err(|_| {
                Refusal::new(
                    RefusalCode::OutOfRange,
                    "mesh graph CSR directed edge count exceeds u32::MAX",
                )
            })?;
            row_ptr.push(next_ptr);
            hasher.update(&(deg as u32).to_le_bytes());
            for &nbr in list.iter() {
                hasher.update(&nbr.to_le_bytes());
            }
        }

        Ok(Self {
            num_verts,
            row_ptr,
            neighbors,
            inv_degree,
            fingerprint: hasher.finalize(),
        })
    }

    /// Builds a canonical 1-ring CSR graph from a [`ClothModel`]'s membrane triangles and elastic
    /// segments, matching `zhojyu/nedo`'s triangle-edge + self-loop connectivity while also keeping
    /// non-triangle elastic vertices connected.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] if any element references an out-of-bounds vertex.
    pub fn from_cloth_model(model: &ClothModel) -> Result<Self, Refusal> {
        let mut edges = Vec::with_capacity(model.membranes.len() * 3 + model.elastics.len());
        for m in &model.membranes {
            edges.push([m.v[0], m.v[1]]);
            edges.push([m.v[1], m.v[2]]);
            edges.push([m.v[2], m.v[0]]);
        }
        for e in &model.elastics {
            edges.push(e.v);
        }
        Self::from_edges(model.rest.len(), &edges)
    }

    /// Number of vertices in the graph.
    #[must_use]
    pub const fn num_verts(&self) -> usize {
        self.num_verts
    }

    /// Sorted neighbor slice (including self-loop `v`) for vertex `v`.
    #[must_use]
    pub fn neighbors(&self, v: usize) -> &[u32] {
        let start = self.row_ptr[v] as usize;
        let end = self.row_ptr[v + 1] as usize;
        &self.neighbors[start..end]
    }

    /// Precomputed `1.0 / degree(v)` in `f64`.
    #[must_use]
    pub fn inv_degree(&self, v: usize) -> f64 {
        self.inv_degree[v]
    }

    /// Canonical SHA-256 fingerprint of vertex count and sorted adjacency lists.
    #[must_use]
    pub const fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    /// Total directed entries in `neighbors` (including all self-loops).
    #[must_use]
    pub fn edge_entries(&self) -> usize {
        self.neighbors.len()
    }
}
