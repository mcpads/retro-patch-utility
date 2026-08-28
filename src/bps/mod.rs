//! BPS1 patch creation, validation, inspection, and application.

mod decode;
mod encode;
mod format;
mod types;

pub use decode::{apply_patch, inspect_patch, inspect_patch_actions, inspect_patch_statistics};
pub use encode::create_patch;
pub use types::{
    AppliedPatch, BpsLimits, PatchAction, PatchActionKind, PatchInfo, PatchStatistics,
};

#[cfg(test)]
#[path = "bps_tests.rs"]
mod bps_tests;
