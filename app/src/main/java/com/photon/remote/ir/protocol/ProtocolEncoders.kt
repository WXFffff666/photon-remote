package com.photon.remote.ir.protocol

import com.photon.remote.ir.core.IrProtocolEncoder
import com.photon.remote.ir.core.ProtocolType
import com.photon.remote.ir.nativecore.RustProtocolEncoder

/**
 * 协议编码器注册表（计划 §3.2 / Todo 9）。
 *
 * 全部 14 种协议的编码器统一注册，供 CodeResolver（Todo 21）按 [ProtocolType] 查找。
 */
object ProtocolEncoders {

    /** 协议类型 → 编码器映射（14 种，含 NEC） */
    val all: Map<ProtocolType, IrProtocolEncoder> = mapOf(
        ProtocolType.NEC to RustProtocolEncoder(NecEncoder),
        ProtocolType.NECX1 to RustProtocolEncoder(Necx1Encoder),
        ProtocolType.NECX2 to RustProtocolEncoder(Necx2Encoder),
        ProtocolType.RC5 to RustProtocolEncoder(Rc5Encoder),
        ProtocolType.RC6 to RustProtocolEncoder(Rc6Encoder),
        ProtocolType.SONY12 to RustProtocolEncoder(Sony12Encoder),
        ProtocolType.SONY15 to RustProtocolEncoder(Sony15Encoder),
        ProtocolType.SONY20 to RustProtocolEncoder(Sony20Encoder),
        ProtocolType.SAMSUNG32 to RustProtocolEncoder(Samsung32Encoder),
        ProtocolType.SHARP to RustProtocolEncoder(SharpEncoder),
        ProtocolType.JVC to RustProtocolEncoder(JvcEncoder),
        ProtocolType.KASEIKYO to RustProtocolEncoder(KaseikyoEncoder),
        ProtocolType.PIONEER to RustProtocolEncoder(PioneerEncoder),
        ProtocolType.RAW to RustProtocolEncoder(RawEncoder),
    )
}
