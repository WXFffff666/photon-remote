package com.photon.remote.ir.nativecore

import com.photon.remote.ir.core.IRPattern
import com.photon.remote.ir.core.IrProtocolEncoder
import com.photon.remote.ir.core.PressKind
import com.photon.remote.ir.core.ProtocolType

/**
 * 用 Rust 引擎编码波形，Kotlin 实现作为回退与对照基准。
 *
 * 行为契约（由 `RustProtocolParityTest` 断言）：
 *  - 原生可用时输出必须与 [fallback] **逐元素完全一致**（频率 + intervals）
 *  - 原生不可用（库缺失 / ABI 不匹配 / 加载被拒）时静默回退，功能不降级
 *  - 原生抛 [IllegalArgumentException] 表示输入非法，直接上抛，**不**用 Kotlin 兜底掩盖
 *
 * 之所以保留 Kotlin 实现：一方面它是离线可信基准（原生库缺失也能发码），
 * 另一方面它是回归测试的 oracle —— 没有它就无法证明 Rust 波形"仍然正确"。
 */
class RustProtocolEncoder(private val fallback: IrProtocolEncoder) : IrProtocolEncoder {

    override val protocol: ProtocolType get() = fallback.protocol

    /**
     * 重复间隔也由 Rust 元数据提供，保证协议参数只有一处权威来源。
     * 原生不可用时回退到 Kotlin 常量。
     */
    override val repeatIntervalMs: Int?
        get() = NativeIrBridge.repeatIntervalMsOf(protocol.ordinal) ?: fallback.repeatIntervalMs

    override fun encode(hex: String, press: PressKind): IRPattern {
        if (!NativeIrBridge.isAvailable) return fallback.encode(hex, press)

        // 原生实现抛 IllegalArgumentException 时直接传播：
        // 说明输入确实非法，用 Kotlin 的结果掩盖会让错误输入静默变成另一种波形
        val timings = NativeIrBridge.encode(protocol.ordinal, hex, press == PressKind.REPEAT)
            ?: return fallback.encode(hex, press)
        val frequency = NativeIrBridge.frequencyOf(protocol.ordinal)
            ?: fallback.encode(hex, press).frequency
        return IRPattern(frequency, timings)
    }
}
