# Photon Remote（光子遥控）

[正式 v1.3.3 APK 核心流程复验](docs/RELEASE-AUDIT-2027-01-01.md)

> **v1.3.3 · 宏执行可靠性维护**（2027-01-01）：每步红外发送失败时真实显示失败并停止后续步骤；取消尚未开始的排队发送；停止后重新执行不会被旧协程覆盖状态。已开始发射的物理信号无法撤回，但仍保持发送队列串行。

> **v1.3.2 · 备份恢复可靠性维护**（2027-01-01）：JSON 备份全量替换改为 Room 单事务；导入失败或取消时自动回滚，原设备、按键及宏不会因中途失败丢失。拒绝错误格式/重复 ID/全损坏备份；宏步骤按设备与按键成对重映射，避免串设备。文件读取移出主线程，防重复确认。保持原遥控功能、码库及数据库版本不变。维护同时修复 CI/Release 的 cargo-ndk 缓存冲突，并在发布前校验历史 APK 签名证书指纹（如未来有正式密钥轮换，须同步更新该门禁）。

> 一款安卓万能红外遥控器 App。把电视、机顶盒、空调、风扇等家电装进你的手机里，中国市场优先，界面现代、简洁、快速上手。

<div align="center">

[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Android](https://img.shields.io/badge/Android-7.0%2B-brightgreen.svg)](app/build.gradle.kts)
[![Kotlin](https://img.shields.io/badge/Kotlin-2.1.20-purple.svg)](gradle/libs.versions.toml)
[![Rust](https://img.shields.io/badge/Core-Rust-orange.svg)](native/ir-core)
[![Compose](https://img.shields.io/badge/UI-Compose%20M3-blue.svg)](gradle/libs.versions.toml)
[![CI](https://github.com/WXFffff666/photon-remote/actions/workflows/ci.yml/badge.svg)](https://github.com/WXFffff666/photon-remote/actions/workflows/ci.yml)
[![Release](https://github.com/WXFffff666/photon-remote/actions/workflows/release.yml/badge.svg)](https://github.com/WXFffff666/photon-remote/actions/workflows/release.yml)

</div>

---

## 目录

- [功能特性](#功能特性)
- [技术栈](#技术栈)
- [截图](#截图)
- [开发状态](#开发状态)
- [快速上手 / 演示指南](#快速上手--演示指南)
- [构建说明](#构建说明)
- [架构简述](#架构简述)
- [Rust 红外引擎](#rust-红外引擎)
- [码库与许可声明](#码库与许可声明)
- [许可证](#许可证)
- [免责声明](#免责声明)

---

## 功能特性

### P0 · 核心功能

- **红外检测与发射**：启动即检测设备红外能力（`ConsumerIrManager`），无红外手机可降级走 USB 或音频路径，绝不崩溃。
- **多路径自动路由**：发射路径按「USB 红外 > 内置红外 > 音频转红外」自动选择，也可在设置中手动指定。
- **8 类设备分类**：电视、机顶盒、空调、风扇、投影仪、音响、净化器、其他。
- **添加设备向导**：分步引导「设备类型 → 品牌 → 型号/码组 → 一键测试 → 命名保存」。
- **机顶盒省市区运营商三级筛选**：省份 → 城市 → 运营商（中国移动 / 中国联通 / 中国电信 / 中国广电），数据来自 IREXT 索引。
- **遥控器主界面**：醒目电源键、中央方向键（D-pad）、音量/频道列、可折叠展开的数字键盘、返回/菜单/输入源按键。
- **按压反馈**：按键按压动画、轻震动反馈、长按连发（NEC 家族与 JVC 按协议短重复帧节奏，其余按 250ms）。
- **14 种红外协议编码器**：NEC / NECx1 / NECx2 / RC5 / RC6 / SONY12 / SONY15 / SONY20 / SAMSUNG32 / SHARP / JVC / KASEIKYO / PIONEER / RAW，由 Rust 引擎统一实现（前导、位序、帧尾、补零、长按重复帧），每种协议均有完整波形单元测试，且与 Kotlin 参考实现逐字节比对。
- **IREXT 离线码库**：JNI 解码，覆盖国内机顶盒、空调等全品类二进制码库，完全离线内置，不依赖网络。
- **自定义布局编辑**：8×15 网格画布，长按拖拽移动、缩放（colSpan/rowSpan）、圆形与圆角矩形切换、从按键抽屉添加按键，保存为自定义布局。
- **主题**：Material You 动态取色（Android 12+）、深浅色切换、自定义强调色（8 选 1）。

### P1 · 进阶功能

- **空调控制面板**：大温度数字 + −/+ 步进、制冷/制热/自动/送风/除湿模式、风速、扫风开关；温度范围、模式、风速、扫风能力从码库动态读取，AC 状态重启后自动恢复。
- **宏**：把多个设备的多步按键串成一条宏，顺序执行、可调步间延迟、可中途停止。
- **暴力找码**：协议 + hex 前缀约束，自动迭代发码，设备响应即保存为按键。
- **导入导出**：
  - 导入 Flipper `.ir` 文件（raw 与 parsed 两种类型）；
  - 导入 LIRC `.conf` 文件（按键名与协议自动映射）；
  - 导出 / 导入 JSON 全量备份（设备 + 按键 + 宏），逐记录校验，坏记录跳过不中断。
- **无红外扩展**：
  - USB 红外外设（VID `0x10C4` / `0x045E`，PID `0x8468`，RLE 帧收发，热插拔重连）；
  - 音频转红外适配器（AudioTrack 192kHz 合成 38kHz 载波，96kHz 回退，支持 mono 1-LED 与 stereo anti-phase 2-LED）。
- **发送调度器**：所有红外发送与 IREXT 解码经单线程队列串行执行，杜绝并发错码，NEC 长帧不阻塞主线程。

### P2 · 锦上添花

- **收藏**：设备收藏置顶分组显示，排序可拖拽并持久化。
- **纯黑 AMOLED 主题**：暗色模式下可开启纯黑变体。
- **桌面快捷方式**：长按设备卡片「添加到桌面」，一键直达遥控器页（ShortcutManagerCompat，兼容 API 24+）。
- **平板双栏适配**：≥840dp 宽屏下首页左右分栏（左列表右遥控器），遥控器居中 640dp 不拉伸；手机/平板自适应 WindowSizeClass。

---

## 技术栈

| 层面 | 技术 | 版本 / 说明 |
|---|---|---|
| 语言 | Kotlin | 2.1.20 |
| UI | Jetpack Compose + Material 3 | BOM 2025.06.01，动态取色 + 深浅色 + 纯黑 + 强调色 |
| 自适应 | material3-adaptive-navigation-suite / adaptive | 手机 Compact 与平板 Expanded 双形态 |
| 数据库 | Room | 2.7.1，设备 / 按键 / 宏三表 |
| 设置存储 | DataStore Preferences | 1.1.4 |
| 序列化 | kotlinx.serialization | 1.8.1（按钮动作 / 布局 / 备份） |
| 导航 | Navigation Compose | 2.9.0 |
| 内置红外 | android.hardware.ConsumerIrManager | 系统红外发射 |
| 红外引擎 | Rust（`native/ir-core`） | 协议波形 / PCM 合成 / USB RLE 帧，JNI 接入 |
| 码库解码 | IREXT | MIT，JNI 离线解码二进制码库 |
| 码库数据 | irdb | 宽松许可，精选 CSV 离线打包 |
| 构建 | AGP / Gradle wrapper | 8.9.1 / 8.14 |
| 测试 | JUnit 4 + Mockito + Robolectric + AndroidX Test | 协议波形 / PCM / RLE / 仓储 / 调度器 / 序列化 + 设备端 JNI 加载验证 |

> 版本以 `gradle/libs.versions.toml` 与 `app/build.gradle.kts` 为唯一来源。

---

## 截图

> 以下均为真机流程实拍（Android 15 x86_64 模拟器，v1.3.0 release 构建）。
> 添加设备 → 选型号 → 测试发码 → 保存 → 遥控器 → 编辑布局，全流程可复现。

| 首页（空态） | 添加设备向导 | 测试遥控器 |
|---|---|---|
| ![首页空态](docs/screenshots/home-empty.png) | ![选择设备类型](docs/screenshots/add-device.png) | ![测试发码](docs/screenshots/test-remote.png) |

**遥控器主界面**（电源 / 静音 / D-pad / 返回 / 菜单 / 输入源 / 音量 / 频道 / 数字键盘）：

![遥控器主界面](docs/screenshots/remote-screen.png)

**自定义布局编辑器**（电源与静音分列两端，D-pad 十字居中，音量/频道分列，数字键三列）：

![布局编辑器](docs/screenshots/layout-editor.png)

---

## 开发状态

| 模块 | 状态 |
|---|---|
| 工程骨架（Gradle / Manifest / 主题 / 导航） | ✅ 已完成 |
| 数据层（Room 三表 / DataStore / Repository / 序列化） | ✅ 已完成 |
| 红外核心（14 种协议编码器 / 内置 / USB / 音频发射器 / 调度器） | ✅ 已完成 |
| **红外引擎 Rust 化（协议 / PCM / USB RLE + JNI + ABI 打包）** | ✅ 已完成 |
| IREXT JNI 解码桥 + 空调状态机 | ✅ 已完成 |
| 离线码库资产（IREXT 索引 + 二进制 1.76MB + irdb 精选 CSV） | ✅ 已完成 |
| 单元测试 | ✅ 269 个 JVM 测试 + 8 个设备端测试（Rust 27 个单测） |
| UI 页面（首页 / 向导 / 遥控器 / 空调 / 宏 / 设置等） | ✅ 已完成 |

---

## 快速上手 / 演示指南

> 3 步即可完成一次演示：**添加电视 → 测试发码 → 宏联动**。新装机 2 分钟内可走完前两步；本应用**未预置演示设备**（尊重真实使用习惯，避免误导），演示前现场添加即可，全程离线可用。

### 第 1 步：添加电视（≤2 分钟）

1. 首页点右下角 **「＋ 添加遥控器」**（首次启动为空状态引导页，同样入口）；
2. 向导第 1 步选 **「电视」** → 第 2 步选品牌（如「小米」「海信」等，支持搜索框过滤）；
3. 第 3 步在型号/码组列表选一个，进入 **测试页**；
4. 点击大 **「电源」测试键**，对着电视接收窗观察是否响应——响应即点「保存并命名」，不响应则点「换一个码组」重试；
5. 保存后首页出现设备卡片，点击进入遥控器页。

### 第 2 步：测试发码

- 遥控器页自上而下：**电源键 / 方向键区（上·下·左·右·确定）/ 音量·频道列 / 数字键盘**；
- 按任意键：按键有按压动画 + 轻震动，发送成功顶部提示"已发送"；无可用发射器时按键禁用并提示（可到 **设置 → 发射路径** 切换 USB / 音频转红外）；
- 长按音量/频道键连发；**数字键盘**点「123」展开 0-9。

### 第 3 步：宏联动（进阶演示）

1. 底部导航进入 **「宏」** → 新建；
2. 依次选择设备与按键（如「电视·电源」→「电视·音量+」→「机顶盒·确定」），每步可调延迟（默认 300ms）；
3. 保存后点 **播放**：宏按序执行，当前步骤高亮，可中途停止。

### 演示小贴士

- **无红外手机也能演示**：插入 USB 红外 dongle（设置 → 发射路径 → USB 外设），或插入音频转红外 LED 适配器（音量开最大，设置 → 音频转红外模式）。
- **码不匹配怎么办**：测试页「换一个码组」，或走 **「暴力找码」**（设置协议 + 前缀自动试码），或**导入** Flipper .ir / LIRC .conf / JSON 备份。
- 全部功能离线可用（码库内置），**飞行模式**下演示不受影响。

---

## 构建说明

### 环境要求

| 项 | 要求 |
|---|---|
| JDK | 17 |
| Android SDK | 36（compileSdk = 36） |
| Android NDK | 27.2.12479018（交叉编译 Rust 引擎） |
| Rust | 1.85+，targets：`aarch64-linux-android` / `armv7-linux-androideabi` / `x86_64-linux-android` |
| cargo-ndk | 4.1.2 |
| Gradle | 8.14（wrapper 已内置，无需单独安装） |
| 设备 | minSdk 24（Android 7.0），targetSdk 35 |

Rust 工具链与 target 一次装齐：

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
```

### 构建命令

Windows 使用 `gradlew.bat`，macOS / Linux 使用 `./gradlew`：

```bash
# 调试包（可直接安装调试）
gradlew.bat assembleDebug

# 发布包（R8 混淆 + 资源压缩）
gradlew.bat assembleRelease

# 单元测试（协议波形 / PCM / RLE / 数据层 / 调度器 / 序列化）
gradlew.bat testDebugUnitTest

# 一键冒烟：assembleDebug + testDebugUnitTest（Windows）
tools\smoke.bat
```

Rust 引擎由 Gradle 自动构建，无需手工执行：

- `buildRustHost` → host 动态库进 `java.library.path`，供 JVM 单测做 Rust↔Kotlin 逐字节比对
- `rustAndroidTask` → 交叉编译 arm64-v8a / armeabi-v7a / x86_64 并打进 APK 的 `jniLibs`

单独验证 Rust 引擎：

```bash
cd native/ir-core
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

### CI/CD（提交即构建，tag 即发布）

- **CI**：`push → master` 与 `pull_request → master` 自动触发 `.github/workflows/ci.yml`，执行 `lintDebug + testDebugUnitTest + assembleDebug + assembleRelease`，上传 `PhotonRemote-*.apk` 与测试/Lint 报告（见 `docs/ci-cd.md`）。
- **Release**：`git tag v*.*.* && git push origin v*.*.*` 触发 `.github/workflows/release.yml`，校验 `tag == v<versionName>`，签名后创建 GitHub Release 并上传 release APK（签名配置见 `docs/ci-signing.md`）。
- **依赖更新**：`.github/dependabot.yml` 每周一自动提 Gradle 与 GitHub Actions 更新 PR。

---



## 架构简述

单模块 + 简单 MVVM + Repository + 手动 DI（无 Hilt），依赖方向单向：UI → Repository → 数据层 / 红外层。

```
app/src/main/java/com/photon/remote/
├── PhotonApplication.kt        # Application：手动 DI 容器 + 码库初始化
├── MainActivity.kt             # 单 Activity，Compose 入口
├── data/                       # 数据层
│   ├── local/                  #   Room（DeviceDao/ButtonDao/MacroDao）+ DataStore 设置
│   ├── local/entity/           #   设备 / 遥控器按键 / 宏 三张表实体
│   ├── model/                  #   设备类型 / 运营商 / 按钮动作 / AC 状态等模型
│   └── repository/             #   统一仓储（设备 + 按键 + 宏 + 收藏排序）
├── ir/                         # 红外层
│   ├── core/                   #   IRPattern / 协议枚举 / 编码器接口
│   ├── nativecore/             #   Rust 引擎 JNI 封装（NativeIrBridge + RustProtocolEncoder）
│   ├── protocol/               #   14 种协议编码器（Rust 主打，Kotlin 回退/基准）
│   ├── transmitter/            #   内置 / USB / 音频发射器 + 路由 + 调度器
│   └── irext/                  #   IREXT JNI 解码桥 + 空调状态机
├── codebase/                   # 码库层
│   ├── importer/               #   Flipper .ir / LIRC .conf / JSON 备份
│   └── finder/                 #   暴力找码引擎
├── ui/                         # UI 层
│   ├── theme/                  #   动态取色 / 深浅色 / 纯黑 / 强调色
│   ├── navigation/             #   导航骨架（自适应 NavigationSuite）
│   └── ...                     #   首页 / 向导 / 遥控器 / 空调 / 宏 / 设置
└── viewmodel/                  # 页面 ViewModel

native/ir-core/                 # Rust 红外引擎（Cargo crate）
├── src/protocol.rs             #   14 种协议波形（唯一权威实现）
├── src/audio.rs                #   38kHz 载波 → 16bit PCM
├── src/usb.rs                  #   USB dongle RLE 帧构造 / 解析
└── src/jni_bridge.rs           #   JNI 适配层
```

**关键设计**：

- **发射链路**：`CodeResolver` 是「按钮动作 → 红外波形」的唯一入口；所有发送与 IREXT 解码经 `IrDispatcher` 单线程队列串行，页面会话与一次性调用（宏 / 暴力找码）互不干扰。
- **Rust 引擎分层**：可移植的确定性逻辑（协议波形 / PCM / RLE）在 `native/ir-core`；Android 系统集成（ConsumerIr / USB Host / AudioTrack）留在 Kotlin。Kotlin 保留同构实现，既是原生库缺失时的发码兜底，也是 `RustProtocolParityTest` 的比对基准 —— 两侧任一漂移都会让测试失败。
- **JNI 防回退**：`NativeIrBridge` 在 `proguard-rules.pro` 里整类 keep；R8 一旦重命名类或方法，JNI 符号匹配不上会静默回退 Kotlin。Release 构建额外校验 `mapping.txt` 与 APK 内的 `.so`。
- **会话守卫**：IREXT 二进制按需打开，进入遥控器页打开一次、退出关闭；一次性的 open/decode/close 自包含，且无论成败都会恢复先前的打开会话。
- **容错**：x86 设备无 IREXT so 时自动降级为协议编码器直发，绝不崩溃；Rust 库加载失败同样回退 Kotlin 并在设置页「关于」显示原因。

---

## Rust 红外引擎

红外链路里"确定性的数学"在 Rust 里，Android 系统集成留在 Kotlin。

### 为什么这么切

Android 应用不可能整体用 Rust 重写：UI（Compose）、Room、`ConsumerIrManager`、USB Host、`AudioTrack` 只有 Kotlin/Java 绑定。真正能搬、并且搬了有价值的是**可移植、可测试、跨平台一致的纯逻辑**：

| 迁到 Rust | 留在 Kotlin |
|---|---|
| 14 种协议波形编码 | Compose UI / 导航 / 主题 |
| 38kHz 载波 PCM 合成 | `AudioTrack` 播放与采样率探测 |
| USB dongle RLE 帧构造 / 解析 | USB Host 权限、端点、bulk 传输 |
| 协议元数据（载波、重复间隔、位宽、输入校验） | Room / DataStore / 系统服务 |

### 三个模块

- `src/protocol.rs` —— 14 种协议波形。输出统一为「偶数下标 mark、奇数下标 space、mark 开头」。
- `src/audio.rs` —— 相位累加器合成 38kHz 方波，192kHz 下 ≈5.05 采样/周期；mono / stereo 反相两种模式。
- `src/usb.rs` —— RLE 帧：`'P''I'` + 版本 + 频率(LE16) + (时长LE24, 计数)… + XOR 校验；56 字节分片，末片补 0。

### 兼容性怎么保证

Kotlin 侧保留同构实现，`RustProtocolParityTest` 逐元素比对：

- 14 协议 × 2 按压语义的完整波形
- 边界输入（空串 / 短码 / 全 F / 超位宽 / 非十六进制 / RAW 非法值）的接受与拒绝行为
- 载波频率、长按重复间隔元数据
- PCM 在 192k / 96k、mono / stereo 下逐样本一致
- RLE 帧往返一致

原实现是 Kotlin，本次迁移后 Rust 成为权威实现。**任何一侧改动导致波形漂移，构建即失败** —— 这是"重构没改坏功能"的可执行证据，而不是口头保证。

### 三层验证

JNI 有几种不同的坏法，单层测试覆盖不全，因此分三层跑：

| 层 | 加载/检查什么 | 命令 |
|---|---|---|
| Rust 纯逻辑 | 算法、边界、panic 安全 | `cargo test` |
| JVM（host 库） | JNI 签名映射、与 Kotlin 逐字节一致 | `:app:testDebugUnitTest` |
| Android 运行时 | APK 内 `.so` 能否加载、符号能否绑定 | `:app:connectedDebugAndroidTest` |
| release 产物 | ELF 架构、7 个符号、R8 有没有改名 | `tools/verify-release-apk.ps1` |

instrumented test 需要一个运行中的模拟器或真机：

```bash
# 创建并启动 x86_64 模拟器（Android 15）
sdkmanager --install "emulator" "system-images;android-35;default;x86_64"
avdmanager create avd -n photon_test -k "system-images;android-35;default;x86_64" -d pixel_6
emulator -avd photon_test -no-snapshot -no-audio -no-window &
./gradlew :app:connectedDebugAndroidTest
```

### 防静默回退

原生库缺失、ABI 不匹配、R8 改名都会让 JNI 抛 `UnsatisfiedLinkError`，进而静默走 Kotlin 分支 —— 功能看起来正常，但 Rust 等于没接入。四道闸口挡住这种情况：

1. `proguard-rules.pro` 整类 keep `NativeIrBridge`，并保留所有 `native` 方法名
2. JVM 单测硬断言 `NativeIrBridge.isAvailable` 为 true（host `.so`/`.dll` 由 Gradle 构建）
3. instrumented test 在真实 Android 上断言库已加载、非法输入抛 `IllegalArgumentException`
4. `verify-release-apk.ps1` 校验 release APK 内的 ELF 架构、JNI 符号与 dex 方法名

真机上可在 **设置 → 关于 → 红外引擎** 看到实际状态：`Rust core v0.1.0` 或回退原因。

---

## 码库与许可声明

本应用内置了三套第三方红外码库/解码组件，在此一并声明出处与许可。

### irdb 出处声明（必须保留）

> Contains/accesses irdb by Simon Peter and contributors, used under permission. For licensing details, see: <https://github.com/probonopd/irdb>

- 本应用从 irdb 精选了中国常见品牌的 CSV 码库，离线打包于 `assets/irdb/`，仅用于本应用内部发射。
- 按 irdb 的分发约定，本项目在「关于」页与本文档中声明出处；如作者按条款请求，本项目将提供 3（三）份免费副本。
- 详细说明见 [docs/irdb-license-notice.md](docs/irdb-license-notice.md)。

### IREXT 致谢

码库解码基于 [IREXT](https://github.com/irext/irext-core) 的开源实现（MIT 许可）。本项目按原样使用其二进制码库与 JNI 解码包装类（`net.irext.decode.sdk`），保留原始版权注释。

### Flipper IRDB 致谢

导入能力兼容 Flipper `.ir` 文件格式。[Flipper IRDB](https://github.com/Lucaslhm/Flipper-IRDB)（MIT 许可）感谢其社区维护的丰富码库生态。

### 合规说明

- 本项目自身体例为 **MIT**，不含任何 GPL / AGPL 代码或数据。
- **mi_remote_database（AGPLv3）未被本项目使用**，明确排除。

---

## 许可证

本项目以 [MIT License](LICENSE) 发布，Copyright (c) 2026 Photon Remote contributors。

---

## 免责声明

- 红外码库数据来源于社区收集（irdb / IREXT），不同批次、不同型号的设备可能存在差异，个别按键可能无法匹配。请以「添加向导」中的实测为准。
- 如遇码库不匹配，可使用**自定义按键**（手动添加码值）或**暴力找码**功能自行匹配。
- 使用本项目代替遥控器操作设备时，请遵守所在地对无线设备使用的相关规定，因误操作造成的后果由使用者自行承担。
