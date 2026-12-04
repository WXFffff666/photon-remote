//! USB 红外 dongle 的 RLE 帧格式与分片（纯逻辑）。
//!
//! 帧布局（自研，接收端协议以实测为准）：
//!
//! | 偏移 | 长度 | 含义 |
//! |------|------|------|
//! | 0-1  | 2    | 魔数 `'P' 'I'` (0x50 0x49) |
//! | 2    | 1    | 帧版本 0x01 |
//! | 3-4  | 2    | 载波频率 Hz（小端） |
//! | 5..  | 4×N  | RLE payload：时长 µs（小端 3 字节）+ 连续计数（1 字节） |
//! | 末   | 1    | 校验和（前序全部字节 XOR） |
//!
//! 相邻相同时长合并为一项；计数超过 255 拆成多项。

use crate::protocol::EncodeError;

pub const MAGIC: [u8; 2] = [0x50, 0x49];
pub const VERSION: u8 = 0x01;
pub const ENTRY_SIZE: usize = 4;
/// 默认分片大小（android-ir-blaster 公开描述；实测校准项）。
pub const FRAGMENT_SIZE: usize = 56;

/// 构造 RLE 帧。
pub fn build_rle_frame(frequency: u32, intervals: &[u32]) -> Result<Vec<u8>, EncodeError> {
    if intervals.is_empty() {
        return Err(EncodeError::RawEmpty {
            code: "波形为空：intervals 不能为空".to_string(),
        });
    }
    if frequency > 0xFFFF {
        return Err(EncodeError::RawNotPositive {
            value: format!("频率超出 16 位范围: {frequency}"),
        });
    }

    let mut body = Vec::with_capacity(5 + intervals.len() * ENTRY_SIZE + 1);
    body.extend_from_slice(&MAGIC);
    body.push(VERSION);
    body.push((frequency & 0xFF) as u8);
    body.push(((frequency >> 8) & 0xFF) as u8);

    let mut prev: i64 = -1;
    let mut count: u32 = 0;
    let flush = |prev: i64, count: u32, out: &mut Vec<u8>| {
        let mut remaining = count;
        while remaining > 0 {
            let c = remaining.min(255);
            out.push((prev & 0xFF) as u8);
            out.push(((prev >> 8) & 0xFF) as u8);
            out.push(((prev >> 16) & 0xFF) as u8);
            out.push(c as u8);
            remaining -= c;
        }
    };

    for v in intervals {
        let cur = *v as i64;
        if cur == prev {
            count += 1;
        } else {
            flush(prev, count, &mut body);
            prev = cur;
            count = 1;
        }
    }
    flush(prev, count, &mut body);

    let checksum = body.iter().fold(0u8, |acc, b| acc ^ b);
    body.push(checksum);
    Ok(body)
}

/// 解析 RLE 帧 → (频率, mark/space 序列)。供往返校验与接收模式预留。
pub fn decode_rle_frame(frame: &[u8]) -> Result<(u32, Vec<u32>), EncodeError> {
    if frame.len() < 5 {
        return Err(EncodeError::RawNotInteger {
            token: format!("帧过短: {} 字节", frame.len()),
        });
    }
    let freq = (frame[3] as u32) | ((frame[4] as u32) << 8);
    let mut intervals = Vec::new();
    let body_end = frame.len() - 1; // 末字节为校验和
    let mut i = 5;
    while i + ENTRY_SIZE <= body_end {
        let dur = (frame[i] as u32) | ((frame[i + 1] as u32) << 8) | ((frame[i + 2] as u32) << 16);
        let count = frame[i + 3] as usize;
        intervals.extend(std::iter::repeat(dur).take(count));
        i += ENTRY_SIZE;
    }
    Ok((freq, intervals))
}

/// 按 `fragment_size` 分片，末片补 0 到整片长度。
pub fn fragment_frame(frame: &[u8], fragment_size: usize) -> Result<Vec<Vec<u8>>, EncodeError> {
    if fragment_size == 0 {
        return Err(EncodeError::RawNotPositive {
            value: "分片大小必须为正: 0".to_string(),
        });
    }
    let mut chunks = Vec::new();
    let mut offset = 0;
    while offset < frame.len() {
        let len = fragment_size.min(frame.len() - offset);
        let mut chunk = frame[offset..offset + len].to_vec();
        if len < fragment_size {
            chunk.resize(fragment_size, 0);
        }
        chunks.push(chunk);
        offset += len;
    }
    Ok(chunks)
}
