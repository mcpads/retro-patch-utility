use anyhow::{Context, Result, ensure};

use super::format::{
    SOURCE_COPY, SOURCE_READ, TARGET_COPY, TARGET_READ, action_reader, add_relative_offset, crc32,
    inspect_header, relative_to_usize, to_usize,
};
use super::{AppliedPatch, BpsLimits, PatchAction, PatchInfo, PatchStatistics};

pub fn inspect_patch(patch: &[u8], limits: BpsLimits) -> Result<PatchInfo> {
    inspect_header(patch, limits)
}

pub fn inspect_patch_actions(patch: &[u8], limits: BpsLimits) -> Result<Vec<PatchAction>> {
    let info = inspect_header(patch, limits)?;
    let mut reader = action_reader(patch)?;
    let mut actions = Vec::new();
    actions
        .try_reserve(info.target_size.min(limits.maximum_actions))
        .context("reserve BPS action list")?;
    let mut output_size = 0usize;
    let mut source_relative = 0i64;
    let mut target_relative = 0i64;

    while output_size < info.target_size {
        ensure!(
            actions.len() < limits.maximum_actions,
            "BPS action count exceeds {}",
            limits.maximum_actions
        );
        let action_data = reader.read_number()?;
        let action = action_data & 3;
        let length = to_usize((action_data >> 2) + 1, "BPS action length")?;
        let target_end = output_size
            .checked_add(length)
            .context("BPS output size overflow")?;
        ensure!(
            target_end <= info.target_size,
            "BPS action writes {length} bytes past target size {}",
            info.target_size
        );
        let target = output_size..target_end;
        let decoded = match action {
            SOURCE_READ => {
                ensure!(
                    target_end <= info.source_size,
                    "BPS SourceRead {}..{} exceeds source",
                    output_size,
                    target_end
                );
                PatchAction::SourceRead { target }
            }
            TARGET_READ => {
                let patch_start = reader.position();
                reader.read_bytes(length)?;
                PatchAction::TargetRead {
                    target,
                    patch: patch_start..reader.position(),
                }
            }
            SOURCE_COPY => {
                source_relative = add_relative_offset(source_relative, reader.read_number()?)
                    .context("BPS SourceCopy relative offset")?;
                let source_start = relative_to_usize(source_relative, "BPS SourceCopy offset")?;
                let source_end = source_start
                    .checked_add(length)
                    .context("BPS SourceCopy range overflow")?;
                ensure!(
                    source_end <= info.source_size,
                    "BPS SourceCopy {source_start}..{source_end} exceeds source"
                );
                source_relative =
                    i64::try_from(source_end).context("BPS SourceCopy cursor overflow")?;
                PatchAction::SourceCopy {
                    target,
                    source: source_start..source_end,
                }
            }
            TARGET_COPY => {
                target_relative = add_relative_offset(target_relative, reader.read_number()?)
                    .context("BPS TargetCopy relative offset")?;
                let source_start = relative_to_usize(target_relative, "BPS TargetCopy offset")?;
                ensure!(
                    source_start < output_size,
                    "BPS TargetCopy offset {source_start} is not before output position {output_size}"
                );
                let source_end = source_start
                    .checked_add(length)
                    .context("BPS TargetCopy cursor overflow")?;
                target_relative =
                    i64::try_from(source_end).context("BPS TargetCopy cursor overflow")?;
                PatchAction::TargetCopy {
                    target,
                    source_start,
                }
            }
            _ => unreachable!("BPS actions use two bits"),
        };
        actions.push(decoded);
        output_size = target_end;
    }
    ensure!(
        reader.position() == reader.end(),
        "BPS action stream has {} trailing byte(s)",
        reader.end() - reader.position()
    );
    Ok(actions)
}

pub fn inspect_patch_statistics(patch: &[u8], limits: BpsLimits) -> Result<PatchStatistics> {
    let actions = inspect_patch_actions(patch, limits)?;
    let mut statistics = PatchStatistics {
        action_count: actions.len(),
        source_read_bytes: 0,
        target_read_bytes: 0,
        source_copy_bytes: 0,
        target_copy_bytes: 0,
    };
    for action in actions {
        let length = action.target_range().len();
        let counter = match action {
            PatchAction::SourceRead { .. } => &mut statistics.source_read_bytes,
            PatchAction::TargetRead { .. } => &mut statistics.target_read_bytes,
            PatchAction::SourceCopy { .. } => &mut statistics.source_copy_bytes,
            PatchAction::TargetCopy { .. } => &mut statistics.target_copy_bytes,
        };
        *counter = counter
            .checked_add(length)
            .context("BPS action byte count overflow")?;
    }
    Ok(statistics)
}

pub fn apply_patch(source: &[u8], patch: &[u8], limits: BpsLimits) -> Result<AppliedPatch> {
    ensure!(
        source.len() <= limits.maximum_source_bytes,
        "BPS source is too large: {} bytes exceeds {}",
        source.len(),
        limits.maximum_source_bytes
    );
    let info = inspect_header(patch, limits)?;
    ensure!(
        source.len() == info.source_size,
        "BPS source size mismatch: patch expects {}, got {}",
        info.source_size,
        source.len()
    );
    let actual_source_crc32 = crc32(source);
    ensure!(
        actual_source_crc32 == info.source_crc32,
        "BPS source CRC32 mismatch: patch expects {:08x}, got {actual_source_crc32:08x}",
        info.source_crc32
    );

    let actions = inspect_patch_actions(patch, limits)?;
    let mut target = Vec::new();
    target
        .try_reserve_exact(info.target_size)
        .context("reserve BPS target buffer")?;
    for action in actions {
        ensure!(
            target.len() == action.target_range().start,
            "BPS action output position changed while applying"
        );
        match action {
            PatchAction::SourceRead { target: range } => {
                target.extend_from_slice(&source[range]);
            }
            PatchAction::TargetRead {
                patch: patch_range, ..
            } => target.extend_from_slice(&patch[patch_range]),
            PatchAction::SourceCopy { source: range, .. } => {
                target.extend_from_slice(&source[range]);
            }
            PatchAction::TargetCopy {
                target: range,
                source_start,
            } => {
                for offset in 0..range.len() {
                    let index = source_start
                        .checked_add(offset)
                        .context("BPS TargetCopy offset overflow")?;
                    let byte = *target.get(index).with_context(|| {
                        format!(
                            "BPS TargetCopy offset {index} is not before output position {}",
                            target.len()
                        )
                    })?;
                    target.push(byte);
                }
            }
        }
    }
    ensure!(
        target.len() == info.target_size,
        "BPS output size mismatch: expected {}, got {}",
        info.target_size,
        target.len()
    );
    let actual_target_crc32 = crc32(&target);
    ensure!(
        actual_target_crc32 == info.target_crc32,
        "BPS target CRC32 mismatch: patch expects {:08x}, got {actual_target_crc32:08x}",
        info.target_crc32
    );

    Ok(AppliedPatch { target, info })
}
