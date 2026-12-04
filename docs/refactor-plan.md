# Photon Remote 架构与 Rust 迁移记录

## 一、当前交付状态（2026-12-04，v1.1.0）

### 已完成：红外引擎 Rust 化

可移植的确定性逻辑全部迁到 `native/ir-core`（Cargo crate），Android 层只保留系统集成。

| 模块 | Rust | Kotlin 角色 |
|------|------|-------------|
| 14 种协议波形编码 | `src/protocol.rs`（唯一权威实现） | 同构参考实现，作原生库缺失回退 + 测试 oracle |
| 音频转红外 PCM 合成 | `src/audio.rs` | 同上 |
| USB dongle RLE 帧构造 / 解析 | `src/usb.rs` | 同上 |
| JNI 适配 | `src/jni_bridge.rs` | `NativeIrBridge` 薄封装 |

**为什么保留双实现**：Kotlin 侧不是"没删干净的遗留"，而是有明确职责的资产 ——
它是逐字节回归基准（没有它无法证明 Rust 波形仍正确），也是原生库加载失败时的发码兜底。
两者由 `RustProtocolParityTest` 强制一致，任何一侧漂移都会让构建失败。

### 仍在 Kotlin 的部分（有意保留）

- Compose UI、导航、Material You 主题
- Room 数据库、DataStore 设置
- Android 系统集成：`ConsumerIrManager`、USB Host API、`AudioTrack`、位置、震动、广播接收器
- IREXT 解码器（`libirdecode.so`，独立许可的原生依赖，未替换）
- 码库导入/导出解析器（Flipper / LIRC / JSON / irdb CSV）—— 候选迁移项，尚未开始

"整个 App 用 Rust 重写"对 Android 应用并不成立：UI 与系统 API 只有 Kotlin/Java 绑定。
本项目的实际目标是把可移植逻辑集中到 Rust，这与原作者的期望一致。

## 二、Rust 引擎构建与验证

### 本机构建

```powershell
# host 库（JVM 单测用）
cd native/ir-core; cargo build --locked --lib

# Android ABI（arm64-v8a / armeabi-v7a / x86_64）→ 自动进 APK 的 jniLibs
cd native/ir-core; cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 -o ../../app/build/rustJniLibs build --locked --release --lib
```

以上两步都已接入 Gradle：

- `:app:buildRustHost` —— 任何 `Test` 任务的前置依赖，产物路径进 `java.library.path`
- `:app:rustAndroidTask` —— `mergeDebugJniLibFolders` / `mergeReleaseJniLibFolders` 的前置依赖

因此 `./gradlew :app:testDebugUnitTest :app:assembleDebug :app:assembleRelease` 一条命令就能完成全链路。

### 验证矩阵（本次实测）

| 项目 | 结果 |
|------|------|
| `cargo test`（Rust 单测） | 24 passed, 0 failed |
| `cargo clippy --all-targets -- -D warnings` | 通过 |
| `cargo fmt --check` | 通过 |
| `:app:testDebugUnitTest` | 39 suites / 267 tests, 0 failed |
| `:app:lintDebug` | 通过 |
| `:app:assembleDebug` | 成功 |
| `:app:assembleRelease` | 成功，v2+v3 签名 |
| APK 内 `libphoton_ir_core.so` | arm64-v8a / armeabi-v7a / x86_64 均在包内 |
| R8 后 JNI 入口保留 | `mapping.txt` 确认 `NativeIrBridge` 未重命名 |

`RustProtocolParityTest` 覆盖的内容：

- 14 种协议 × 2 种按压语义的完整波形逐元素比对
- 边界输入（空串、短码、全 F、超位宽、非十六进制、RAW 非法值）的接受/拒绝行为一致性
- 载波频率与长按重复间隔元数据一致性
- PCM 合成在 192kHz / 96kHz、mono / stereo 下逐样本一致
- RLE 帧在 3 组频率/波形下往返一致

## 三、真机验收要点

自动化测试无法覆盖硬件，下列项目需在设备上确认：

1. 设置页「关于」显示 `红外引擎：Rust core v0.1.0`（若显示回退原因，说明 `.so` 未加载）
2. 内置红外：NEC 电视遥控器按键响应
3. 音频转红外：192kHz 适配器发码，长按重复
4. USB dongle：授权后发码（RLE 帧字节序仍标注 TODO，接收端协议以实测为准）

## 四、签名与升级

- v1.0.0 使用 `CN=Photon Remote`（SHA-256 `c1793fdd…b1030`）签名，原 keystore 不在仓库中。
- v1.1.0 起使用新建的正式签名身份（SHA-256 `50d81aad…45dd`，RSA 4096，有效期 30 年），
  四个 Actions secrets 已配置：`KEYSTORE_BASE64` / `KEYSTORE_PASSWORD` / `KEY_ALIAS` / `KEY_PASSWORD`。
- **签名不同，v1.0.0 → v1.1.0 无法原地升级**，需卸载重装。这是缺失原密钥的必然结果，已在 release notes 中说明。

## 五、后续可选项（按收益排序）

1. 码库解析器迁 Rust（`IrdbCsvParser` / `LircConfParser` / `FlipperIrParser`）—— 纯文本处理，收益明确
2. RESTORE 模式：把 USB dongle 的接收/学习路径也放进 Rust
3. IREXT 替换：需要完整码库兼容语料，风险最高，暂不动
