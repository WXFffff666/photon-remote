//! JNI 适配层。
//!
//! 所有异常都在此边界内转换成 Java 异常，绝不让 panic 穿过 FFI。
//! Java 侧入口：`com.photon.remote.ir.nativecore.NativeIrBridge`。

use jni::objects::{JByteArray, JClass, JIntArray, JString};
use jni::sys::{jboolean, jbyteArray, jint, jintArray, jshortArray, jsize, jstring};
use jni::JNIEnv;

use crate::audio;
use crate::protocol::{self, Press, Protocol};
use crate::usb;

const ILLEGAL_ARGUMENT: &str = "java/lang/IllegalArgumentException";

/// 抛出 `IllegalArgumentException`；抛失败也只能放弃（JVM 已处于异常态）。
fn throw(env: &mut JNIEnv, message: &str) {
    let _ = env.throw_new(ILLEGAL_ARGUMENT, message);
}

fn to_int_array(env: &mut JNIEnv, values: &[u32]) -> jintArray {
    let signed: Vec<jint> = values.iter().map(|v| *v as jint).collect();
    match env.new_int_array(signed.len() as jsize) {
        Ok(array) => {
            if env.set_int_array_region(&array, 0, &signed).is_err() {
                throw(env, "写入 int[] 失败");
                return std::ptr::null_mut();
            }
            array.into_raw()
        }
        Err(_) => {
            throw(env, "分配 int[] 失败");
            std::ptr::null_mut()
        }
    }
}

fn read_int_array(env: &mut JNIEnv, array: &JIntArray) -> Option<Vec<u32>> {
    let len = env.get_array_length(array).ok()? as usize;
    let mut buf = vec![0 as jint; len];
    env.get_int_array_region(array, 0, &mut buf).ok()?;
    // 负数 / 0 在波形语义里非法，统一钳到 0（与 Kotlin 端 require(v > 0) 的边界一致）
    Some(buf.into_iter().map(|v| v.max(0) as u32).collect())
}

/// `encode(protocolOrdinal: Int, code: String, repeat: Boolean): IntArray?`
///
/// 抛 `IllegalArgumentException` 时返回 null（Java 端不应继续使用返回值）。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeEncode(
    mut env: JNIEnv,
    _class: JClass,
    protocol_ordinal: jint,
    code: JString,
    repeat: jboolean,
) -> jintArray {
    let result = (|| -> Result<Vec<u32>, String> {
        let protocol = Protocol::from_ordinal(protocol_ordinal).map_err(|e| e.message())?;
        let code: String = env
            .get_string(&code)
            .map_err(|_| "无法读取 Java 字符串".to_string())?
            .into();
        let press = if repeat != 0 {
            Press::Repeat
        } else {
            Press::New
        };
        protocol::encode(protocol, &code, press)
            .map(|p| p.intervals_us)
            .map_err(|e| e.message())
    })();

    match result {
        Ok(intervals) => to_int_array(&mut env, &intervals),
        Err(message) => {
            throw(&mut env, &message);
            std::ptr::null_mut()
        }
    }
}

/// `frequencyOf(protocolOrdinal: Int): Int` —— 非法序号返回 0。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeFrequency(
    _env: JNIEnv,
    _class: JClass,
    protocol_ordinal: jint,
) -> jint {
    Protocol::from_ordinal(protocol_ordinal)
        .map(|p| p.carrier_hz() as jint)
        .unwrap_or(0)
}

/// `repeatIntervalMsOf(protocolOrdinal: Int): Int` —— -1 表示无协议级覆盖。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeRepeatIntervalMs(
    _env: JNIEnv,
    _class: JClass,
    protocol_ordinal: jint,
) -> jint {
    Protocol::from_ordinal(protocol_ordinal)
        .ok()
        .and_then(|p| p.repeat_interval_ms())
        .map(|v| v as jint)
        .unwrap_or(-1)
}

/// `buildPcm(intervals: IntArray, sampleRateHz: Int, stereo: Boolean): ShortArray?`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildPcm(
    mut env: JNIEnv,
    _class: JClass,
    intervals: JIntArray,
    sample_rate_hz: jint,
    stereo: jboolean,
) -> jshortArray {
    let result = (|| -> Result<Vec<i16>, String> {
        let values = read_int_array(&mut env, &intervals).ok_or("无法读取 intervals 数组")?;
        let pattern = protocol::Pattern {
            frequency_hz: audio::CARRIER_HZ,
            intervals_us: values,
        };
        audio::build_pcm(&pattern, sample_rate_hz.max(0) as u32, stereo != 0)
            .map_err(|e| e.message())
    })();

    match result {
        Ok(samples) => match env.new_short_array(samples.len() as jsize) {
            Ok(array) => {
                if env.set_short_array_region(&array, 0, &samples).is_err() {
                    throw(&mut env, "写入 PCM 数组失败");
                    return std::ptr::null_mut();
                }
                array.into_raw()
            }
            Err(_) => {
                throw(&mut env, "分配 PCM 数组失败");
                std::ptr::null_mut()
            }
        },
        Err(message) => {
            throw(&mut env, &message);
            std::ptr::null_mut()
        }
    }
}

/// `buildRleFrame(frequencyHz: Int, intervals: IntArray): ByteArray?`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeBuildRleFrame(
    mut env: JNIEnv,
    _class: JClass,
    frequency_hz: jint,
    intervals: JIntArray,
) -> jbyteArray {
    let result = (|| -> Result<Vec<u8>, String> {
        let values = read_int_array(&mut env, &intervals).ok_or("无法读取 intervals 数组")?;
        usb::build_rle_frame(frequency_hz.max(0) as u32, &values).map_err(|e| e.message())
    })();

    match result {
        Ok(frame) => {
            let signed: Vec<i8> = frame.iter().map(|b| *b as i8).collect();
            match env.new_byte_array(signed.len() as jsize) {
                Ok(array) => {
                    if env.set_byte_array_region(&array, 0, &signed).is_err() {
                        throw(&mut env, "写入 RLE 帧失败");
                        return std::ptr::null_mut();
                    }
                    array.into_raw()
                }
                Err(_) => {
                    throw(&mut env, "分配 RLE 帧失败");
                    std::ptr::null_mut()
                }
            }
        }
        Err(message) => {
            throw(&mut env, &message);
            std::ptr::null_mut()
        }
    }
}

/// `decodeRleFrame(frame: ByteArray): IntArray?` —— 首元素为频率，其后为 intervals。
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeDecodeRleFrame(
    mut env: JNIEnv,
    _class: JClass,
    frame: JByteArray,
) -> jintArray {
    let result = (|| -> Result<Vec<u32>, String> {
        let len = env
            .get_array_length(&frame)
            .map_err(|_| "无法读取帧长度".to_string())? as usize;
        let mut signed = vec![0i8; len];
        env.get_byte_array_region(&frame, 0, &mut signed)
            .map_err(|_| "无法读取帧内容".to_string())?;
        let bytes: Vec<u8> = signed.into_iter().map(|b| b as u8).collect();
        let (freq, intervals) = usb::decode_rle_frame(&bytes).map_err(|e| e.message())?;
        let mut out = Vec::with_capacity(intervals.len() + 1);
        out.push(freq);
        out.extend(intervals);
        Ok(out)
    })();

    match result {
        Ok(values) => to_int_array(&mut env, &values),
        Err(message) => {
            throw(&mut env, &message);
            std::ptr::null_mut()
        }
    }
}

/// `coreVersion(): String`
#[no_mangle]
pub extern "system" fn Java_com_photon_remote_ir_nativecore_NativeIrBridge_nativeCoreVersion(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    match env.new_string(crate::CORE_VERSION) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
