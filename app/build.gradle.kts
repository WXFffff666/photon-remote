// app 模块构建配置（计划 §6.4）
import java.io.File
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
}

android {
    namespace = "com.photon.remote"
    compileSdk = 36
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.photon.remote"
        minSdk = 24
        targetSdk = 35
        versionCode = 3
        versionName = "1.2.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    // release 签名配置：兼容本地与 CI。
    // 候选路径优先级：D:/Android/keystore/keystore.properties（本地 Windows 绝对路径，历史兼容）
    // → $rootDir/keystore.properties → $projectDir/keystore.properties → /tmp/keystore.properties
    // CI 通过 secrets 注入时会在上述任一路径生成 keystore.properties。
    // 绝不进入 git（已被 .gitignore 屏蔽）。
    signingConfigs {
        create("release") {
            val candidateFiles = listOf(
                file("D:/Android/keystore/keystore.properties"),
                file("$rootDir/keystore.properties"),
                file("$projectDir/keystore.properties"),
                file("/tmp/keystore.properties"),
                file("/tmp/keystore/keystore.properties"),
            )
            val propsFile = candidateFiles.firstOrNull { it.exists() }
            if (propsFile != null && propsFile.exists()) {
                val props = Properties().apply { propsFile.inputStream().use { load(it) } }
                if (props.isNotEmpty()) {
                    // storeFile 可能是绝对路径或相对路径；相对路径以 propsFile 所在目录为基准
                    val rawStore = props.getProperty("storeFile")?.trim().orEmpty()
                    storeFile = if (rawStore.isNotEmpty()) {
                        val f = file(rawStore)
                        if (f.isAbsolute) f else File(propsFile.parentFile, rawStore)
                    } else null
                    storePassword = props.getProperty("storePassword")
                    keyAlias = props.getProperty("keyAlias")
                    keyPassword = props.getProperty("keyPassword")
                }
                // 显式启用 v2/v3 签名：v1（JAR 签名）在 minSdk>=24 时被 AGP 8.x 忽略
                // （minSdk 24 起所有设备均支持 v2，v1 属遗留弱方案，但为兼容旧设备仍开启）
                enableV1Signing = true
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // keystore 就绪 → release 签名；否则回退 debug 签名并告警（仅供本地调试，禁止分发）
            val releaseSigning = signingConfigs.getByName("release")
            if (releaseSigning.storeFile?.exists() == true) {
                signingConfig = releaseSigning
            } else {
                logger.warn("release keystore 缺失（${releaseSigning.storeFile}），release 包将使用 debug 签名，不可用于正式分发！")
                signingConfig = signingConfigs.getByName("debug")
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
    buildFeatures { compose = true }
    packaging { resources { excludes += "/META-INF/{AL2.0,LGPL2.1}" } }
    testOptions {
        unitTests {
            // Robolectric 需要打包 Android 资源（Room in-memory 单测用）
            isIncludeAndroidResources = true
        }
    }
    // APK 产物文件名：PhotonRemote-<buildType>-v<versionName>.apk（release/debug 都改）
    // AGP 8.9 的 androidComponents.VariantOutput 公开 API 已移除 outputFileName（仅剩 versionName/versionCode），
    // 官方 Gradle Recipe 的替代做法是监听 SingleArtifact.APK 复制改名。此处用 AGP 8.x 仍支持的
    // applicationVariants（弃用但可用，AGP 9 才移除）直接改写产物文件名，产物仍落在标准目录。
    applicationVariants.configureEach {
        val variant = this
        outputs.configureEach {
            val apkOutput = this as com.android.build.gradle.api.ApkVariantOutput
            val apkName = "PhotonRemote-${variant.buildType.name}-v${variant.mergedFlavor.versionName}.apk"
            apkOutput.outputFileName = apkName
        }
    }
}

// ---------------------------------------------------------------------------
// Rust 红外引擎（native/ir-core）
//
// 两套产物，职责不同：
//  1. Android ABI（arm64-v8a / armeabi-v7a）→ 打进 APK 的 jniLibs，供真机 JNI 调用
//  2. Host（Windows .dll / Linux .so）→ 供 JVM 单测直接加载，做 Rust↔Kotlin 逐字节比对
//
// 没有 Rust 工具链时构建会失败而非静默降级：产物里若缺 .so，APK 仍能装但发码静默回退，
// 这种"看起来成功了"的状态比构建失败更难发现。
// ---------------------------------------------------------------------------
val rustCrateDir = rootProject.file("native/ir-core")
val rustJniOutDir = layout.buildDirectory.dir("rustJniLibs")
// 统一产物目录（workspace 结构下避免在源码树里散落 target/）
val rustTargetDir = layout.buildDirectory.dir("rust-target")
val ndkVersionForRust = "27.2.12479018"
val rustAndroidAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")

fun cargoExecutable(): File {
    val home = System.getenv("CARGO_HOME")?.takeIf { it.isNotBlank() }
        ?: "${System.getProperty("user.home")}/.cargo"
    val exe = if (System.getProperty("os.name").startsWith("Windows", true)) "cargo.exe" else "cargo"
    return File(home, "bin/$exe")
}

/** 解析 Android SDK 目录：环境变量优先，其次 local.properties 的 sdk.dir。 */
fun androidSdkDir(): File {
    val candidates = mutableListOf<String>()
    System.getenv("ANDROID_HOME")?.let { if (it.trim().isNotEmpty()) candidates.add(it) }
    System.getenv("ANDROID_SDK_ROOT")?.let { if (it.trim().isNotEmpty()) candidates.add(it) }
    // local.properties 是 AGP 的标准配置位置，findProperty 读不到它，需自行解析
    val localProps = rootProject.file("local.properties")
    if (localProps.exists()) {
        val props = Properties()
        localProps.inputStream().use { props.load(it) }
        props.getProperty("sdk.dir")?.let { if (it.trim().isNotEmpty()) candidates.add(it) }
    }
    return candidates.map { File(it) }.firstOrNull { File(it, "platforms").exists() }
        ?: error(
            "未找到 Android SDK：请设置 ANDROID_HOME，或在 local.properties 写 sdk.dir=...（候选：$candidates）",
        )
}

fun ndkDir(): File {
    val ndk = File(androidSdkDir(), "ndk/$ndkVersionForRust")
    require(ndk.exists()) {
        "未找到 Android NDK $ndkVersionForRust：${ndk.absolutePath}（sdkmanager --install \"ndk;$ndkVersionForRust\"）"
    }
    return ndk
}

/** Host 动态库文件名（供 JVM 单测 System.loadLibrary 查找）。 */
val hostLibName = when {
    System.getProperty("os.name").startsWith("Windows", true) -> "photon_ir_core.dll"
    System.getProperty("os.name").startsWith("Mac", true) -> "libphoton_ir_core.dylib"
    else -> "libphoton_ir_core.so"
}

val buildRustHost by tasks.registering(Exec::class) {
    group = "rust"
    description = "构建 host 版 Rust 红外引擎（供 JVM 单测比对）"
    workingDir(rustCrateDir)
    val cargo = cargoExecutable()
    executable(cargo.absolutePath)
    args("build", "--locked", "--lib")
    environment("CARGO_TARGET_DIR", rustTargetDir.get().asFile.absolutePath)
    inputs.dir(rustCrateDir.resolve("src"))
    inputs.files(rustCrateDir.resolve("Cargo.toml"), rustCrateDir.resolve("Cargo.lock"))
    inputs.file(rootProject.file("Cargo.toml"))
    outputs.file(rustTargetDir.map { it.file("debug/$hostLibName") })
}

val rustAndroidTask by tasks.registering(Exec::class) {
    group = "rust"
    description = "交叉编译 Rust 红外引擎到 Android ABI 并输出到 jniLibs"
    workingDir(rustCrateDir)
    val cargo = cargoExecutable()
    executable(cargo.absolutePath)
    val outDir = rustJniOutDir.get().asFile
    val targetArgs = rustAndroidAbis.flatMap { listOf("-t", it) }
    args(
        buildList {
            add("ndk")
            addAll(targetArgs)
            addAll(listOf("-P", "24", "-o", outDir.absolutePath, "build", "--locked", "--release", "--lib"))
        },
    )
    environment("CARGO_TARGET_DIR", rustTargetDir.get().asFile.absolutePath)
    environment("ANDROID_NDK_HOME", ndkDir().absolutePath)
    environment("ANDROID_HOME", ndkDir().parentFile.parentFile.absolutePath)
    inputs.dir(rustCrateDir.resolve("src"))
    inputs.files(rustCrateDir.resolve("Cargo.toml"), rustCrateDir.resolve("Cargo.lock"))
    inputs.file(rootProject.file("Cargo.toml"))
    outputs.dir(outDir)
}

android.sourceSets.getByName("main").jniLibs.srcDir(rustJniOutDir)

// 只有 debug/release 的主 APK 需要 .so；unit test 变体不需要，避免无谓交叉编译
tasks.matching { it.name == "mergeDebugJniLibFolders" || it.name == "mergeReleaseJniLibFolders" }
    .configureEach { dependsOn(rustAndroidTask) }

// JVM 单测：先出 host 库，并把它放进 java.library.path
tasks.withType<Test>().configureEach {
    dependsOn(buildRustHost)
    val hostDir = rustTargetDir.get().asFile.resolve("debug").absolutePath
    systemProperty(
        "java.library.path",
        listOf(hostDir, System.getProperty("java.library.path")).joinToString(File.pathSeparator),
    )
}

// ---------------------------------------------------------------------------
// Robolectric 离线运行
//
// Robolectric 默认在**测试运行期**从 Maven 下载 android-all jar。CI 上这一步会因
// HttpURLConnection IOException 失败，并让所有 Robolectric 测试（DeviceRepositoryTest 等）
// 报 MavenArtifactFetcher 断言错误 —— 与代码无关的"红"。
//
// 改为构建期用 Gradle 解析依赖，再以 robolectric.offline=true 指给测试进程，
// 让测试过程完全不碰网络。SDK 34/35 都预置：`app/src/test/resources/robolectric.properties`
// 固定 35，但个别用例若显式 @Config(sdk=34) 也仍然可用。
// ---------------------------------------------------------------------------
val robolectricSdkJars = listOf(
    "14-robolectric-10818077-i7", // API 34
    "15-robolectric-12650502-i7", // API 35 == targetSdk
)
// 注意：同一个 module（org.robolectric:android-all-instrumented）放进同一个 configuration
// 会被 Gradle 的版本冲突解析合并，只剩最高版本。因此每个 SDK 用独立 configuration。
val robolectricDepConfigs = robolectricSdkJars.map { version ->
    val cfg = configurations.create("robolectricDeps${version.substringBefore('-')}") {
        isCanBeConsumed = false
        isCanBeResolved = true
        isTransitive = false
    }
    dependencies.add(cfg.name, "org.robolectric:android-all-instrumented:$version")
    cfg
}
val robolectricDepsDir = layout.buildDirectory.dir("robolectric-deps")
val prepareRobolectricDeps by tasks.registering(Copy::class) {
    group = "verification"
    description = "把 Robolectric 的 android-all jar 预置到本地目录，供离线测试使用"
    robolectricDepConfigs.forEach { from(it) }
    into(robolectricDepsDir)
}
tasks.withType<Test>().configureEach {
    dependsOn(prepareRobolectricDeps)
    systemProperty("robolectric.offline", "true")
    systemProperty("robolectric.dependency.dir", robolectricDepsDir.get().asFile.absolutePath)
}

// Room schema 导出目录（KSP 生成 database schema JSON，验收项：schema 目录生成）
ksp {
    arg("room.schemaLocation", "$projectDir/schemas")
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.ui)
    implementation(libs.androidx.ui.graphics)
    implementation(libs.androidx.ui.tooling.preview)
    implementation(libs.androidx.material3)
    implementation(libs.androidx.material3.windowSizeClass)  // calculateWindowSizeClass(activity) 所需
    implementation(libs.androidx.material3.adaptive.navigation.suite)  // NavigationSuiteScaffold（material3 1.3.x 迁移至此）
    implementation(libs.androidx.material.icons.extended)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.room.runtime)
    implementation(libs.androidx.room.ktx)
    ksp(libs.androidx.room.compiler)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.androidx.adaptive)
    implementation(libs.androidx.adaptive.layout)
    implementation(libs.androidx.adaptive.navigation)
    testImplementation(libs.junit)
    testImplementation(libs.mockito.core)
    // Room in-memory 单测（Robolectric 提供 Android 框架环境）
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)

    // Instrumented 测试：在真实 Android 运行时验证 APK 内的 Rust .so 能加载并算出正确波形。
    // JVM 测试只覆盖 host 库，ABI / 打包 / release 优化任一环节出问题它都不会红。
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.rules)
}
