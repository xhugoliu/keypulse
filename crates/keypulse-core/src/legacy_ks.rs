use crate::protocol::{KeyEvent, SourceSide};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyKsPacket {
    pub sequence: u32,
    pub qmk_time_ms: u32,
    pub row: u8,
    pub col: u8,
    pub pressed: bool,
    pub active_layer: u8,
    pub keycode: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyKsError {
    InvalidLength { actual: usize },
    InvalidMagic,
    UnsupportedVersion { version: u8 },
    UnsupportedType { event_type: u8 },
    InvalidBoolean { byte: u8 },
}

pub fn parse_legacy_ks_report(input: &[u8]) -> Result<LegacyKsPacket, LegacyKsError> {
    let report = match input.len() {
        32 => input,
        33 if input[0] == 0 => &input[1..],
        actual => return Err(LegacyKsError::InvalidLength { actual }),
    };

    if report[0] != b'K' || report[1] != b'S' {
        return Err(LegacyKsError::InvalidMagic);
    }

    if report[2] != 1 {
        return Err(LegacyKsError::UnsupportedVersion { version: report[2] });
    }

    if report[3] != 1 {
        return Err(LegacyKsError::UnsupportedType {
            event_type: report[3],
        });
    }

    let pressed = match report[6] {
        0 => false,
        1 => true,
        byte => return Err(LegacyKsError::InvalidBoolean { byte }),
    };

    Ok(LegacyKsPacket {
        row: report[4],
        col: report[5],
        pressed,
        active_layer: report[7],
        qmk_time_ms: u32_le(report, 8),
        keycode: u16_le(report, 12),
        sequence: u32_le(report, 14),
    })
}

impl LegacyKsPacket {
    pub fn into_key_event(self, position: u16) -> KeyEvent {
        KeyEvent {
            sequence: self.sequence,
            header_flags: 0,
            device_time_ms: self.qmk_time_ms,
            position,
            row: Some(self.row),
            col: Some(self.col),
            pressed: self.pressed,
            active_layer: Some(self.active_layer),
            layer_state: None,
            keycode: Some(self.keycode),
            source_side: SourceSide::Single,
            event_flags: 0,
        }
    }
}

fn u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_ks_report() {
        let mut report = [0_u8; 32];
        report[0..2].copy_from_slice(b"KS");
        report[2] = 1;
        report[3] = 1;
        report[4] = 2;
        report[5] = 3;
        report[6] = 1;
        report[7] = 4;
        report[8..12].copy_from_slice(&1234_u32.to_le_bytes());
        report[12..14].copy_from_slice(&0x1234_u16.to_le_bytes());
        report[14..18].copy_from_slice(&99_u32.to_le_bytes());

        assert_eq!(
            parse_legacy_ks_report(&report).unwrap(),
            LegacyKsPacket {
                sequence: 99,
                qmk_time_ms: 1234,
                row: 2,
                col: 3,
                pressed: true,
                active_layer: 4,
                keycode: 0x1234,
            }
        );
    }

    #[test]
    fn parses_legacy_ks_with_report_id() {
        let mut report = [0_u8; 33];
        report[1..3].copy_from_slice(b"KS");
        report[3] = 1;
        report[4] = 1;
        report[7] = 0;

        assert!(!parse_legacy_ks_report(&report).unwrap().pressed);
    }
}
