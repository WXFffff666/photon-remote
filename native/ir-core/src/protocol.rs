//! 红外协议波形编码（纯逻辑，无 Android / JNI 依赖）。
//!
//! 本模块是 14 种协议的**唯一权威实现**：Kotlin 侧仅保留同构参考实现作为
//! 原生库缺失时的回退，两者由 `RustProtocolParityTest` 逐字节比对。
//!
//! 输出约定：`intervals` 偶数下标为 mark、奇数下标为 space，以 mark 开头。

use std::fmt;

/// 红外协议类型。ordinal 与 Kotlin `ProtocolType` 枚举顺序严格一致。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Protocol {
    Nec = 0,
    Necx1,
    Necx2,
    Rc5,
    Rc6,
    Sony12,
    Sony15,
    Sony20,
    Samsung32,
    Sharp,
    Jvc,
    Kaseikyo,
    Pioneer,
    Raw,
}

/// 按键语义：区分"新按压"与"长按重复"。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    New,
    Repeat,
}

/// 完整波形：载波频率 + mark/space 间隔序列（微秒）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pattern {
    pub frequency_hz: u32,
    pub intervals_us: Vec<u32>,
}

/// 编码错误。`message()` 直接用于 Android 端 `IllegalArgumentException`，
/// 文案与 Kotlin 参考实现保持一致。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncodeError {
    /// 十六进制码长度超过协议位宽
    TooManyDigits { protocol: Protocol, code: String },
    /// 含非十六进制字符
    InvalidHex { code: String },
    /// RAW 码为空
    RawEmpty { code: String },
    /// RAW 码含非整数 token
    RawNotInteger { token: String },
    /// RAW 码含 0 或负数
    RawNotPositive { value: String },
    /// 音频 PCM 参数错误（采样率过低 / 波形非法）
    AudioInvalid { message: String },
    /// USB RLE 帧参数或格式错误
    UsbInvalid { message: String },
    /// JNI 传入的数组/标量参数非法
    InvalidInput { message: String },
    /// 协议序号越界（JNI 传入非法值）
    UnknownProtocol(i32),
}

impl EncodeError {
    /// 与 Kotlin 参考实现一致的中文错误文案。
    pub fn message(&self) -> String {
        match self {
            EncodeError::TooManyDigits { protocol, code } => {
                format!(
                    "{} 码最多 {} 位十六进制: {code}",
                    protocol.label(),
                    protocol.hex_width()
                )
            }
            EncodeError::InvalidHex { code } => format!("非法十六进制: {code}"),
            EncodeError::RawEmpty { code } => format!("RAW 码不能为空: '{code}'"),
            EncodeError::RawNotInteger { token } => {
                format!("RAW 码必须为整数（空格/逗号分隔）: '{token}'")
            }
            EncodeError::RawNotPositive { value } => {
                format!("RAW 码时长必须为正数: {value}")
            }
            EncodeError::AudioInvalid { message } => message.clone(),
            EncodeError::UsbInvalid { message } => message.clone(),
            EncodeError::InvalidInput { message } => message.clone(),
            EncodeError::UnknownProtocol(ordinal) => format!("未知协议序号: {ordinal}"),
        }
    }
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for EncodeError {}

impl Protocol {
    /// 全部协议，按 ordinal 顺序。
    pub const ALL: [Protocol; 14] = [
        Protocol::Nec,
        Protocol::Necx1,
        Protocol::Necx2,
        Protocol::Rc5,
        Protocol::Rc6,
        Protocol::Sony12,
        Protocol::Sony15,
        Protocol::Sony20,
        Protocol::Samsung32,
        Protocol::Sharp,
        Protocol::Jvc,
        Protocol::Kaseikyo,
        Protocol::Pioneer,
        Protocol::Raw,
    ];

    pub fn from_ordinal(ordinal: i32) -> Result<Protocol, EncodeError> {
        usize::try_from(ordinal)
            .ok()
            .and_then(|i| Protocol::ALL.get(i))
            .copied()
            .ok_or(EncodeError::UnknownProtocol(ordinal))
    }

    /// 命令行 / 日志用的稳定名称。
    pub fn label(&self) -> &'static str {
        match self {
            Protocol::Nec => "NEC",
            Protocol::Necx1 => "NECx1",
            Protocol::Necx2 => "NECx2",
            Protocol::Rc5 => "RC5",
            Protocol::Rc6 => "RC6",
            Protocol::Sony12 => "SONY12",
            Protocol::Sony15 => "SONY15",
            Protocol::Sony20 => "SONY20",
            Protocol::Samsung32 => "SAMSUNG32",
            Protocol::Sharp => "SHARP",
            Protocol::Jvc => "JVC",
            Protocol::Kaseikyo => "KASEIKYO",
            Protocol::Pioneer => "PIONEER",
            Protocol::Raw => "RAW",
        }
    }

    pub fn from_label(name: &str) -> Option<Protocol> {
        let wanted = name.trim().to_ascii_uppercase();
        Protocol::ALL
            .into_iter()
            .find(|p| p.label().to_ascii_uppercase() == wanted)
    }

    /// 载波频率（Hz）。
    pub fn carrier_hz(&self) -> u32 {
        match self {
            Protocol::Necx1 | Protocol::Necx2 => 38_400,
            Protocol::Rc5 | Protocol::Rc6 => 36_000,
            Protocol::Sony12 | Protocol::Sony15 | Protocol::Sony20 | Protocol::Pioneer => 40_000,
            Protocol::Kaseikyo => 37_000,
            _ => 38_000,
        }
    }

    /// 输入 hex 码允许的最大字符数（RAW 不适用，返回 0）。
    pub fn hex_width(&self) -> usize {
        match self {
            Protocol::Sony12 => 3,
            Protocol::Sony15 => 4,
            Protocol::Sony20 => 5,
            Protocol::Samsung32 => 4,
            Protocol::Sharp | Protocol::Rc5 | Protocol::Rc6 | Protocol::Jvc => 4,
            Protocol::Kaseikyo => 12,
            Protocol::Pioneer | Protocol::Nec | Protocol::Necx1 | Protocol::Necx2 => 8,
            Protocol::Raw => 0,
        }
    }

    /// 长按重复间隔（毫秒）；None = 用全局默认 250ms。
    pub fn repeat_interval_ms(&self) -> Option<u32> {
        match self {
            Protocol::Nec | Protocol::Necx1 | Protocol::Necx2 | Protocol::Jvc => Some(110),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// 位与波形工具
// ---------------------------------------------------------------------------

fn bits_lsb(v: u64, n: usize) -> impl Iterator<Item = bool> {
    (0..n).map(move |i| (v >> i) & 1 != 0)
}

fn bits_msb(v: u64, n: usize) -> impl Iterator<Item = bool> {
    (0..n).rev().map(move |i| (v >> i) & 1 != 0)
}

/// 追加一个位：mark + (0/1 对应的 space)。
fn push_bit(out: &mut Vec<u32>, mark: u32, zero: u32, one: u32, bit: bool) {
    out.push(mark);
    out.push(if bit { one } else { zero });
}

/// 尾部补零到目标整帧时长（不足则补 0，超长不截断）。
///
/// 波形必须以 space 结尾（偶数长度、mark/space 交替）。若当前序列已经以
/// space 结尾（偶数长度），补零并入最后一段 space；否则（以 mark 结尾）
/// 追加一个新的 space 段。
fn pad_frame(intervals: &mut Vec<u32>, target_us: u32) {
    let used: u32 = intervals.iter().copied().sum();
    let remain = target_us.saturating_sub(used);
    if intervals.len() % 2 == 0 {
        if let Some(last) = intervals.last_mut() {
            *last = last.saturating_add(remain);
        }
    } else {
        intervals.push(remain);
    }
}

/// 解析 hex 码。与 Kotlin `trim().uppercase().padStart(width,'0')` 等价：
/// 空串视作全 0（Kotlin padStart 会产生 "0000…"）。
fn parse_hex(protocol: Protocol, code: &str) -> Result<u64, EncodeError> {
    let trimmed = code.trim();
    let width = protocol.hex_width();
    if trimmed.chars().count() > width {
        return Err(EncodeError::TooManyDigits {
            protocol,
            code: code.to_string(),
        });
    }
    if trimmed.is_empty() {
        return Ok(0);
    }
    if !trimmed.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(EncodeError::InvalidHex {
            code: code.to_string(),
        });
    }
    u64::from_str_radix(trimmed, 16).map_err(|_| EncodeError::InvalidHex {
        code: code.to_string(),
    })
}

// ---------------------------------------------------------------------------
// 各协议实现
// ---------------------------------------------------------------------------

/// NEC / NECx1 / NECx2 共用波形：前导 + 32 位（字节序左→右，字节内 LSB 先发）+ 帧尾 + 补零。
fn nec(v: u64, frequency: u32, leader: u32, double_frame: bool) -> Pattern {
    let mut one = vec![leader, 4_500];
    for byte in 0..4u32 {
        let b = (v >> ((3 - byte) * 8)) & 0xFF;
        for bit in bits_lsb(b, 8) {
            push_bit(&mut one, 562, 562, 1_687, bit);
        }
    }
    one.push(562);
    pad_frame(&mut one, 108_800);
    let intervals = if double_frame {
        [one.clone(), one].concat()
    } else {
        one
    };
    Pattern {
        frequency_hz: frequency,
        intervals_us: intervals,
    }
}

/// SONY 12/15/20：前导 2400/600，位 600/(600|1200)，删尾，补零到 45000。
fn sony(v: u64, bits_count: usize) -> Pattern {
    let mut p = vec![2_400, 600];
    for bit in bits_lsb(v, bits_count) {
        push_bit(&mut p, 600, 600, 1_200, bit);
    }
    pad_frame(&mut p, 45_000);
    Pattern {
        frequency_hz: 40_000,
        intervals_us: p,
    }
}

/// SAMSUNG32：自定义 8 位 + 反码 + 命令 8 位 + 反码，不补零，仅追加 1µs 终止 space。
fn samsung(v: u64) -> Pattern {
    let custom = ((v >> 8) & 0xFF) as u8;
    let command = (v & 0xFF) as u8;
    let mut p = vec![4_500, 4_500];
    for byte in [custom, !custom, command, !command] {
        for bit in bits_lsb(byte as u64, 8) {
            push_bit(&mut p, 550, 550, 1_650, bit);
        }
    }
    p.push(550);
    p.push(1);
    Pattern {
        frequency_hz: 38_000,
        intervals_us: p,
    }
}

/// SHARP：13 位（命令 8 + 地址 5）两段，第二段命令取反，中间 40ms。
fn sharp(v: u64) -> Pattern {
    let address = ((v >> 8) & 0x1F) as u8;
    let command = (v & 0xFF) as u8;
    let mut p = Vec::new();
    for cmd in [command, !command] {
        for bit in bits_lsb(cmd as u64, 8).chain(bits_lsb(address as u64, 5)) {
            push_bit(&mut p, 280, 860, 1_720, bit);
        }
        p.push(280);
        if cmd == command {
            p.push(40_000);
        }
    }
    p.push(1);
    Pattern {
        frequency_hz: 38_000,
        intervals_us: p,
    }
}

/// JVC：8400/4200 前导 + 16 位（整体 LSB 先发）+ 525 帧尾 + 21000 gap。
fn jvc(v: u64) -> Pattern {
    let mut p = vec![8_400, 4_200];
    for bit in bits_lsb(v, 16) {
        push_bit(&mut p, 525, 525, 1_575, bit);
    }
    p.push(525);
    p.push(21_000);
    Pattern {
        frequency_hz: 38_000,
        intervals_us: p,
    }
}

/// KASEIKYO（Panasonic）：48 位帧 = 厂商16 | parity8 | 设备8 | 命令16，整体 LSB 先发。
///
/// parity = XOR(厂商高字节, 厂商低字节)，由编码器计算并覆盖输入 parity 槽位。
fn kaseikyo(v: u64) -> Pattern {
    let vendor = (v >> 32) & 0xFFFF;
    let device = (v >> 16) & 0xFF;
    let command = v & 0xFFFF;
    let parity = ((vendor >> 8) ^ (vendor & 0xFF)) & 0xFF;
    let frame = ((vendor << 32) | (parity << 24) | (device << 16) | command) & 0xFFFF_FFFF_FFFF;
    let mut p = vec![3_456, 1_728];
    for bit in bits_lsb(frame, 48) {
        push_bit(&mut p, 432, 432, 1_296, bit);
    }
    p.push(432);
    p.push(1);
    Pattern {
        frequency_hz: 37_000,
        intervals_us: p,
    }
}

/// PIONEER：8500/4225 + 32 位 + 26000 静默，整帧 ×2。
fn pioneer(v: u64) -> Pattern {
    let mut single = vec![8_500, 4_225];
    for bit in bits_lsb(v, 32) {
        push_bit(&mut single, 500, 500, 1_500, bit);
    }
    single.push(26_000);
    Pattern {
        frequency_hz: 40_000,
        intervals_us: [single.clone(), single].concat(),
    }
}

/// bi-phase 编码器：1 = mark/space，0 = space/mark，相邻同状态段自动合并。
struct Biphase {
    out: Vec<u32>,
    state: bool,
    acc: u32,
}

impl Biphase {
    fn new() -> Self {
        Biphase {
            out: Vec::new(),
            state: true,
            acc: 0,
        }
    }

    fn push(&mut self, next: bool, duration: u32) {
        if self.state == next {
            self.acc += duration;
        } else {
            self.out.push(self.acc);
            self.state = next;
            self.acc = duration;
        }
    }

    fn push_bit(&mut self, bit: bool, unit: u32) {
        if bit {
            self.push(true, unit);
            self.push(false, unit);
        } else {
            self.push(false, unit);
            self.push(true, unit);
        }
    }

    /// 收尾：可选帧尾 mark、若干 trailer 对、可选整帧补零，最后写出累计段。
    fn finish(
        mut self,
        trailer_mark: bool,
        trailer_pairs: usize,
        pad_to: Option<u32>,
        unit: u32,
    ) -> Vec<u32> {
        if trailer_mark {
            self.push(true, unit);
        }
        for _ in 0..trailer_pairs {
            self.push(true, unit);
            self.push(false, unit);
        }
        if let Some(total) = pad_to {
            let used: u32 = self.out.iter().copied().sum::<u32>() + self.acc;
            self.push(false, total.saturating_sub(used));
        }
        self.out.push(self.acc);
        self.out
    }
}

/// RC5：起始 11 + 翻转位 + 地址 5 + 命令 6，889µs bi-phase，补零到 114000。
fn rc5(v: u64, press: Press) -> Pattern {
    let address = ((v >> 8) as u8 >> 3) & 0x1F;
    let command = ((v as u8) >> 2) & 0x3F;
    let mut enc = Biphase::new();
    for bit in [true, true, press == Press::New]
        .into_iter()
        .chain(bits_msb(address as u64, 5))
        .chain(bits_msb(command as u64, 6))
    {
        enc.push_bit(bit, 889);
    }
    let intervals = enc.finish(true, 0, Some(114_000), 889);
    Pattern {
        frequency_hz: 36_000,
        intervals_us: intervals,
    }
}

/// RC6：2664/888 前导 + 起始 1/模式 000/翻转位/地址 8/命令 8，444µs bi-phase，帧尾 3 对。
fn rc6(v: u64, press: Press) -> Pattern {
    let address = (v >> 8) & 0xFF;
    let command = v & 0xFF;
    let mut enc = Biphase::new();
    for bit in [true, false, false, false, press == Press::New]
        .into_iter()
        .chain(bits_msb(address, 8))
        .chain(bits_msb(command, 8))
    {
        enc.push_bit(bit, 444);
    }
    let tail = enc.finish(false, 3, None, 444);
    let mut intervals = vec![2_664, 888];
    intervals.extend(tail);
    Pattern {
        frequency_hz: 36_000,
        intervals_us: intervals,
    }
}

/// RAW：原样输出微秒序列，奇数长度补 1µs 终止 space。
fn raw(code: &str) -> Result<Pattern, EncodeError> {
    let mut p = Vec::new();
    for token in code
        .trim()
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
    {
        let value: i64 = token.parse().map_err(|_| EncodeError::RawNotInteger {
            token: token.to_string(),
        })?;
        if value <= 0 {
            return Err(EncodeError::RawNotPositive {
                value: token.to_string(),
            });
        }
        // 与 Kotlin RawEncoder 的 Int 输入域保持一致：超过 i32::MAX 视为非整数
        if value > i32::MAX as i64 {
            return Err(EncodeError::RawNotInteger {
                token: token.to_string(),
            });
        }
        p.push(value as u32);
    }
    if p.is_empty() {
        return Err(EncodeError::RawEmpty {
            code: code.to_string(),
        });
    }
    if p.len() % 2 == 1 {
        p.push(1);
    }
    Ok(Pattern {
        frequency_hz: 38_000,
        intervals_us: p,
    })
}

// ---------------------------------------------------------------------------
// 公共入口
// ---------------------------------------------------------------------------

/// 协议长按重复帧（NEC 家族 9000/2250+562；JVC 525µs 短爆发）。
///
/// 输出同样遵守“偶数长度、以 space 结尾”约定，末尾补 1µs 终止 space
/// （与 `RawEncoder.TRAIL_SPACE` 一致）。
fn repeat_pattern(protocol: Protocol) -> Option<Pattern> {
    match protocol {
        Protocol::Nec | Protocol::Necx1 | Protocol::Necx2 => Some(Pattern {
            frequency_hz: protocol.carrier_hz(),
            intervals_us: vec![9_000, 2_250, 562, 1],
        }),
        Protocol::Jvc => Some(Pattern {
            frequency_hz: 38_000,
            intervals_us: vec![525, 1],
        }),
        _ => None,
    }
}

/// 编码入口：与 Kotlin `IrProtocolEncoder.encode(hex, press)` 逐字节等价。
pub fn encode(protocol: Protocol, code: &str, press: Press) -> Result<Pattern, EncodeError> {
    if protocol == Protocol::Raw {
        return raw(code);
    }
    if press == Press::Repeat {
        if let Some(p) = repeat_pattern(protocol) {
            return Ok(p);
        }
    }
    let v = parse_hex(protocol, code)?;
    Ok(match protocol {
        Protocol::Nec => nec(v, 38_000, 9_000, false),
        Protocol::Necx1 => nec(v, 38_400, 4_500, false),
        Protocol::Necx2 => nec(v, 38_400, 4_500, true),
        Protocol::Sony12 => sony(v, 12),
        Protocol::Sony15 => sony(v, 15),
        Protocol::Sony20 => sony(v, 20),
        Protocol::Samsung32 => samsung(v),
        Protocol::Sharp => sharp(v),
        Protocol::Jvc => jvc(v),
        Protocol::Kaseikyo => kaseikyo(v),
        Protocol::Pioneer => pioneer(v),
        Protocol::Rc5 => rc5(v, press),
        Protocol::Rc6 => rc6(v, press),
        Protocol::Raw => unreachable!("RAW 已在上方提前返回"),
    })
}
