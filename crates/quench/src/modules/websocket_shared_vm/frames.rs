//! The RFC 6455 frame codec: the layout and the opcodes, the masked encoding of client frames
//! and the parsing of server frames.

use std::mem::size_of;

/// Frame layout: the FIN bit, the opcode and mask bits, the length encodings.
const FIN: u8 = 0x80;
const OPCODE_MASK: u8 = 0x0F;
const MASK_BIT: u8 = 0x80;
const LENGTH_MASK: u8 = 0x7F;
const LENGTH_16: u8 = 126;
const LENGTH_64: u8 = 127;
const MASK_BYTES: usize = 4;
const MAX_SHORT_LENGTH: usize = 125;
/// The fixed header: the FIN bit with the opcode, then the mask bit with the length.
const HEADER_BYTES: usize = 2;
/// The opcodes.
pub(super) const CONTINUATION: u8 = 0x0;
pub(super) const TEXT: u8 = 0x1;
pub(super) const BINARY: u8 = 0x2;
pub(super) const CLOSE: u8 = 0x8;
pub(super) const PING: u8 = 0x9;
pub(super) const PONG: u8 = 0xA;

/// A client frame of `opcode` over `payload`, masked.
pub(super) fn encode_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame =
        Vec::with_capacity(payload.len() + HEADER_BYTES + size_of::<u64>() + MASK_BYTES);
    frame.push(FIN | opcode);
    if payload.len() <= MAX_SHORT_LENGTH {
        frame.push(MASK_BIT | payload.len() as u8);
    } else if let Ok(length) = u16::try_from(payload.len()) {
        frame.push(MASK_BIT | LENGTH_16);
        frame.extend(length.to_be_bytes());
    } else {
        frame.push(MASK_BIT | LENGTH_64);
        frame.extend((payload.len() as u64).to_be_bytes());
    }
    let mut mask = [0u8; MASK_BYTES];
    crate::modules::blob_shared_vm::fill_random(&mut mask);
    frame.extend(mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % MASK_BYTES]),
    );
    frame
}

pub(super) fn close_payload(code: Option<u16>, reason: &str) -> Vec<u8> {
    match code {
        Some(code) => {
            let mut payload = code.to_be_bytes().to_vec();
            payload.extend(reason.as_bytes());
            payload
        }
        None => Vec::new(),
    }
}

/// One parsed server frame, or `None` while incomplete; `Err` for a protocol violation.
pub(super) fn parse_frame(
    bytes: &[u8],
) -> Result<Option<(bool, u8, Vec<u8>, usize)>, &'static str> {
    let [first, second, ..] = *bytes else {
        return Ok(None);
    };
    if second & MASK_BIT != 0 {
        return Err("Received masked frame from server.");
    }
    let mut offset = HEADER_BYTES;
    let length = match second & LENGTH_MASK {
        LENGTH_16 => {
            let Some(raw) = bytes.get(offset..offset + size_of::<u16>()) else {
                return Ok(None);
            };
            offset += size_of::<u16>();
            u16::from_be_bytes([raw[0], raw[1]]) as usize
        }
        LENGTH_64 => {
            let Some(raw) = bytes.get(offset..offset + size_of::<u64>()) else {
                return Ok(None);
            };
            offset += size_of::<u64>();
            u64::from_be_bytes(raw.try_into().unwrap_or_default()) as usize
        }
        length => length as usize,
    };
    let Some(payload) = bytes.get(offset..offset + length) else {
        return Ok(None);
    };
    Ok(Some((
        first & FIN != 0,
        first & OPCODE_MASK,
        payload.to_vec(),
        offset + length,
    )))
}
