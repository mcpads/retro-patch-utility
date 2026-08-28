use std::collections::HashMap;

use anyhow::{Context, Result};

use super::format::{
    MAGIC, SOURCE_COPY, SOURCE_READ, TARGET_READ, crc32, encode_action, encode_number,
};

const MIN_COPY_MATCH: usize = 8;

pub fn create_patch(source: &[u8], target: &[u8], metadata: &[u8]) -> Result<Vec<u8>> {
    let mut patch = Vec::new();
    patch.extend_from_slice(MAGIC);
    encode_number(
        u64::try_from(source.len()).context("source is too large for BPS")?,
        &mut patch,
    );
    encode_number(
        u64::try_from(target.len()).context("target is too large for BPS")?,
        &mut patch,
    );
    encode_number(
        u64::try_from(metadata.len()).context("metadata is too large for BPS")?,
        &mut patch,
    );
    patch.extend_from_slice(metadata);

    let source_index = build_source_index(source);
    let mut source_relative = 0i64;
    let mut offset = 0usize;
    while offset < target.len() {
        match best_source_action(source, target, &source_index, offset) {
            Some(SourceAction::Read { length }) => {
                encode_action(SOURCE_READ, length, &mut patch)?;
                offset += length;
            }
            Some(SourceAction::Copy {
                source_offset,
                length,
            }) => {
                encode_action(SOURCE_COPY, length, &mut patch)?;
                source_relative =
                    encode_relative_offset(source_relative, source_offset, length, &mut patch)?;
                offset += length;
            }
            None => {
                let start = offset;
                offset += 1;
                while offset < target.len()
                    && best_source_action(source, target, &source_index, offset).is_none()
                {
                    offset += 1;
                }
                encode_action(TARGET_READ, offset - start, &mut patch)?;
                patch.extend_from_slice(&target[start..offset]);
            }
        }
    }

    patch.extend_from_slice(&crc32(source).to_le_bytes());
    patch.extend_from_slice(&crc32(target).to_le_bytes());
    let patch_crc32 = crc32(&patch);
    patch.extend_from_slice(&patch_crc32.to_le_bytes());
    Ok(patch)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceAction {
    Read { length: usize },
    Copy { source_offset: usize, length: usize },
}

fn build_source_index(source: &[u8]) -> HashMap<u64, usize> {
    let mut index = HashMap::new();
    if source.len() < MIN_COPY_MATCH {
        return index;
    }
    index.reserve(source.len() / 2);
    for offset in 0..=source.len() - MIN_COPY_MATCH {
        index
            .entry(match_key(&source[offset..offset + MIN_COPY_MATCH]))
            .or_insert(offset);
    }
    index
}

fn best_source_action(
    source: &[u8],
    target: &[u8],
    source_index: &HashMap<u64, usize>,
    target_offset: usize,
) -> Option<SourceAction> {
    let read_length = same_position_length(source, target, target_offset);
    let copy = source_copy_match(source, target, source_index, target_offset);
    if let Some((source_offset, copy_length)) = copy
        && copy_length >= MIN_COPY_MATCH
        && copy_length > read_length.saturating_add(4)
    {
        return Some(SourceAction::Copy {
            source_offset,
            length: copy_length,
        });
    }
    if read_length > 0 {
        return Some(SourceAction::Read {
            length: read_length,
        });
    }
    copy.filter(|(_, length)| *length >= MIN_COPY_MATCH)
        .map(|(source_offset, length)| SourceAction::Copy {
            source_offset,
            length,
        })
}

fn same_position_length(source: &[u8], target: &[u8], offset: usize) -> usize {
    let limit = source.len().min(target.len());
    if offset >= limit {
        return 0;
    }
    let mut length = 0usize;
    while offset + length < limit && source[offset + length] == target[offset + length] {
        length += 1;
    }
    length
}

fn source_copy_match(
    source: &[u8],
    target: &[u8],
    source_index: &HashMap<u64, usize>,
    target_offset: usize,
) -> Option<(usize, usize)> {
    let key_end = target_offset.checked_add(MIN_COPY_MATCH)?;
    let key_bytes = target.get(target_offset..key_end)?;
    let source_offset = *source_index.get(&match_key(key_bytes))?;
    let max_length = (source.len() - source_offset).min(target.len() - target_offset);
    let mut length = MIN_COPY_MATCH;
    while length < max_length && source[source_offset + length] == target[target_offset + length] {
        length += 1;
    }
    Some((source_offset, length))
}

fn match_key(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(
        bytes[..MIN_COPY_MATCH]
            .try_into()
            .expect("eight-byte BPS match key"),
    )
}

fn encode_relative_offset(
    current: i64,
    source_offset: usize,
    length: usize,
    output: &mut Vec<u8>,
) -> Result<i64> {
    let source_offset = i64::try_from(source_offset).context("BPS SourceCopy offset overflow")?;
    let delta = source_offset
        .checked_sub(current)
        .context("BPS SourceCopy delta overflow")?;
    let encoded = delta
        .unsigned_abs()
        .checked_shl(1)
        .and_then(|value| value.checked_add(u64::from(delta.is_negative())))
        .context("BPS SourceCopy relative encoding overflow")?;
    encode_number(encoded, output);
    source_offset
        .checked_add(i64::try_from(length).context("BPS SourceCopy length overflow")?)
        .context("BPS SourceCopy cursor overflow")
}
