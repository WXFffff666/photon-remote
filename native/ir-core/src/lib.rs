//! Photon Remote 红外引擎（Rust 核心）。
//!
//! 三个纯逻辑模块 + 一层 JNI 适配：
//!
//! * [`protocol`]：14 种红外协议的波形编码（唯一权威实现）
//! * [`audio`]：38kHz 载波 → 16bit PCM 合成（音频转红外适配器）
//! * [`usb`]：USB dongle 的 RLE 帧构造与分片
//!
//! Android 侧 `com.photon.remote.ir.nativecore.NativeIrBridge` 通过 JNI 调用本库；
//! Kotlin 保留同构参考实现，既是原生库不可用时的回退，也是
//! `RustProtocolParityTest` 的逐字节比对基准。

pub mod audio;
pub mod protocol;
pub mod usb;

// JNI 适配层在所有目标上都要编译：Android 打包用 arm64/armv7 产物，
// 主机（Windows/Linux/macOS）产物供 JVM 单测直连真实 Rust 波形做逐字节比对。
mod jni_bridge;

pub use protocol::{encode, EncodeError, Pattern, Press, Protocol};

/// 核心库版本，供诊断页与 CI 断言。
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    fn intervals(p: Protocol, code: &str) -> Vec<u32> {
        encode(p, code, Press::New).unwrap().intervals_us
    }

    #[test]
    fn nec_frame_totals_108800us() {
        let p = encode(Protocol::Nec, "00FF12ED", Press::New).unwrap();
        assert_eq!(p.frequency_hz, 38_000);
        assert_eq!(p.intervals_us.iter().sum::<u32>(), 108_800);
        assert_eq!(&p.intervals_us[..2], &[9_000, 4_500]);
        // 2 前导 + 32 位 ×2 + 帧尾 mark + 补零 space
        assert_eq!(p.intervals_us.len(), 2 + 64 + 1 + 1);
        assert_eq!(p.intervals_us.len() % 2, 0);
    }

    #[test]
    fn nec_repeat_is_short_burst() {
        assert_eq!(
            encode(Protocol::Nec, "ff", Press::Repeat)
                .unwrap()
                .intervals_us,
            vec![9_000, 2_250, 562, 1]
        );
        // NECx1 沿用同一重复帧，但载波不同
        let x1 = encode(Protocol::Necx1, "ff", Press::Repeat).unwrap();
        assert_eq!(x1.frequency_hz, 38_400);
        assert_eq!(x1.intervals_us, vec![9_000, 2_250, 562, 1]);
    }

    #[test]
    fn necx2_sends_two_padded_frames() {
        let p = encode(Protocol::Necx2, "00FF12ED", Press::New).unwrap();
        let half = p.intervals_us.len() / 2;
        assert_eq!(p.intervals_us.len() % 2, 0);
        assert_eq!(p.intervals_us[..half], p.intervals_us[half..]);
        assert_eq!(p.intervals_us.iter().sum::<u32>(), 217_600);
    }

    #[test]
    fn sony_widths_and_padding() {
        // 删尾协议：补零并入最后一段 space（不新增 mark 段），具体末段值按位宽不同
        for (protocol, bits, expected_last) in [
            (Protocol::Sony12, 12usize, 27_600u32),
            (Protocol::Sony15, 15, 24_000),
            (Protocol::Sony20, 20, 18_000),
        ] {
            let p = encode(protocol, "1", Press::New).unwrap();
            assert_eq!(p.intervals_us.len(), 2 + 2 * bits);
            assert_eq!(p.intervals_us.len() % 2, 0);
            assert_eq!(p.intervals_us.iter().sum::<u32>(), 45_000);
            assert_eq!(p.intervals_us[p.intervals_us.len() - 2], 600);
            assert_eq!(p.intervals_us[p.intervals_us.len() - 1], expected_last);
            assert_eq!(p.frequency_hz, 40_000);
        }
    }

    #[test]
    fn samsung32_has_complement_bytes_and_terminator() {
        let p = intervals(Protocol::Samsung32, "E0E0");
        assert_eq!(p[..2], [4_500, 4_500]);
        assert_eq!(p[p.len() - 2..], [550, 1]);
        let bit_spaces: Vec<u32> = p[2..p.len() - 2]
            .iter()
            .skip(1)
            .step_by(2)
            .copied()
            .collect();
        assert_eq!(bit_spaces.len(), 32);
        // 0xE0 每字节 LSB 先发 → 前 5 位是 0，后 3 位是 1
        assert_eq!(
            bit_spaces[..8],
            [550, 550, 550, 550, 550, 1_650, 1_650, 1_650]
        );
        // 第二字节必须是 ~0xE0 = 0x1F（LSB 先发 → 前 5 位为 1）
        assert_eq!(
            bit_spaces[8..16],
            [1_650, 1_650, 1_650, 1_650, 1_650, 550, 550, 550]
        );
    }

    #[test]
    fn sharp_two_segments_with_40ms_gap() {
        let p = intervals(Protocol::Sharp, "12A5");
        assert!(p.contains(&40_000));
        assert_eq!(p.last(), Some(&1));
        // 两段各 13 位 ×2 + 帧尾 mark，中间 40ms gap，末尾终止 space
        assert_eq!(p.len(), (13 * 2 + 1) * 2 + 1 + 1);
    }

    #[test]
    fn kaseikyo_parity_overrides_input_slot() {
        // 输入 parity 槽位写 FF，编码器必须用 XOR(0x20,0x02)=0x22 覆盖
        let with_wrong_parity = intervals(Protocol::Kaseikyo, "2002FF123456");
        let with_right_parity = intervals(Protocol::Kaseikyo, "200222123456");
        assert_eq!(with_wrong_parity, with_right_parity);
        let plain = intervals(Protocol::Kaseikyo, "200200123456");
        assert_eq!(plain, with_right_parity);
    }

    #[test]
    fn kaseikyo_frame_is_100_intervals() {
        let p = intervals(Protocol::Kaseikyo, "200200123456");
        assert_eq!(p.len(), 2 + 48 * 2 + 2);
        assert_eq!(p[..2], [3_456, 1_728]);
        assert_eq!(p[p.len() - 2..], [432, 1]);
    }

    #[test]
    fn jvc_has_21ms_gap_and_525us_repeat() {
        let p = intervals(Protocol::Jvc, "12A5");
        assert_eq!(p[p.len() - 2..], [525, 21_000]);
        assert_eq!(
            encode(Protocol::Jvc, "12A5", Press::Repeat)
                .unwrap()
                .intervals_us,
            vec![525, 1]
        );
    }

    #[test]
    fn pioneer_double_frame_with_silence() {
        let p = intervals(Protocol::Pioneer, "00FF12ED");
        let half = p.len() / 2;
        assert_eq!(p[..half], p[half..]);
        assert_eq!(p[half - 1], 26_000);
        assert_eq!(p.len(), 2 * (2 + 64 + 1));
    }

    #[test]
    fn rc5_toggle_bit_follows_press() {
        let new = intervals(Protocol::Rc5, "A558");
        let repeat = intervals(Protocol::Rc5, "A558");
        assert_eq!(new, repeat); // NEW_PRESS 两次结果一致（无状态）
        let rep = encode(Protocol::Rc5, "A558", Press::Repeat).unwrap();
        assert_eq!(rep.frequency_hz, 36_000);
        assert_ne!(new, rep.intervals_us);
        assert_eq!(new.iter().sum::<u32>(), 114_000);
        assert_eq!(rep.intervals_us.iter().sum::<u32>(), 114_000);
    }

    #[test]
    fn rc6_frame_ends_with_space() {
        let p = intervals(Protocol::Rc6, "A558");
        assert_eq!(p[..2], [2_664, 888]);
        assert_eq!(p.len() % 2, 0);
        let full = encode(Protocol::Rc6, "A558", Press::New).unwrap();
        assert_eq!(full.frequency_hz, 36_000);
    }

    #[test]
    fn raw_validates_and_evenizes() {
        assert_eq!(
            encode(Protocol::Raw, "9000,4500,562", Press::New)
                .unwrap()
                .intervals_us,
            vec![9_000, 4_500, 562, 1]
        );
        assert!(encode(Protocol::Raw, "1,0", Press::New).is_err());
        assert!(encode(Protocol::Raw, "  ", Press::New).is_err());
        assert!(encode(Protocol::Raw, "1,x", Press::New).is_err());
        assert!(encode(Protocol::Raw, "2147483648", Press::New).is_err());
        assert_eq!(
            encode(Protocol::Raw, "9000 4500", Press::Repeat)
                .unwrap()
                .intervals_us,
            vec![9_000, 4_500]
        );
    }

    #[test]
    fn too_wide_hex_is_rejected() {
        let err = encode(Protocol::Sony12, "1234", Press::New).unwrap_err();
        assert!(err.message().contains("最多 3 位"));
        assert!(encode(Protocol::Nec, "0011223344", Press::New).is_err());
        assert!(encode(Protocol::Nec, "00FFZZ", Press::New).is_err());
    }

    #[test]
    fn all_protocols_produce_mark_first_even_length() {
        for p in Protocol::ALL {
            let code = match p {
                Protocol::Sony12 => "001",
                Protocol::Sony15 => "0001",
                Protocol::Sony20 => "00001",
                Protocol::Kaseikyo => "000000000001",
                Protocol::Pioneer | Protocol::Nec | Protocol::Necx1 | Protocol::Necx2 => "00000001",
                Protocol::Raw => "9000,4500",
                _ => "0001",
            };
            for press in [Press::New, Press::Repeat] {
                let pat = encode(p, code, press).unwrap();
                assert!(pat.frequency_hz > 0, "{p:?}");
                assert!(!pat.intervals_us.is_empty(), "{p:?}");
                assert!(pat.intervals_us[0] > 0, "{p:?} 必须 mark 开头");
                assert_eq!(
                    pat.intervals_us.len() % 2,
                    0,
                    "{p:?} {press:?} 必须偶数长度"
                );
            }
        }
    }

    #[test]
    fn pcm_has_38khz_carrier_and_silent_spaces() {
        let pattern = Pattern {
            frequency_hz: 38_000,
            intervals_us: vec![1_000, 1_000],
        };
        let pcm = audio::build_pcm(&pattern, 192_000, false).unwrap();
        assert_eq!(pcm.len(), 384);
        let crossings = pcm[..192]
            .windows(2)
            .filter(|w| (w[0] >= 0) != (w[1] >= 0))
            .count();
        assert!((72..=80).contains(&crossings), "过零 {crossings} 次");
        assert!(pcm[192..].iter().all(|s| *s == 0));
    }

    #[test]
    fn pcm_96khz_still_38khz() {
        let pattern = Pattern {
            frequency_hz: 38_000,
            intervals_us: vec![1_000, 1_000],
        };
        let pcm = audio::build_pcm(&pattern, 96_000, false).unwrap();
        assert_eq!(pcm.len(), 192);
        let crossings = pcm[..96]
            .windows(2)
            .filter(|w| (w[0] >= 0) != (w[1] >= 0))
            .count();
        assert!((72..=80).contains(&crossings));
    }

    #[test]
    fn pcm_stereo_is_antiphase() {
        let pattern = Pattern {
            frequency_hz: 38_000,
            intervals_us: vec![1_000, 1_000],
        };
        let pcm = audio::build_pcm(&pattern, 192_000, true).unwrap();
        assert_eq!(pcm.len(), 384 * 2);
        for i in 0..192 {
            assert_eq!(pcm[i * 2 + 1], -pcm[i * 2]);
        }
        for i in 192..384 {
            assert_eq!(pcm[i * 2], 0);
            assert_eq!(pcm[i * 2 + 1], 0);
        }
    }

    #[test]
    fn pcm_rejects_low_sample_rate() {
        let pattern = Pattern {
            frequency_hz: 38_000,
            intervals_us: vec![562, 562],
        };
        assert!(audio::build_pcm(&pattern, 48_000, false).is_err());
    }

    #[test]
    fn pcm_total_samples_match_nec_frame() {
        let p = encode(Protocol::Nec, "00FF12ED", Press::New).unwrap();
        let pcm = audio::build_pcm(&p, 192_000, false).unwrap();
        assert_eq!(pcm.len(), 20_889); // 108800µs × 192kHz / 1e6 = 20889.6
    }

    #[test]
    fn rle_frame_roundtrip() {
        let intervals = vec![9_000, 4_500, 562, 562, 562, 1_687, 108_800];
        let frame = usb::build_rle_frame(38_000, &intervals).unwrap();
        assert_eq!(&frame[..3], &[0x50, 0x49, 0x01]);
        let (freq, decoded) = usb::decode_rle_frame(&frame).unwrap();
        assert_eq!(freq, 38_000);
        assert_eq!(decoded, intervals);
    }

    #[test]
    fn rle_runs_split_above_255() {
        let intervals = vec![562u32; 500];
        let frame = usb::build_rle_frame(38_000, &intervals).unwrap();
        let (_, decoded) = usb::decode_rle_frame(&frame).unwrap();
        assert_eq!(decoded, intervals);
        // 500 = 255 + 245 → payload 2 项 × 4 字节
        assert_eq!(frame.len(), 5 + 8 + 1);
    }

    #[test]
    fn rle_fragments_pad_to_56_bytes() {
        let intervals: Vec<u32> = (0..200).map(|i| 500 + i * 37).collect();
        let frame = usb::build_rle_frame(38_000, &intervals).unwrap();
        assert!(frame.len() > 56);
        let chunks = usb::fragment_frame(&frame, 56).unwrap();
        assert!(chunks.iter().all(|c| c.len() == 56));
        let flat: Vec<u8> = chunks.iter().flatten().copied().collect();
        assert_eq!(&flat[..frame.len()], &frame[..]);
    }

    #[test]
    fn rle_rejects_out_of_range_and_corrupted_frames() {
        // 24 位时长字段溢出必须拒绝（否则静默截断）
        assert!(usb::build_rle_frame(38_000, &[16_777_216]).is_err());
        assert!(usb::build_rle_frame(38_000, &[u32::MAX]).is_err());
        assert!(usb::build_rle_frame(0, &[1_000]).is_err());
        assert!(usb::build_rle_frame(38_000, &[]).is_err());

        let frame = usb::build_rle_frame(38_000, &[9_000, 4_500, 562, 562]).unwrap();
        // 破坏 magic / version / checksum 都必须拒绝
        for idx in [0usize, 1, 2, frame.len() - 1] {
            let mut bad = frame.clone();
            bad[idx] ^= 0xFF;
            assert!(
                usb::decode_rle_frame(&bad).is_err(),
                "改坏字节 {idx} 应被拒绝"
            );
        }
        // 任意分片单独解码不能成功（帧头/校验/对齐校验）
        let chunks = usb::fragment_frame(&frame, 56).unwrap();
        assert_eq!(chunks.len(), 1); // 小帧单片；再构造一个多片帧验证非首片
        let big: Vec<u32> = (0..120).map(|i| 500 + i * 37).collect();
        let big_frame = usb::build_rle_frame(38_000, &big).unwrap();
        let pieces = usb::fragment_frame(&big_frame, 56).unwrap();
        assert!(pieces.len() > 1);
        for piece in &pieces[1..] {
            assert!(usb::decode_rle_frame(piece).is_err());
        }
    }

    #[test]
    fn pcm_uses_pattern_carrier_frequency() {
        let make = |hz: u32| Pattern {
            frequency_hz: hz,
            intervals_us: vec![1_000, 1_000],
        };
        let pcm_38 = audio::build_pcm(&make(38_000), 192_000, false).unwrap();
        let pcm_40 = audio::build_pcm(&make(40_000), 192_000, false).unwrap();
        assert_ne!(pcm_38, pcm_40, "不同载波频率应产生不同 PCM");
        // 40kHz × 1ms × 2 过零 = 80 次，允许 ±4
        let crossings = pcm_40[..192]
            .windows(2)
            .filter(|w| (w[0] >= 0) != (w[1] >= 0))
            .count();
        assert!((76..=84).contains(&crossings), "40kHz 过零 {crossings} 次");
    }

    #[test]
    fn protocol_metadata_is_consistent() {
        for p in Protocol::ALL {
            assert_eq!(Protocol::from_ordinal(p as i32).unwrap(), p);
        }
        assert_eq!(
            Protocol::from_label(Protocol::Nec.label()),
            Some(Protocol::Nec)
        );
        assert_eq!(Protocol::from_label("sony12"), Some(Protocol::Sony12));
        assert_eq!(Protocol::from_label("nope"), None);
        assert!(Protocol::from_ordinal(-1).is_err());
        assert!(Protocol::from_ordinal(99).is_err());
        assert_eq!(Protocol::Nec.repeat_interval_ms(), Some(110));
        assert_eq!(Protocol::Sony12.repeat_interval_ms(), None);
    }

    #[test]
    fn raw_rejects_values_beyond_i32() {
        assert!(encode(Protocol::Raw, "2147483647", Press::New).is_ok());
        assert!(encode(Protocol::Raw, "2147483648", Press::New).is_err());
        assert!(encode(Protocol::Raw, "4294967295", Press::New).is_err());
    }
}
