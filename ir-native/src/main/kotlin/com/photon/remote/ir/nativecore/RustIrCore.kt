package com.photon.remote.ir.nativecore

import com.photon.remote.ir.core.IRPattern
import com.photon.remote.ir.core.IrProtocolEncoder
import com.photon.remote.ir.core.PressKind
import com.photon.remote.ir.core.ProtocolType

/** Protocol encoder backed by the Rust implementation. Android still owns the hardware APIs. */
class RustIrCore(private val protocolType: ProtocolType) : IrProtocolEncoder {
    override val protocol: ProtocolType get() = protocolType
    override val repeatIntervalMs: Int? = when (protocolType) {
        ProtocolType.NEC, ProtocolType.NECX1, ProtocolType.NECX2, ProtocolType.JVC -> 110
        else -> null
    }

    override fun encode(hex: String, press: PressKind): IRPattern {
        require(protocolType in supported) { "Rust encoder does not yet support $protocolType" }
        val timings = RustBridge.encode(protocolType.ordinal, hex, press == PressKind.REPEAT)
        return IRPattern(if (protocolType in sony) 40_000 else 38_000, timings)
    }

    private companion object {
        val sony = setOf(ProtocolType.SONY12, ProtocolType.SONY15, ProtocolType.SONY20)
        val supported = sony + setOf(ProtocolType.NEC, ProtocolType.NECX1, ProtocolType.NECX2,
            ProtocolType.SAMSUNG32, ProtocolType.SHARP, ProtocolType.JVC)
    }
}

private object RustBridge {
    private val loaded = runCatching { System.loadLibrary("photon_ir_core") }.isSuccess

    fun encode(protocolOrdinal: Int, hex: String, repeat: Boolean): IntArray {
        check(loaded) { "Rust IR library is not packaged for this device; use the Kotlin encoder" }
        return nativeEncode(protocolOrdinal, hex, repeat)
    }

    @JvmStatic private external fun nativeEncode(protocolOrdinal: Int, hex: String, repeat: Boolean): IntArray
}
