use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BpsLimits {
    pub maximum_patch_bytes: usize,
    pub maximum_source_bytes: usize,
    pub maximum_target_bytes: usize,
    pub maximum_metadata_bytes: usize,
    pub maximum_actions: usize,
}

impl BpsLimits {
    pub const fn new(
        maximum_patch_bytes: usize,
        maximum_source_bytes: usize,
        maximum_target_bytes: usize,
        maximum_metadata_bytes: usize,
        maximum_actions: usize,
    ) -> Self {
        Self {
            maximum_patch_bytes,
            maximum_source_bytes,
            maximum_target_bytes,
            maximum_metadata_bytes,
            maximum_actions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchInfo {
    pub source_size: usize,
    pub target_size: usize,
    pub metadata: Vec<u8>,
    pub source_crc32: u32,
    pub target_crc32: u32,
    pub patch_crc32: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchActionKind {
    SourceRead,
    TargetRead,
    SourceCopy,
    TargetCopy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchAction {
    SourceRead {
        target: Range<usize>,
    },
    TargetRead {
        target: Range<usize>,
        patch: Range<usize>,
    },
    SourceCopy {
        target: Range<usize>,
        source: Range<usize>,
    },
    TargetCopy {
        target: Range<usize>,
        source_start: usize,
    },
}

impl PatchAction {
    pub fn kind(&self) -> PatchActionKind {
        match self {
            Self::SourceRead { .. } => PatchActionKind::SourceRead,
            Self::TargetRead { .. } => PatchActionKind::TargetRead,
            Self::SourceCopy { .. } => PatchActionKind::SourceCopy,
            Self::TargetCopy { .. } => PatchActionKind::TargetCopy,
        }
    }

    pub fn target_range(&self) -> &Range<usize> {
        match self {
            Self::SourceRead { target }
            | Self::TargetRead { target, .. }
            | Self::SourceCopy { target, .. }
            | Self::TargetCopy { target, .. } => target,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatchStatistics {
    pub action_count: usize,
    pub source_read_bytes: usize,
    pub target_read_bytes: usize,
    pub source_copy_bytes: usize,
    pub target_copy_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedPatch {
    pub target: Vec<u8>,
    pub info: PatchInfo,
}
