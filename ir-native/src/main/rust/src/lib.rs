//! Rust implementation of the platform-independent infrared waveform core.
//! Android's Kotlin layer owns device APIs and adapts these validated timings.

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protocol {
    Nec,
    Necx1,
    Necx2,
    Sony12,
    Sony15,
    Sony20,
    Samsung32,
    Jvc,
    Sharp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    New,
    Repeat,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pattern {
    pub frequency_hz: u32,
    /// Alternating mark/space durations in microseconds, beginning with mark.
    pub intervals_us: Vec<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncodeError {
    EmptyCode,
    InvalidHex,
    TooManyDigits(usize),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCode => write!(f, "IR code must not be empty"),
            Self::InvalidHex => write!(f, "IR code must contain only hexadecimal digits"),
            Self::TooManyDigits(n) => write!(f, "IR code has {n} hex digits; maximum is 8"),
        }
    }
}

impl std::error::Error for EncodeError {}

fn parse_code(hex: &str) -> Result<u32, EncodeError> {
    let text = hex.trim();
    if text.is_empty() { return Err(EncodeError::EmptyCode); }
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    if text.len() > 8 { return Err(EncodeError::TooManyDigits(text.len())); }
    if !text.bytes().all(|c| c.is_ascii_hexdigit()) { return Err(EncodeError::InvalidHex); }
    u32::from_str_radix(text, 16).map_err(|_| EncodeError::InvalidHex)
}

fn push_bit(p: &mut Vec<u32>, mark: u32, zero: u32, one: u32, bit: bool) {
    p.push(mark);
    p.push(if bit { one } else { zero });
}

fn nec(value: u32, press: Press) -> Pattern {
    const TOTAL_US: u32 = 108_800;
    if press == Press::Repeat {
        return Pattern { frequency_hz: 38_000, intervals_us: vec![9000, 2250, 562] };
    }
    let mut p = vec![9000, 4500];
    for byte in value.to_be_bytes() {
        for bit in 0..8 { push_bit(&mut p, 562, 562, 1687, (byte >> bit) & 1 != 0); }
    }
    p.push(562);
    let used: u32 = p.iter().sum();
    p.push(TOTAL_US.saturating_sub(used));
    Pattern { frequency_hz: 38_000, intervals_us: p }
}

fn sony(value: u32, bits: usize) -> Pattern {
    let mut p = vec![2400, 600];
    // SIRC is least-significant bit first; a one is a longer mark.
    for bit in 0..bits { p.push(if (value >> bit) & 1 != 0 { 1200 } else { 600 }); p.push(600); }
    Pattern { frequency_hz: 40_000, intervals_us: p }
}

fn samsung(value: u32) -> Pattern {
    let custom = (value >> 8) as u8;
    let command = value as u8;
    let bytes = [custom, !custom, command, !command];
    let mut p = vec![4500, 4500];
    for byte in bytes { for bit in 0..8 { push_bit(&mut p, 560, 560, 1690, (byte >> bit) & 1 != 0); } }
    p.extend([560, 560]);
    Pattern { frequency_hz: 38_000, intervals_us: p }
}

fn jvc(value: u32, press: Press) -> Pattern {
    if press == Press::Repeat { return Pattern { frequency_hz: 38_000, intervals_us: vec![8400, 4200, 525, 20_000] }; }
    let mut p = vec![8400, 4200];
    for bit in 0..16 { push_bit(&mut p, 525, 525, 1575, (value >> bit) & 1 != 0); }
    p.extend([525, 45_000]);
    Pattern { frequency_hz: 38_000, intervals_us: p }
}

/// Encode protocol data to carrier and alternating mark/space timings.
pub fn encode(protocol: Protocol, hex: &str, press: Press) -> Result<Pattern, EncodeError> {
    let value = parse_code(hex)?;
    Ok(match protocol {
        Protocol::Nec | Protocol::Necx1 | Protocol::Necx2 => nec(value, press),
        Protocol::Sony12 => sony(value, 12),
        Protocol::Sony15 => sony(value, 15),
        Protocol::Sony20 => sony(value, 20),
        Protocol::Samsung32 => samsung(value),
        Protocol::Jvc => jvc(value, press),
        // Sharp's 15-bit pair is sent in one waveform with the complemented second frame.
        Protocol::Sharp => {
            let mut p = vec![320, 680];
            for bit in 0..15 { push_bit(&mut p, 320, 680, 1680, (value >> bit) & 1 != 0); }
            p.extend([320, 680]);
            for bit in 0..15 { push_bit(&mut p, 320, 680, 1680, (value >> bit) & 1 == 0); }
            p.extend([320, 40_000]);
            Pattern { frequency_hz: 38_000, intervals_us: p }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nec_frame_and_short_repeat_match_android_contract() {
        let full = encode(Protocol::Nec, "00FF12ED", Press::New).unwrap();
        assert_eq!(full.frequency_hz, 38_000);
        assert_eq!(full.intervals_us[0..2], [9000, 4500]);
        assert_eq!(full.intervals_us.iter().sum::<u32>(), 108_800);
        let repeat = encode(Protocol::Nec, "ff", Press::Repeat).unwrap();
        assert_eq!(repeat.intervals_us, [9000, 2250, 562]);
    }
    #[test]
    fn sony_is_lsb_first_and_has_expected_length() {
        let p = encode(Protocol::Sony12, "1", Press::New).unwrap();
        assert_eq!(p.frequency_hz, 40_000);
        assert_eq!(p.intervals_us.len(), 26);
        assert_eq!(p.intervals_us[2], 1200);
    }
    #[test]
    fn rejects_bad_codes_without_panicking() {
        assert_eq!(encode(Protocol::Nec, "", Press::New), Err(EncodeError::EmptyCode));
        assert_eq!(encode(Protocol::Nec, "not-hex", Press::New), Err(EncodeError::InvalidHex));
        assert!(matches!(encode(Protocol::Nec, "123456789", Press::New), Err(EncodeError::TooManyDigits(9))));
    }
}
