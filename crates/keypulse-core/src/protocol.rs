#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    DeviceHello,
    KeyEvent,
    LayerState,
    Heartbeat,
    Error,
    Unknown(u8),
}

impl From<u8> for MessageType {
    fn from(value: u8) -> Self {
        match value {
            0x01 => Self::DeviceHello,
            0x02 => Self::KeyEvent,
            0x03 => Self::LayerState,
            0x04 => Self::Heartbeat,
            0x7f => Self::Error,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareFamily {
    Unknown,
    Qmk,
    Zmk,
    Other(u8),
}

impl From<u8> for FirmwareFamily {
    fn from(value: u8) -> Self {
        match value {
            0x00 => Self::Unknown,
            0x01 => Self::Qmk,
            0x02 => Self::Zmk,
            other => Self::Other(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportFamily {
    Unknown,
    RawHid,
    UsbSerial,
    CustomHid,
    Ble,
    FileImport,
    Other(u8),
}

impl From<u8> for TransportFamily {
    fn from(value: u8) -> Self {
        match value {
            0x00 => Self::Unknown,
            0x01 => Self::RawHid,
            0x02 => Self::UsbSerial,
            0x03 => Self::CustomHid,
            0x04 => Self::Ble,
            0x05 => Self::FileImport,
            other => Self::Other(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceSide {
    Unknown,
    Single,
    Left,
    Right,
    Central,
    Other(u8),
}

impl From<u8> for SourceSide {
    fn from(value: u8) -> Self {
        match value {
            0x00 => Self::Unknown,
            0x01 => Self::Single,
            0x02 => Self::Left,
            0x03 => Self::Right,
            0x04 => Self::Central,
            other => Self::Other(other),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    DeviceHello(DeviceHello),
    KeyEvent(KeyEvent),
    LayerState {
        sequence: u32,
        header_flags: u8,
        payload: [u8; 22],
    },
    Heartbeat {
        sequence: u32,
        header_flags: u8,
        payload: [u8; 22],
    },
    Error {
        sequence: u32,
        header_flags: u8,
        payload: [u8; 22],
    },
    Unknown {
        sequence: u32,
        header_flags: u8,
        message_type: u8,
        payload: [u8; 22],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceHello {
    pub sequence: u32,
    pub header_flags: u8,
    pub firmware_family: FirmwareFamily,
    pub transport_family: TransportFamily,
    pub source_side: SourceSide,
    pub capability_flags_low: u8,
    pub profile_hash32: u32,
    pub firmware_build_hash32: u32,
    pub device_uid32: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub sequence: u32,
    pub header_flags: u8,
    pub device_time_ms: u32,
    pub position: u16,
    pub row: Option<u8>,
    pub col: Option<u8>,
    pub pressed: bool,
    pub active_layer: Option<u8>,
    pub layer_state: Option<u32>,
    pub keycode: Option<u16>,
    pub source_side: SourceSide,
    pub event_flags: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    InvalidLength { actual: usize },
    InvalidMagic,
    UnsupportedVersion { major: u8, minor: u8 },
    InvalidBoolean { byte: u8 },
    NonZeroReserved,
}

pub fn parse_frame32(input: &[u8]) -> Result<Frame, FrameError> {
    let frame = match input.len() {
        32 => input,
        33 if input[0] == 0 => &input[1..],
        actual => return Err(FrameError::InvalidLength { actual }),
    };

    if frame[0] != b'K' || frame[1] != b'P' {
        return Err(FrameError::InvalidMagic);
    }

    let major = frame[2];
    let minor = frame[3];
    if major != 0 || minor != 1 {
        return Err(FrameError::UnsupportedVersion { major, minor });
    }

    let message_type_byte = frame[4];
    let message_type = MessageType::from(message_type_byte);
    let header_flags = frame[5];
    let sequence = u32_le(frame, 6);
    let payload = payload(frame);

    match message_type {
        MessageType::DeviceHello => Ok(Frame::DeviceHello(parse_device_hello(
            sequence,
            header_flags,
            frame,
        )?)),
        MessageType::KeyEvent => Ok(Frame::KeyEvent(parse_key_event(
            sequence,
            header_flags,
            frame,
        )?)),
        MessageType::LayerState => Ok(Frame::LayerState {
            sequence,
            header_flags,
            payload,
        }),
        MessageType::Heartbeat => Ok(Frame::Heartbeat {
            sequence,
            header_flags,
            payload,
        }),
        MessageType::Error => Ok(Frame::Error {
            sequence,
            header_flags,
            payload,
        }),
        MessageType::Unknown(_) => Ok(Frame::Unknown {
            sequence,
            header_flags,
            message_type: message_type_byte,
            payload,
        }),
    }
}

fn parse_device_hello(
    sequence: u32,
    header_flags: u8,
    frame: &[u8],
) -> Result<DeviceHello, FrameError> {
    if frame[26..32].iter().any(|byte| *byte != 0) {
        return Err(FrameError::NonZeroReserved);
    }

    Ok(DeviceHello {
        sequence,
        header_flags,
        firmware_family: FirmwareFamily::from(frame[10]),
        transport_family: TransportFamily::from(frame[11]),
        source_side: SourceSide::from(frame[12]),
        capability_flags_low: frame[13],
        profile_hash32: u32_le(frame, 14),
        firmware_build_hash32: u32_le(frame, 18),
        device_uid32: u32_le(frame, 22),
    })
}

fn parse_key_event(sequence: u32, header_flags: u8, frame: &[u8]) -> Result<KeyEvent, FrameError> {
    if frame[28..32].iter().any(|byte| *byte != 0) {
        return Err(FrameError::NonZeroReserved);
    }

    let pressed = match frame[18] {
        0 => false,
        1 => true,
        byte => return Err(FrameError::InvalidBoolean { byte }),
    };

    Ok(KeyEvent {
        sequence,
        header_flags,
        device_time_ms: u32_le(frame, 10),
        position: u16_le(frame, 14),
        row: optional_u8(frame[16]),
        col: optional_u8(frame[17]),
        pressed,
        active_layer: optional_u8(frame[19]),
        layer_state: optional_u32(u32_le(frame, 20)),
        keycode: optional_u16(u16_le(frame, 24)),
        source_side: SourceSide::from(frame[26]),
        event_flags: frame[27],
    })
}

fn payload(frame: &[u8]) -> [u8; 22] {
    let mut payload = [0_u8; 22];
    payload.copy_from_slice(&frame[10..32]);
    payload
}

fn optional_u8(value: u8) -> Option<u8> {
    (value != 0xff).then_some(value)
}

fn optional_u16(value: u16) -> Option<u16> {
    (value != 0xffff).then_some(value)
}

fn optional_u32(value: u32) -> Option<u32> {
    (value != 0xffff_ffff).then_some(value)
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
    fn parses_key_event_frame32() {
        let mut frame = [0_u8; 32];
        frame[0..2].copy_from_slice(b"KP");
        frame[2] = 0;
        frame[3] = 1;
        frame[4] = 0x02;
        frame[5] = 0xaa;
        frame[6..10].copy_from_slice(&42_u32.to_le_bytes());
        frame[10..14].copy_from_slice(&1234_u32.to_le_bytes());
        frame[14..16].copy_from_slice(&7_u16.to_le_bytes());
        frame[16] = 2;
        frame[17] = 3;
        frame[18] = 1;
        frame[19] = 4;
        frame[20..24].copy_from_slice(&0b1_0000_u32.to_le_bytes());
        frame[24..26].copy_from_slice(&0x1234_u16.to_le_bytes());
        frame[26] = 0x02;
        frame[27] = 0x55;

        let parsed = parse_frame32(&frame).unwrap();

        assert_eq!(
            parsed,
            Frame::KeyEvent(KeyEvent {
                sequence: 42,
                header_flags: 0xaa,
                device_time_ms: 1234,
                position: 7,
                row: Some(2),
                col: Some(3),
                pressed: true,
                active_layer: Some(4),
                layer_state: Some(0b1_0000),
                keycode: Some(0x1234),
                source_side: SourceSide::Left,
                event_flags: 0x55,
            })
        );
    }

    #[test]
    fn parses_raw_hid_report_with_leading_report_id() {
        let mut report = [0_u8; 33];
        report[1..3].copy_from_slice(b"KP");
        report[3] = 0;
        report[4] = 1;
        report[5] = 0x02;
        report[7..11].copy_from_slice(&1_u32.to_le_bytes());
        report[11..15].copy_from_slice(&2_u32.to_le_bytes());
        report[15..17].copy_from_slice(&3_u16.to_le_bytes());
        report[19] = 1;
        report[20] = 0xff;
        report[21..25].copy_from_slice(&0xffff_ffff_u32.to_le_bytes());
        report[25..27].copy_from_slice(&0xffff_u16.to_le_bytes());

        let parsed = parse_frame32(&report).unwrap();

        match parsed {
            Frame::KeyEvent(event) => {
                assert_eq!(event.sequence, 1);
                assert_eq!(event.position, 3);
                assert_eq!(event.active_layer, None);
                assert_eq!(event.layer_state, None);
                assert_eq!(event.keycode, None);
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    #[test]
    fn rejects_non_zero_reserved_bytes() {
        let mut frame = [0_u8; 32];
        frame[0..2].copy_from_slice(b"KP");
        frame[2] = 0;
        frame[3] = 1;
        frame[4] = 0x02;
        frame[18] = 1;
        frame[28] = 1;

        assert_eq!(parse_frame32(&frame), Err(FrameError::NonZeroReserved));
    }

    #[test]
    fn parses_device_hello() {
        let mut frame = [0_u8; 32];
        frame[0..2].copy_from_slice(b"KP");
        frame[2] = 0;
        frame[3] = 1;
        frame[4] = 0x01;
        frame[6..10].copy_from_slice(&9_u32.to_le_bytes());
        frame[10] = 0x01;
        frame[11] = 0x01;
        frame[12] = 0x01;
        frame[13] = 0b1010;
        frame[14..18].copy_from_slice(&0x1122_3344_u32.to_le_bytes());
        frame[18..22].copy_from_slice(&0x5566_7788_u32.to_le_bytes());
        frame[22..26].copy_from_slice(&0x99aa_bbcc_u32.to_le_bytes());

        let parsed = parse_frame32(&frame).unwrap();

        assert_eq!(
            parsed,
            Frame::DeviceHello(DeviceHello {
                sequence: 9,
                header_flags: 0,
                firmware_family: FirmwareFamily::Qmk,
                transport_family: TransportFamily::RawHid,
                source_side: SourceSide::Single,
                capability_flags_low: 0b1010,
                profile_hash32: 0x1122_3344,
                firmware_build_hash32: 0x5566_7788,
                device_uid32: 0x99aa_bbcc,
            })
        );
    }
}
