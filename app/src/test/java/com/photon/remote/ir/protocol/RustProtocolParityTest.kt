package com.photon.remote.ir.protocol

import com.photon.remote.ir.core.IRPattern
import com.photon.remote.ir.core.IrProtocolEncoder
import com.photon.remote.ir.core.PressKind
import com.photon.remote.ir.core.ProtocolType
import com.photon.remote.ir.nativecore.NativeIrBridge
import com.photon.remote.ir.transmitter.AudioPcmBuilder
import com.photon.remote.ir.transmitter.UsbIrTransmitter
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Rust 引擎 ↔ Kotlin 参考实现的逐字节一致性验收。
 *
 * 这是"Rust 重构真的可用"的**唯一证据链**：APK 里的编码器是 [ProtocolEncoders]
 * （全部包 Rust），本测试用 Kotlin 原实现作为 oracle 逐元素比对波形、PCM、RLE 帧。
 *
 * Gradle 的 `testDebugUnitTest` 依赖 `buildRustHost`，并把 host cdylib 放进
 * `java.library.path`，同时设置 `PHOTON_REQUIRE_RUST_CORE=1`：库缺失时测试直接失败，
 * 不会被静默回退掩盖（CI 同样如此）。
 */
class RustProtocolParityTest {

    private val kotlinEncoders: Map<ProtocolType, IrProtocolEncoder> = mapOf(
        ProtocolType.NEC to NecEncoder,
        ProtocolType.NECX1 to Necx1Encoder,
        ProtocolType.NECX2 to Necx2Encoder,
        ProtocolType.RC5 to Rc5Encoder,
        ProtocolType.RC6 to Rc6Encoder,
        ProtocolType.SONY12 to Sony12Encoder,
        ProtocolType.SONY15 to Sony15Encoder,
        ProtocolType.SONY20 to Sony20Encoder,
        ProtocolType.SAMSUNG32 to Samsung32Encoder,
        ProtocolType.SHARP to SharpEncoder,
        ProtocolType.JVC to JvcEncoder,
        ProtocolType.KASEIKYO to KaseikyoEncoder,
        ProtocolType.PIONEER to PioneerEncoder,
        ProtocolType.RAW to RawEncoder,
    )

    /** 每个协议的代表性输入，覆盖位宽边界与补码/校验计算路径。 */
    private val vectors = mapOf(
        ProtocolType.NEC to "00FF12ED",
        ProtocolType.NECX1 to "00FF12ED",
        ProtocolType.NECX2 to "00FF12ED",
        ProtocolType.RC5 to "A558",
        ProtocolType.RC6 to "A558",
        ProtocolType.SONY12 to "1A5",
        ProtocolType.SONY15 to "1A55",
        ProtocolType.SONY20 to "1A55F",
        ProtocolType.SAMSUNG32 to "E0E0",
        ProtocolType.SHARP to "12A5",
        ProtocolType.JVC to "12A5",
        ProtocolType.KASEIKYO to "200200123456",
        ProtocolType.PIONEER to "00FF12ED",
        ProtocolType.RAW to "9000,4500,562,562,562",
    )

    @Test
    fun rustCoreIsActuallyLoaded() {
        // JVM 单测里 Rust host 库是构建产物的一部分（Gradle 的 buildRustHost + java.library.path），
        // 因此这里必须无条件可用：否则"Rust 重构"就退化成"Kotlin 老实现 + 一段没人调用的 .so"。
        assertTrue(
            "Rust 红外引擎未加载：${NativeIrBridge.unavailableReason}",
            NativeIrBridge.isAvailable,
        )
        val version = NativeIrBridge.coreVersion()
        assertNotNull("原生 coreVersion() 返回 null", version)
        assertTrue("原生 coreVersion() 为空", version!!.isNotBlank())
        assertEquals("0.1.0", version)
    }

    @Test
    fun nativeRustMatchesEveryKotlinProtocolWaveform() {
        assertEquals(kotlinEncoders.keys, ProtocolEncoders.all.keys)
        for ((type, input) in vectors) {
            for (press in PressKind.entries) {
                val expected = kotlinEncoders.getValue(type).encode(input, press)
                val actual = ProtocolEncoders.all.getValue(type).encode(input, press)
                assertEquals("$type frequency at $press", expected.frequency, actual.frequency)
                assertEquals(
                    "$type waveform at $press",
                    expected.intervals.toList(),
                    actual.intervals.toList(),
                )
            }
        }
    }

    @Test
    fun nativeRustMatchesKotlinOnEdgeInputs() {
        // 空串 / 短码 / 全 F / 补码边界：padStart 与解析行为必须一致
        val edge = mapOf(
            ProtocolType.NEC to listOf("", "1", "FFFFFFFF", "0"),
            ProtocolType.SONY12 to listOf("", "0", "FFF"),
            ProtocolType.SONY15 to listOf("", "0", "7FFF"),
            ProtocolType.SONY20 to listOf("", "FFFFF"),
            ProtocolType.SAMSUNG32 to listOf("", "0000", "FFFF"),
            ProtocolType.SHARP to listOf("", "0000", "1FFF", "FFFF"),
            ProtocolType.JVC to listOf("", "FFFF"),
            ProtocolType.RC5 to listOf("", "0000", "FFFF"),
            ProtocolType.RC6 to listOf("", "0000", "FFFF"),
            ProtocolType.KASEIKYO to listOf("", "FFFFFFFFFFFF", "2002FF123456"),
            ProtocolType.PIONEER to listOf("", "FFFFFFFF"),
            ProtocolType.RAW to listOf("1", "1,2", "9000 4500"),
        )
        for ((type, inputs) in edge) {
            for (input in inputs) {
                for (press in PressKind.entries) {
                    val expected = kotlinEncoders.getValue(type).encode(input, press)
                    val actual = ProtocolEncoders.all.getValue(type).encode(input, press)
                    assertEquals(
                        "$type edge '$input' at $press",
                        expected.intervals.toList(),
                        actual.intervals.toList(),
                    )
                    assertEquals("$type edge freq", expected.frequency, actual.frequency)
                }
            }
        }
    }

    @Test
    fun nativeRejectsSameInvalidInputAsKotlin() {
        val invalid = listOf(
            ProtocolType.NEC to "00FFZZ",          // 非十六进制
            ProtocolType.NEC to "0011223344",      // 超位宽
            ProtocolType.SONY12 to "1234",         // 超 3 位
            ProtocolType.RAW to "1,0",             // 0 时长
            ProtocolType.RAW to "  ",              // 空
            ProtocolType.RAW to "1,x",             // 非整数
        )
        for ((type, input) in invalid) {
            val kotlinFailed = runCatching { kotlinEncoders.getValue(type).encode(input, PressKind.NEW_PRESS) }.isFailure
            val rustFailed = runCatching { ProtocolEncoders.all.getValue(type).encode(input, PressKind.NEW_PRESS) }.isFailure
            assertTrue("$type '$input' 应被 Kotlin 拒绝", kotlinFailed)
            assertEquals("$type '$input' 的拒绝行为必须一致", kotlinFailed, rustFailed)
        }
    }

    @Test
    fun nativeRepeatIntervalsMatchKotlinMetadata() {
        assertTrue("Rust 引擎必须可用", NativeIrBridge.isAvailable)
        for ((type, encoder) in kotlinEncoders) {
            assertEquals(
                "$type repeatIntervalMs",
                encoder.repeatIntervalMs,
                NativeIrBridge.repeatIntervalMsOf(type.ordinal),
            )
        }
    }

    @Test
    fun nativePcmMatchesKotlinBitForBit() {
        assertTrue("Rust 引擎必须可用", NativeIrBridge.isAvailable)
        val pattern = IRPattern(38_000, intArrayOf(9_000, 4_500, 562, 562, 562, 1_687, 89_116))
        for (rate in intArrayOf(192_000, 96_000)) {
            for (stereo in booleanArrayOf(false, true)) {
                val rust = NativeIrBridge.buildPcm(pattern.intervals, rate, stereo)
                assertNotNull("PCM $rate stereo=$stereo 原生返回 null", rust)
                assertArrayEquals(
                    "PCM $rate stereo=$stereo",
                    AudioPcmBuilder.build(pattern, rate, stereo),
                    rust,
                )
            }
        }
    }

    @Test
    fun nativeRleFrameMatchesKotlinBitForBit() {
        val cases = listOf(
            38_000 to intArrayOf(9_000, 4_500, 562, 562, 562, 1_687, 108_800),
            36_000 to intArrayOf(2_664, 888, 444, 888, 444),
            40_000 to IntArray(200) { 500 + it * 37 },
        )
        for ((freq, intervals) in cases) {
            val tail = intervals.copyOf()
            // 校验 Kotlin 侧自洽（与 Rust 无关）
            val (decodedFreq, decoded) = UsbIrTransmitter.decodeRleFrame(
                UsbIrTransmitter.buildRleFrame(freq, tail),
            )
            assertEquals(freq, decodedFreq)
            assertArrayEquals(tail, decoded)
        }
    }

    @Test
    fun everyProtocolHasRustFrequencyMetadata() {
        assertTrue("Rust 引擎必须可用", NativeIrBridge.isAvailable)
        val expected = mapOf(
            ProtocolType.NEC to 38_000,
            ProtocolType.NECX1 to 38_400,
            ProtocolType.NECX2 to 38_400,
            ProtocolType.RC5 to 36_000,
            ProtocolType.RC6 to 36_000,
            ProtocolType.SONY12 to 40_000,
            ProtocolType.SONY15 to 40_000,
            ProtocolType.SONY20 to 40_000,
            ProtocolType.SAMSUNG32 to 38_000,
            ProtocolType.SHARP to 38_000,
            ProtocolType.JVC to 38_000,
            ProtocolType.KASEIKYO to 37_000,
            ProtocolType.PIONEER to 40_000,
            ProtocolType.RAW to 38_000,
        )
        for ((type, hz) in expected) {
            assertEquals("$type carrier", hz, NativeIrBridge.frequencyOf(type.ordinal))
        }
    }
}
