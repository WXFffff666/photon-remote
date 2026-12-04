package com.photon.remote.ir

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.photon.remote.ir.core.PressKind
import com.photon.remote.ir.core.ProtocolType
import com.photon.remote.ir.nativecore.NativeIrBridge
import com.photon.remote.ir.protocol.ProtocolEncoders
import com.photon.remote.ir.transmitter.AudioPcmBuilder
import com.photon.remote.ir.transmitter.UsbIrTransmitter
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * 设备上的 Rust 引擎验收（instrumented test）。
 *
 * 与 `test/` 下的 `RustProtocolParityTest` 分工：
 *  - JVM 测试加载 **host** 动态库（Windows dll / Linux so），验证算法正确
 *  - 本测试加载 **APK 内** 的 Android ABI `.so`，验证「打包 + 加载 + JNI 符号 + 优化后的
 *    release 构建」这条链路在真实 Android 运行时上成立
 *
 * 后者无法被前者替代：ABI 不匹配、`extractNativeLibs`、R8 改名、release 的 LTO/strip
 * 任何一环出问题，JVM 测试都仍然是绿的。
 */
@RunWith(AndroidJUnit4::class)
class RustEngineInstrumentedTest {

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun nativeLibraryLoadsOnDevice() {
        assertTrue(
            "APK 内的 libphoton_ir_core.so 未能加载：${NativeIrBridge.unavailableReason}",
            NativeIrBridge.isAvailable,
        )
        assertEquals("0.1.0", NativeIrBridge.coreVersion())
    }

    @Test
    fun deviceAbiIsExpected() {
        // 记录实际 ABI，便于排查"某架构上库没打进去"
        val abi = android.os.Build.SUPPORTED_ABIS.firstOrNull() ?: "unknown"
        assertTrue("未预期的 ABI: $abi", abi in setOf("x86_64", "arm64-v8a", "armeabi-v7a"))
    }

    @Test
    fun allProtocolsEncodeOnDevice() {
        val vectors = mapOf(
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
            ProtocolType.RAW to "9000,4500,562,562",
        )
        for ((type, code) in vectors) {
            for (press in PressKind.entries) {
                val pattern = ProtocolEncoders.all.getValue(type).encode(code, press)
                assertTrue("$type 在 $press 下波形为空", pattern.intervals.isNotEmpty())
                assertTrue("$type 频率异常: ${pattern.frequency}", pattern.frequency > 0)
                // 偶数下标为 mark：首发必须是 mark
                assertTrue("$type 未以 mark 开头", pattern.intervals[0] > 0)
            }
        }
    }

    @Test
    fun necFrameLengthIsStableOnDevice() {
        // 具体数值断言：release 构建若被错误优化（如 u32 溢出回绕）会立刻暴露
        val p = ProtocolEncoders.all.getValue(ProtocolType.NEC).encode("00FF12ED", PressKind.NEW_PRESS)
        assertEquals(38_000, p.frequency)
        assertEquals(108_800, p.intervals.sum())
        assertEquals(listOf(9_000, 4_500), p.intervals.take(2))
        assertEquals(68, p.intervals.size)
    }

    @Test
    fun pcmSynthesisWorksOnDevice() {
        val pattern = ProtocolEncoders.all.getValue(ProtocolType.NEC)
            .encode("00FF12ED", PressKind.NEW_PRESS)
        val pcm = AudioPcmBuilder.build(pattern, 192_000, stereo = false)
        assertEquals(20_889, pcm.size)   // 108800µs × 192kHz / 1e6
        assertTrue("mark 段应含载波", pcm.take(100).any { it != 0.toShort() })
    }

    @Test
    fun rleFrameRoundTripsOnDevice() {
        val intervals = intArrayOf(9_000, 4_500, 562, 562, 562, 1_687, 108_800)
        val frame = UsbIrTransmitter.buildRleFrame(38_000, intervals)
        val (freq, decoded) = UsbIrTransmitter.decodeRleFrame(frame)
        assertEquals(38_000, freq)
        assertArrayEquals(intervals, decoded)
    }

    @Test
    fun invalidInputRaisesIllegalArgumentOnDevice() {
        // JNI 边界抛的异常必须能被 Java 捕获（不能是 abort / SIGABRT）
        val thrown = runCatching {
            ProtocolEncoders.all.getValue(ProtocolType.NEC).encode("ZZZZZZZZ", PressKind.NEW_PRESS)
        }.exceptionOrNull()
        assertNotNull("非法码串应抛异常", thrown)
        assertTrue(
            "应抛 IllegalArgumentException，实际: ${thrown!!.javaClass.name}",
            thrown is IllegalArgumentException,
        )
    }

    @Test
    fun bridgeIsNotFallingBackToKotlin() {
        // 若 R8 改了类名或方法名，这里会变成 false / null
        assertTrue(NativeIrBridge.isAvailable)
        assertNotNull(NativeIrBridge.encode(ProtocolType.NEC.ordinal, "00FF12ED", false))
        assertEquals(38_400, NativeIrBridge.frequencyOf(ProtocolType.NECX2.ordinal))
        assertEquals(110, NativeIrBridge.repeatIntervalMsOf(ProtocolType.NEC.ordinal))
        assertEquals(null, NativeIrBridge.repeatIntervalMsOf(ProtocolType.SONY12.ordinal))
    }
}
