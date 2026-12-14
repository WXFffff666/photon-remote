//! 音频转红外 PCM 合成（纯逻辑）。
//!
//! 载波频率取自 [`Pattern::frequency_hz`]（NEC 38kHz、SONY 40kHz、RC5/RC6 36kHz 等），
//! 192kHz 采样率下 38kHz ≈ 5.05 采样/周期，用相位累加器合成，保证任意采样率下
//! 实际载波频率精确等于 pattern 的载波。这里不依赖 Android 音频 API。

use crate::protocol::{EncodeError, Pattern};

/// 红外标准载波频率（38kHz），供默认/诊断使用。
pub const CARRIER_HZ: u32 = 38_000;

const FULL: i16 = i16::MAX; // +32767
const NEG_FULL: i16 = -FULL; // -32767

/// 合成 PCM。
///
/// * `pattern`：mark 开头、space 结尾的波形（载波取 `pattern.frequency_hz`）
/// * `sample_rate_hz`：采样率（192000 / 96000）
/// * `stereo`：true = 左右反相（2-LED 适配器）
///
/// 总样本数按累积时长换算（`floor(总µs × 采样率 / 1e6)`），避免逐段取整累积误差。
pub fn build_pcm(
    pattern: &Pattern,
    sample_rate_hz: u32,
    stereo: bool,
) -> Result<Vec<i16>, EncodeError> {
    if pattern.frequency_hz == 0 || pattern.frequency_hz > u16::MAX as u32 {
        return Err(EncodeError::AudioInvalid {
            message: format!("载波频率非法: {} Hz", pattern.frequency_hz),
        });
    }
    if sample_rate_hz < pattern.frequency_hz * 2 {
        // 48kHz 下 38kHz 载波 1.26 采样/周期无法成形
        return Err(EncodeError::AudioInvalid {
            message: format!(
                "采样率过低: {sample_rate_hz} Hz 无法承载 {}Hz 载波",
                pattern.frequency_hz
            ),
        });
    }

    let rate = sample_rate_hz as u64;
    let total_us: u64 = pattern.intervals_us.iter().map(|v| *v as u64).sum();
    let total_samples = ((total_us * rate) / 1_000_000) as usize;

    let mut mono = vec![0i16; total_samples];
    let phase_step = pattern.frequency_hz as f64 / sample_rate_hz as f64;
    let mut phase = 0.0f64;
    let mut sample_idx = 0usize;
    let mut cum_us: u64 = 0;

    for (i, us) in pattern.intervals_us.iter().enumerate() {
        cum_us += *us as u64;
        let end_sample = ((cum_us * rate) / 1_000_000) as usize;
        let n = end_sample.saturating_sub(sample_idx);
        if i % 2 == 0 {
            for _ in 0..n {
                mono[sample_idx] = if phase < 0.5 { FULL } else { NEG_FULL };
                sample_idx += 1;
                phase = (phase + phase_step) % 1.0;
            }
        } else {
            sample_idx += n;
        }
    }

    if stereo {
        Ok(stereo_antiphase(&mono))
    } else {
        Ok(mono)
    }
}

/// 右声道 = -左声道（2-LED 适配器）；静音段取反仍为 0。
fn stereo_antiphase(mono: &[i16]) -> Vec<i16> {
    let mut out = Vec::with_capacity(mono.len() * 2);
    for s in mono {
        out.push(*s);
        out.push(s.wrapping_neg());
    }
    out
}

/// 便于 Kotlin 端做能力探测：给定采样率是否可承载 38kHz 载波。
pub fn sample_rate_supported(sample_rate_hz: u32) -> bool {
    sample_rate_hz >= CARRIER_HZ * 2
}
