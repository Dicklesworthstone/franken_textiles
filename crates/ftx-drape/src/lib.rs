//! FrankenTextiles drape (plan §11): an implicit cloth solver for sewing patterns onto bodies.
//!
//! - The cloth ([`cloth`], [`elements`]): an orthotropic Green-strain membrane rotated to the grain,
//!   quadratic bending, lumped inertia, projected Newton on a sparse LDLᵀ with a line search.
//! - Contact with a static body ([`contact`], [`distance`], [`ad`]): the IPC barrier on the
//!   thickness-offset gap, additive CCD, lagged Coulomb friction, an exact start audit.
//! - The garment ([`garment`], [`start`], [`nearest`], [`scene`]): the reference's mesh and start state,
//!   then welded seams, placement on a body and the sew and drape schedule.
//! - The fold-up animation and its files ([`animation`]): board, roll-up, zip, PC2, the viewer payload.
//! - Metrics and flags with the reference's texts ([`metrics`]).
//! - One run end to end, as `ftx drape` calls it ([`run`]).
//!
//! Units: metres, kilograms, seconds; z up.
#![forbid(unsafe_code)]

pub mod ad;
pub mod adjoint;
pub mod animation;
pub mod attached_mass;
pub mod bending;
mod bvh;
pub mod cloth;
pub mod collider;
pub mod contact;
pub mod cylinder;
pub mod damping;
pub mod distance;
pub mod drafting;
pub mod dye;
pub mod eigen;
pub mod elements;
pub mod garment;
pub mod integrator;
pub mod knit;
pub mod liquid_mass;
pub mod material;
pub mod metrics;
pub mod motion;
pub mod nearest;
pub mod nedo;
pub mod outfit;
mod par;
pub mod point_cache;
pub mod qualify;
pub mod render;
pub mod run;
pub mod scene;
pub mod sparse;
pub mod start;
pub mod stepping;
pub mod strip;
pub mod study;
pub mod study_input;
pub mod thermal;
pub mod two_start;
pub mod vapor;
pub mod vbd;
pub mod winding;

pub use cloth::{
    ClothModel, NewtonStrategy, SettleReport, SolveReport, Solver, Tube, grid, hex_grid, hex_tube,
};
pub use contact::{
    AdaptiveBarrierPolicy, Body, Contact, ContactParams, Intersection, StickSlipFriction,
};
pub use damping::{AirDrag, DampingOptions};
pub use elements::{BendingModel, CompressionModel, Hinge, Membrane, MembraneElement};
pub use garment::{
    ConstructionField, ConstructionMechanicsOptions, CreaseEdge, GarmentMesh, GatherRelief,
    MeshOptions, MeshQuality, SeamRecord, build_garment, build_garment_with_options, mesh_quality,
};
pub use integrator::TimeIntegrator;
pub use nearest::{Nearest, NearestTree};
pub use nedo::{AxisFrame, NedoPolish, NedoTruncation, NedoWeights};
pub use scene::SceneBuildOptions;
pub use start::{
    PartFrame, SelfRepulsionOptions, StartState, WrapPlacement, relax_with_repulsion, start_state,
    start_state_with_repulsion, wrap_points,
};
