use anyhow::{Context, Result, ensure};

use super::{BpsLimits, PatchInfo};

pub(super) const MAGIC: &[u8; 4] = b"BPS1";
pub(super) const FOOTER_LEN: usize = 12;
pub(super) const SOURCE_READ: u64 = 0;
pub(super) const TARGET_READ: u64 = 1;
pub(super) const SOURCE_COPY: u64 = 2;
pub(super) const TARGET_COPY: u64 = 3;

pub(super) fn inspect_header(patch: &[u8], limits: BpsLimits) -> Result<PatchInfo> {
    ensure!(
        patch.len() <= limits.maximum_patch_bytes,
        "BPS patch is too large: {} bytes exceeds {}",
        patch.len(),
        limits.maximum_patch_bytes
    );
    ensure!(
        patch.len() >= MAGIC.len() + 3 + FOOTER_LEN,
        "BPS patch is too short: {} bytes",
        patch.len()
    );
    ensure!(&patch[..MAGIC.len()] == MAGIC, "BPS magic is not BPS1");

    let body_end = patch.len() - FOOTER_LEN;
    let source_crc32 = read_u32_le(&patch[body_end..body_end + 4]);
    let target_crc32 = read_u32_le(&patch[body_end + 4..body_end + 8]);
    let patch_crc32 = read_u32_le(&patch[body_end + 8..]);
    let actual_patch_crc32 = crc32(&patch[..patch.len() - 4]);
    ensure!(
        actual_patch_crc32 == patch_crc32,
        "BPS patch CRC32 mismatch: expected {patch_crc32:08x}, got {actual_patch_crc32:08x}"
    );

    let mut reader = Reader::new(patch, MAGIC.len(), body_end);
    let source_size = to_usize(reader.read_number()?, "BPS source size")?;
    let target_size = to_usize(reader.read_number()?, "BPS target size")?;
    let metadata_size = to_usize(reader.read_number()?, "BPS metadata size")?;
    ensure!(
        source_size <= limits.maximum_source_bytes,
        "BPS source is too large: {source_size} bytes exceeds {}",
        limits.maximum_source_bytes
    );
    ensure!(
        target_size <= limits.maximum_target_bytes,
        "BPS target is too large: {target_size} bytes exceeds {}",
        limits.maximum_target_bytes
    );
    ensure!(
        metadata_size <= limits.maximum_metadata_bytes,
        "BPS metadata is too large: {metadata_size} bytes exceeds {}",
        limits.maximum_metadata_bytes
    );
    let metadata = reader.read_bytes(metadata_size)?.to_vec();

    Ok(PatchInfo {
        source_size,
        target_size,
        metadata,
        source_crc32,
        target_crc32,
        patch_crc32,
    })
}

pub(super) fn action_reader<'a>(patch: &'a [u8]) -> Result<Reader<'a>> {
    let body_end = patch.len() - FOOTER_LEN;
    let mut reader = Reader::new(patch, MAGIC.len(), body_end);
    reader.read_number()?;
    reader.read_number()?;
    let metadata_size = to_usize(reader.read_number()?, "BPS metadata size")?;
    reader.read_bytes(metadata_size)?;
    Ok(reader)
}

pub(super) fn encode_action(action: u64, length: usize, output: &mut Vec<u8>) -> Result<()> {
    ensure!(length > 0, "BPS actions cannot be empty");
    let length = u64::try_from(length).context("BPS action is too long")?;
    let encoded = (length - 1)
        .checked_shl(2)
        .and_then(|value| value.checked_add(action))
        .context("BPS action encoding overflow")?;
    encode_number(encoded, output);
    Ok(())
}

pub(super) fn encode_number(mut value: u64, output: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            output.push(byte | 0x80);
            return;
        }
        output.push(byte);
        value -= 1;
    }
}

pub(super) fn add_relative_offset(current: i64, encoded: u64) -> Result<i64> {
    let magnitude = i64::try_from(encoded >> 1).context("BPS relative offset is too large")?;
    let delta = if encoded & 1 == 1 {
        magnitude
            .checked_neg()
            .context("BPS negative relative offset overflow")?
    } else {
        magnitude
    };
    current
        .checked_add(delta)
        .context("BPS relative cursor overflow")
}

pub(super) fn relative_to_usize(value: i64, label: &str) -> Result<usize> {
    usize::try_from(value).with_context(|| format!("{label} is negative or too large: {value}"))
}

pub(super) fn to_usize(value: u64, label: &str) -> Result<usize> {
    usize::try_from(value).with_context(|| format!("{label} is too large: {value}"))
}

pub(super) fn read_u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("four-byte CRC32 field"))
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8], position: usize, end: usize) -> Self {
        Self {
            bytes,
            position,
            end,
        }
    }

    pub(super) fn position(&self) -> usize {
        self.position
    }

    pub(super) fn end(&self) -> usize {
        self.end
    }

    pub(super) fn read_bytes(&mut self, length: usize) -> Result<&'a [u8]> {
        let start = self.position;
        let end = start
            .checked_add(length)
            .context("BPS read range overflow")?;
        ensure!(
            end <= self.end,
            "BPS stream ended at {}, need {length} byte(s) from {start}",
            self.end
        );
        self.position = end;
        Ok(&self.bytes[start..end])
    }

    pub(super) fn read_number(&mut self) -> Result<u64> {
        let start = self.position;
        let mut value = 0u64;
        let mut shift = 1u64;
        loop {
            let byte = *self
                .read_bytes(1)?
                .first()
                .context("BPS number byte missing")?;
            let digit = u64::from(byte & 0x7f);
            value = value
                .checked_add(
                    digit
                        .checked_mul(shift)
                        .context("BPS number multiplication overflow")?,
                )
                .context("BPS number addition overflow")?;
            if byte & 0x80 != 0 {
                break;
            }
            shift = shift.checked_shl(7).context("BPS number shift overflow")?;
            value = value
                .checked_add(shift)
                .context("BPS number continuation overflow")?;
        }
        let mut canonical = Vec::new();
        encode_number(value, &mut canonical);
        ensure!(
            canonical == self.bytes[start..self.position],
            "BPS number at offset {start} is not canonically encoded"
        );
        Ok(value)
    }
}
