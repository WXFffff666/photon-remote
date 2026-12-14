# Photon Remote 架构与 Rust 迁移记录

## 一、当前交付状态（2026-12-15，v1.3.1）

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

**JNI 库版本**：`jni = 0.22.4`。0.22 的 `EnvUnowned` / `EnvOutcome` 会把 native 函数体
包进 `catch_unwind`，所以**Rust panic 会变成 Java 异常而不是 abort 进程**。对发码路径来说
这比崩溃安全得多：一次错误的码值不该让整个 App 死掉。错误策略（`NativeErrorPolicy`）
把业务错误映射为 `IllegalArgumentException`、把 JNI 环境故障映射为 `IllegalStateException`，
让 Kotlin 侧能区分"输入不合法"和"原生层坏了"，只在后者回退。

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

### 验证矩阵（全部为本机 + 模拟器实测结果）

| 项目 | 结果 |
|------|------|
| `cargo test`（Rust 单测） | 27 passed, 0 failed |
| `cargo clippy --all-targets -- -D warnings` | 通过 |
| `cargo fmt --check` | 通过 |
| `:app:testDebugUnitTest`（JVM，host 库） | 269 tests, 0 failed |
| `:app:lintDebug` | 通过（0 errors, 10 warnings） |
| `:app:assembleDebug` / `assembleRelease` | 成功（本机 release 为 debug 签名，CI 用 secrets 正式签名） |
| **`connectedDebugAndroidTest`（Android 15 x86_64 模拟器）** | **8 tests, 0 failed（v1.3.0 已跑过；本机无模拟器未重跑）** |
| `tools/verify-release-apk.ps1` | 全部检查通过 |

### 三层验证各自能证明什么

JNI 断链有好几种失败方式，没有任何单层测试能全覆盖，因此分三层：

| 层 | 加载什么 | 能证明 | 证明不了 |
|---|---|---|---|
| `cargo test` | Rust 纯逻辑 | 算法、边界、PANIC 安全 | 任何 JNI 相关的事 |
| `RustProtocolParityTest`（JVM） | **host** 动态库（.dll/.so） | JNI 签名映射正确、Rust 与 Kotlin 逐字节一致、异常能跨边界抛回 | Android ABI、打包、R8、release 优化 |
| `RustEngineInstrumentedTest`（设备） | **APK 内**的 `.so` | 真实 Android 运行时能 `System.loadLibrary`、符号能绑定、release 的 LTO/strip 没把符号干掉 | R8 混淆（instrumented 只跑 debug 变体） |
| `verify-release-apk.ps1` | **release** APK 静态产物 | R8 没改 `NativeIrBridge` 类名/方法名、.so 的 ELF 架构正确、7 个符号在 LTO 后仍导出 | 运行时行为（靠上两层） |

最后两层是互补的：instrumented test 跑不了 release 变体（R8 会裁掉 androidx.test 的运行时依赖，
测试包自身崩溃，得到假的 "0 tests"），所以 release 的完整性用静态校验兜住。

### `RustEngineInstrumentedTest` 覆盖内容

- 原生库在设备上加载成功，`coreVersion()` 返回 `0.1.0`
- 实际 ABI 在 arm64-v8a / armeabi-v7a / x86_64 之内
- 14 协议 × 2 按压语义在设备上全部能出波形
- NEC 帧长精确等于 108800µs / 68 段（release 优化若引入溢出会立刻暴露）
- PCM 在设备上合成，样本数 = 20889
- RLE 帧往返一致
- **非法输入抛 `IllegalArgumentException` 而不是 abort 进程**（验证 jni 0.22 的 panic 边界）

### `verify-release-apk.ps1` 覆盖内容

- APK 内含 arm64-v8a / armeabi-v7a / x86_64 三个 ABI 的 `libphoton_ir_core.so`
- 每个 `.so` 的 ELF `e_machine` 与所在 ABI 目录一致（防止打错架构）
- 每个 `.so` 仍导出全部 7 个 JNI 符号（release 的 `strip=symbols` 之后）
- dex 中 `NativeIrBridge` 类描述符与 7 个 native 方法名完整（R8 改名会让 JNI 静默回退 Kotlin）
- `mapping.txt` 确认该类未被重命名

## 三、真机验收要点

自动化已覆盖软件全链路（含 Android 运行时加载）。**只剩需要物理红外硬件**的项目：

1. 设置页「关于」显示 `红外引擎：Rust core v0.1.0`（若显示回退原因，说明 `.so` 未加载）
2. 内置红外：NEC 电视遥控器按键响应
3. 音频转红外：192kHz 适配器发码，长按重复
4. USB dongle：授权后发码（RLE 帧字节序仍标注 TODO，接收端协议以实测为准）

## 四、签名与升级

- v1.0.0 使用 `CN=Photon Remote`（SHA-256 `c1793fdd…b1030`）签名，原 keystore 不在仓库中。
- v1.1.0 起使用新建的正式签名身份（SHA-256 `50d81aad…45dd`，RSA 4096，有效期 30 年），
  四个 Actions secrets 已配置：`KEYSTORE_BASE64` / `KEYSTORE_PASSWORD` / `KEY_ALIAS` / `KEY_PASSWORD`。
- **签名不同，v1.0.0 → v1.1.0 无法原地升级**，需卸载重装。这是缺失原密钥的必然结果，已在 release notes 中说明。

## 五、v1.3.1 重构补缺记录

- **SONY 波形补零**：`pad_frame` 对删尾协议（SONY 12/15/20）不再追加新的 mark 段，而是把补零并入末段 space（St12 = 26 项、末项 25800µs；15 位 32 项 / 22200；20 位 42 项 / 16200），Kotlin 三个 Sony 编码器同步修改。
- **重复帧偶数长度**：NEC/NECx1/NECx2/JVC 长按重复帧末尾补 1µs 终止 space（`[9000, 2250, 562, 1]`、`[525, 1]`），与 `RawEncoder.TRAIL_SPACE` 一致。
- **Cargo release profile**：迁到根 `Cargo.toml` 并去掉 `panic = "abort"`，保留 LTO / codegen-units=1 / opt-level=z / strip；JNI 0.22 catch_unwind 边界依赖 unwind。
- **USB RLE 帧**：解码校验 magic / version / XOR / 4 字节对齐 / 频率 > 0 / 时长与计数 > 0；构建拒绝 > 0xFFFFFF 时长和 0 频率；分片后逐片解码不会再“成功”。
- **PCM 载波**：`build_pcm` 改用 pattern 的 `frequency_hz`（SONY 40kHz、RC5/RC6 36kHz 等），JNI `nativeBuildPcm` 增加频率参数，Kotlin 回退同步。
- **RAW i32 上界**：Rust `raw()` 拒收 > `i32::MAX`，与 Kotlin `token.toIntOrNull()` 对齐；JNI `read_int_array` 对 <=0 报错而不是钳零。
- **回退路径真比对**：`AudioPcmBuilder.buildKotlin`、`UsbIrTransmitter.buildRleFrameKotlin/decodeRleFrameKotlin` 改为 `internal`，`RustProtocolParityTest` 用 Rust 结果与 Kotlin 回退逐样本/逐字节比较，并补非 38kHz、越界、篡改帧用例。
- **UI / 功能修补**：布局网格 8×6 → 8×15（对齐 `DefaultButtonFactory` 坐标 0..14）；默认模板增加未知/导入按键兜底网格；编辑布局抽屉补全默认键位并在保存时真正写库；首页搜索框输入回写；`hasAnyTransmitter()` 接入遥控器页禁用；音频模式 2LED 联动 `AudioIrTransmitter.stereoMode`；震动开关贯穿 RemoteKey；USB 热插拔权限启动时主动申请；VM 发码路径捕获 `IllegalArgumentException` 按失败处理。
- **CI**：修复 `hashFiles('native/ir-core/Cargo.lock')`（文件在仓库根）和 target 缓存路径；缓存 cargo-ndk；release workflow 增加 lint 与 tag checkout；补 `Upload mapping and native symbols`。
- **MSRV**：`native/ir-core/Cargo.toml` 的 `rust-version` 1.77 → 1.85（jni 0.22 要求 edition 2024）；合并重复的 jni 依赖声明。

## 六、后续可选项（按收益排序）

1. 码库解析器迁 Rust（`IrdbCsvParser` / `LircConfParser` / `FlipperIrParser`）—— 纯文本处理，收益明确
2. RESTORE 模式：把 USB dongle 的接收/学习路径也放进 Rust
3. IREXT 替换：需要完整码库兼容语料，风险最高，暂不动

## 六、本轮新增的验证基建

| 资产 | 作用 |
|------|------|
| `app/src/androidTest/.../RustEngineInstrumentedTest.kt` | 8 个设备端用例，验证 APK 内 `.so` 能加载并算出正确波形 |
| `tools/verify-release-apk.ps1` | release 产物的静态校验：ELF 架构、JNI 符号、R8 是否改名 |
| `tools/smoke.bat` 第 7 步 | 有设备时跑 instrumented test，无设备时跳过并说明 |

CI 已接入：`.github/workflows/ci.yml` 增加 KVM 启用 + `reactivecircus/android-emulator-runner`
跑 `connectedDebugAndroidTest`，并在 `assembleRelease` 后执行 `verify-release-apk.ps1`。

### 一次踩坑记录（值得记住）

一开始想用 `testBuildType = "release"` 让 instrumented test 直接跑 release 变体，结果：

1. `androidx.test` 引用 errorprone 编译期注解，R8 报 Missing class → 加 `testProguardFiles`
2. 加完后 R8 把 `androidx.tracing.Trace` 也裁了 → 运行时 `NoClassDefFoundError`
3. 想关掉测试包 minify，但 AGP 的 androidTest 变体继承被测 buildType 的 minify 设置，
   要绕开得引入额外 flavor，复杂度超过收益

结论：**不跟构建系统对抗**。instrumented test 跑 debug（验证运行时行为），
release 用静态校验（验证产物完整性）。两者拼起来覆盖完整，且都能稳定进 CI。
