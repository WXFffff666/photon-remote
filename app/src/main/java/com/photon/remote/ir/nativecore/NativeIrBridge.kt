package com.photon.remote.ir.nativecore

/**
 * Rust 红外引擎的 JNI 入口（`native/ir-core`）。
 *
 * 原生库提供三块能力，与 Kotlin 侧同构实现逐字节等价：
 *  - 14 种协议的波形编码（[encode] / [frequencyOf] / [repeatIntervalMsOf]）
 *  - 音频转红外的 16bit PCM 合成（[buildPcm]）
 *  - USB dongle 的 RLE 帧构造与分片（[buildRleFrame] / [decodeRleFrame]）
 *
 * **加载失败不是致命错误**：所有调用方都保留 Kotlin 回退实现，且
 * [isAvailable] / [unavailableReason] 会暴露真实状态，供诊断页与 CI 断言，
 * 避免"看起来已接入、实际跑的是 Kotlin"的假象。
 */
object NativeIrBridge {

    /** 桌面 JVM 单测 / 诊断用：允许外部显式指定库路径 */
    private const val LIBRARY_NAME = "photon_ir_core"

    /** 原生库是否可用（加载 + 符号可用）。 */
    val isAvailable: Boolean

    /** 不可用原因（可用时为 null），用于设置页诊断信息。 */
    val unavailableReason: String?

    init {
        var loaded = false
        var reason: String? = null
        try {
            System.loadLibrary(LIBRARY_NAME)
            loaded = true
        } catch (t: Throwable) {
            // UnsatisfiedLinkError（缺 .so/.dll）/ NoClassDefFoundError 都归为"未加载"
            reason = "${t.javaClass.simpleName}: ${t.message ?: "无法加载 lib$LIBRARY_NAME"}"
        }
        isAvailable = loaded
        unavailableReason = reason
    }

    /** 核心库版本（`Cargo.toml` 的 version），不可用时返回 "kotlin-fallback"。 */
    fun coreVersion(): String = if (isAvailable) nativeCoreVersion() ?: "unknown" else "kotlin-fallback"

    /**
     * 编码波形；原生实现抛 [IllegalArgumentException] 时返回 null 由调用方决定回退或上抛。
     *
     * @param protocolOrdinal 与 `ProtocolType.ordinal` 一致
     * @param code hex 码串（RAW 为微秒序列）
     * @param repeat 长按重复帧
     */
    fun encode(protocolOrdinal: Int, code: String, repeat: Boolean): IntArray? =
        if (isAvailable) nativeEncode(protocolOrdinal, code, repeat) else null

    /** 载波频率；原生不可用返回 null。 */
    fun frequencyOf(protocolOrdinal: Int): Int? =
        if (isAvailable) nativeFrequency(protocolOrdinal).takeIf { it > 0 } else null

    /** 协议级长按重复间隔（ms）；null = 无覆盖（走全局默认 250ms）。 */
    fun repeatIntervalMsOf(protocolOrdinal: Int): Int? =
        if (isAvailable) nativeRepeatIntervalMs(protocolOrdinal).takeIf { it >= 0 } else null

    /**
     * 合成载波 PCM（载波频率由 pattern.frequency 决定）。
     *
     * @return 16bit PCM；stereo 时左右交错。原生不可用返回 null。
     */
    fun buildPcm(
        intervals: IntArray,
        sampleRateHz: Int,
        stereo: Boolean,
        frequencyHz: Int = 38_000,
    ): ShortArray? =
        if (isAvailable) nativeBuildPcm(intervals, sampleRateHz, stereo, frequencyHz) else null

    /** 构造 USB RLE 帧；原生不可用返回 null。 */
    fun buildRleFrame(frequencyHz: Int, intervals: IntArray): ByteArray? =
        if (isAvailable) nativeBuildRleFrame(frequencyHz, intervals) else null

    /** 解析 RLE 帧 → 首元素为频率，其后为 intervals；原生不可用返回 null。 */
    fun decodeRleFrame(frame: ByteArray): IntArray? =
        if (isAvailable) nativeDecodeRleFrame(frame) else null

    // ---------- JNI 声明（符号名与 native/ir-core/src/jni_bridge.rs 一一对应） ----------

    @JvmStatic
    private external fun nativeEncode(protocolOrdinal: Int, code: String, repeat: Boolean): IntArray?

    @JvmStatic
    private external fun nativeFrequency(protocolOrdinal: Int): Int

    @JvmStatic
    private external fun nativeRepeatIntervalMs(protocolOrdinal: Int): Int

    @JvmStatic
    private external fun nativeBuildPcm(
        intervals: IntArray,
        sampleRateHz: Int,
        stereo: Boolean,
        frequencyHz: Int,
    ): ShortArray?

    @JvmStatic
    private external fun nativeBuildRleFrame(frequencyHz: Int, intervals: IntArray): ByteArray?

    @JvmStatic
    private external fun nativeDecodeRleFrame(frame: ByteArray): IntArray?

    @JvmStatic
    private external fun nativeCoreVersion(): String?
}
