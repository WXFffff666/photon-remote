//! JNI 适配层（jni 0.22 的 `EnvUnowned` / `EnvOutcome` 模型）。
//!
//! 相比 0.21 的裸 `JNIEnv`，0.22 的 `with_env(...).resolve_with::<Policy, _>()` 会用
//! `catch_unwind` 包住整个 native 函数体：**Rust panic 不再 abort 进程**，而是转换成
//! 带原始消息的 Java 异常。对红外发码这种"错一个码就白按一次"的路径，这比崩溃安全得多。
//!
//! 错误策略用自定义 [`IllegalArgumentPolicy`]：业务错误抛
//! `IllegalArgumentException`（与 Kotlin 参考实现一致），并保留原始中文文案。
//!
//! Java 侧入口：`com.photon.remote.ir.nativecore.NativeIrBridge`。

use std::any::Any;

use jni::errors::{Error as JniError, ErrorPolicy};
use jni::objects::{JByteArray, JClass, JIntArray, JShortArray, JString};
use jni::strings::JNIString;
use jni::sys::{jboolean, jbyteArray, jint, jintArray, jshortArray, jstring};
use jni::{Env, EnvUnowned};

use crate::audio;
use crate::protocol::{self, Press, Protocol};
use crate::usb;

// ---------------------------------------------------------------------------
// 错误策略
// ---------------------------------------------------------------------------

/// 业务错误 → `IllegalArgumentException`；panic → `IllegalStateException`。
///
/// 两者都返回类型默认值（null 引用 / 0），因为异常已挂起，Java 端会先看到异常。
#[derive(Debug, Default)]
pub struct NativeErrorPolicy;

/// 本库 JNI 边界上可能出现的错误类型。
#[derive(Debug)]
pub enum NativeError {
    /// 协议编码失败（码串非法、位宽超限、RAW 为空等）
    Encode(protocol::EncodeError),
    /// 数组 / 引用读写失败
    Jni(JniError),
}

impl std::fmt::Display for NativeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeError::Encode(e) => f.write_str(&e.message()),
            NativeError::Jni(e) => write!(f, "JNI 调用失败: {e}"),
        }
    }
}

impl std::error::Error for NativeError {}

impl From<protocol::EncodeError> for NativeError {
    fn from(e: protocol::EncodeError) -> Self {
        NativeError::Encode(e)
    }
}

impl From<JniError> for NativeError {
    fn from(e: JniError) -> Self {
        NativeError::Jni(e)
    }
}

impl<T: Default> ErrorPolicy<T, NativeError> for NativeErrorPolicy {
    type Captures<'unowned_env_local: 'native_method, 'native_method> = ();

    fn on_error<'a: 'm, 'm>(
        env: &mut Env<'a>,
        _cap: &mut Self::Captures<'a, 'm>,
        err: NativeError,
    ) -> jni::errors::Result<T> {
        // 0.22：exception_check() 直接返回 bool（0.21 是 Result）
        if env.exception_check() {
            return Ok(T::default());
        }
        let msg = err.to_string();
        // 业务错误是调用方输入问题 → IllegalArgumentException；
        // JNI 自身故障是环境问题 → IllegalStateException。区分开，方便 Java 端决定是否回退。
        let class = match err {
            NativeError::Encode(_) => "java/lang/IllegalArgumentException",
            _ => "java/lang/IllegalStateException",
        };
        let _ = throw(env, class, &msg);
        Ok(T::default())
    }

    fn on_panic<'a: 'm, 'm>(
        env: &mut Env<'a>,
        _cap: &mut Self::Captures<'a, 'm>,
        payload: Box<dyn Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        let detail = match payload.downcast::<&'static str>() {
            Ok(s) => (*s).to_string(),
            Err(payload) => {
                // drop(panic payload) 自身可能再 panic，兜住并泄漏，避免二次崩溃
                if let Err(second) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(payload)))
                {
                    std::mem::forget(second);
                }
                "non-string panic payload".to_string()
            }
        };
        if !env.exception_check() {
            let _ = throw(
                env,
                "java/lang/IllegalStateException",
                &format!("Rust panic in IR core: {detail}"),
            );
        }
        Ok(T::default())
    }
}

/// 抛异常的统一入口。
///
/// 0.22 的 `throw_new` 要求消息为 `AsRef<JNIStr>`（MUTF-8），不能直接传 `&str`/`String`，
/// 因此这里显式转一次 `JNIString`。消息含 NUL 时剔除（JNI 字符串不能带 NUL）。
fn throw(env: &mut Env, class: &str, message: &str) -> jni::errors::Result<()> {
    let sanitized: String = message.chars().filter(|c| *c != '\0').collect();
    env.throw_new(JNIString::from(class), JNIString::from(sanitized.as_str()))
}

// ---------------------------------------------------------------------------
// 工具
// ---------------------------------------------------------------------------

fn read_int_array(env: &Env, array: &JIntArray) -> Result<Vec<u32>, NativeError> {
    let len = array.len(env)?;
    let mut buf = vec![0 as jint; len];
    array.get_region(env, 0, &mut buf)?;
    // 负数 / 0 在波形语义里非法：拒绝而不是静默钳零（与 Kotlin 端 require(v > 0) 一致）
    let mut out = Vec::with_capacity(buf.len());
    for v in buf {
        if v <= 0 {
            return Err(NativeError::Encode(protocol::EncodeError::InvalidInput {
                message: format!("波形时长必须为正数: {v}"),
            }));
        }
        out.push(v as u32);
    }
    Ok(out)
}

fn to_int_array(env: &mut Env, values: &[u32]) -> Result<jintArray, NativeError> {
    let signed: Vec<jint> = values.iter().map(|v| *v as jint).collect();
    let array = JIntArray::new(env, signed.len())?;
    array.set_region(env, 0, &signed)?;
    Ok(array.into_raw())
}

fn to_short_array(env: &mut Env, values: &[i16]) -> Result<jshortArray, NativeError> {
    let array = JShortArray::new(env, values.len())?;
    array.set_region(env, 0, values)?;
    Ok(array.into_raw())
}

fn to_byte_array(env: &mut Env, values: &[u8]) -> Result<jbyteArray, NativeError> {
    let signed: Vec<i8> = values.iter().map(|b| *b as i8).collect();
    let array = JByteArray::new(env, signed.len())?;
    array.set_region(env, 0, &signed)?;
    Ok(array.into_raw())
}

// ---------------------------------------------------------------------------
// JNI 导出
// ---------------------------------------------------------------------------

/// `encode(protocolOrdinal: Int, code: String, repeat: Boolean): IntArray?`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeEncode<'local>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    protocol_ordinal: jint,
    code: JString<'local>,
    repeat: jboolean,
) -> jintArray {
    unowned
        .with_env(|env| -> Result<jintArray, NativeError> {
            let protocol = Protocol::from_ordinal(protocol_ordinal)?;
            let code_str = code.try_to_string(env)?;
            let press = if repeat { Press::Repeat } else { Press::New };
            let pattern = protocol::encode(protocol, &code_str, press)?;
            to_int_array(env, &pattern.intervals_us)
        })
        .resolve_with::<NativeErrorPolicy, _>(|| ())
}

/// `frequencyOf(protocolOrdinal: Int): Int` —— 非法序号返回 0。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeFrequency(
    _unowned: EnvUnowned,
    _class: JClass,
    protocol_ordinal: jint,
) -> jint {
    // 纯查表，无 JNI 调用，不需要 Env：不 panic、不分配
    Protocol::from_ordinal(protocol_ordinal)
        .map(|p| p.carrier_hz() as jint)
        .unwrap_or(0)
}

/// `repeatIntervalMsOf(protocolOrdinal: Int): Int` —— -1 表示无协议级覆盖。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeRepeatIntervalMs(
    _unowned: EnvUnowned,
    _class: JClass,
    protocol_ordinal: jint,
) -> jint {
    Protocol::from_ordinal(protocol_ordinal)
        .ok()
        .and_then(|p| p.repeat_interval_ms())
        .map(|v| v as jint)
        .unwrap_or(-1)
}

/// `buildPcm(intervals: IntArray, sampleRateHz: Int, stereo: Boolean, frequencyHz: Int): ShortArray?`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildPcm<
    'local,
>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    intervals: JIntArray<'local>,
    sample_rate_hz: jint,
    stereo: jboolean,
    frequency_hz: jint,
) -> jshortArray {
    unowned
        .with_env(|env| -> Result<jshortArray, NativeError> {
            let values = read_int_array(env, &intervals)?;
            if sample_rate_hz <= 0 {
                return Err(NativeError::Encode(protocol::EncodeError::InvalidInput {
                    message: format!("采样率必须为正数: {sample_rate_hz}"),
                }));
            }
            if frequency_hz <= 0 {
                return Err(NativeError::Encode(protocol::EncodeError::InvalidInput {
                    message: format!("载波频率必须为正数: {frequency_hz}"),
                }));
            }
            let pattern = protocol::Pattern {
                frequency_hz: frequency_hz as u32,
                intervals_us: values,
            };
            let samples = audio::build_pcm(&pattern, sample_rate_hz as u32, stereo)?;
            to_short_array(env, &samples)
        })
        .resolve_with::<NativeErrorPolicy, _>(|| ())
}

/// `buildRleFrame(frequencyHz: Int, intervals: IntArray): ByteArray?`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildRleFrame<
    'local,
>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    frequency_hz: jint,
    intervals: JIntArray<'local>,
) -> jbyteArray {
    unowned
        .with_env(|env| -> Result<jbyteArray, NativeError> {
            let values = read_int_array(env, &intervals)?;
            if frequency_hz <= 0 {
                return Err(NativeError::Encode(protocol::EncodeError::InvalidInput {
                    message: format!("频率必须为正数: {frequency_hz}"),
                }));
            }
            let frame = usb::build_rle_frame(frequency_hz as u32, &values)?;
            to_byte_array(env, &frame)
        })
        .resolve_with::<NativeErrorPolicy, _>(|| ())
}

/// `decodeRleFrame(frame: ByteArray): IntArray?` —— 首元素为频率，其后为 intervals。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeDecodeRleFrame<
    'local,
>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    frame: JByteArray<'local>,
) -> jintArray {
    unowned
        .with_env(|env| -> Result<jintArray, NativeError> {
            let len = frame.len(env)?;
            let mut signed = vec![0i8; len];
            frame.get_region(env, 0, &mut signed)?;
            let bytes: Vec<u8> = signed.into_iter().map(|b| b as u8).collect();
            let (freq, intervals) = usb::decode_rle_frame(&bytes)?;
            let mut out = Vec::with_capacity(intervals.len() + 1);
            out.push(freq);
            out.extend(intervals);
            to_int_array(env, &out)
        })
        .resolve_with::<NativeErrorPolicy, _>(|| ())
}

/// `coreVersion(): String`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeCoreVersion<
    'local,
>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> jstring {
    unowned
        .with_env(|env| -> Result<jstring, NativeError> {
            let s = env.new_string(crate::CORE_VERSION)?;
            Ok(s.into_raw())
        })
        .resolve_with::<NativeErrorPolicy, _>(|| ())
}
