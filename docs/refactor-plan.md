# Photon Remote modernization plan

## Current baseline

- Android app: Kotlin 2.1.20, Compose Material 3, Room, DataStore, minSdk 24.
- Platform services: ConsumerIrManager, USB host, AudioTrack, Android lifecycle and storage APIs.
- Existing behavior: 14 protocol encoders, IREXT JNI decoder and bundled offline databases.
- Verification on 2026-12-03: `:app:testDebugUnitTest`, `:app:assembleDebug`, `:app:assembleRelease`, and `:app:lintDebug` pass with JDK 17 and Android SDK 36.
- No Rust toolchain is installed in the current Windows environment. The previous unintegrated Rust draft was removed because it did not compile in the Android build, had no JNI exports, and did not preserve all protocol waveforms.
- GitHub Actions run `47225090780` passed on 2026-12-03 after CI fixes. The earlier failures were caused by requesting the retired Android SDK `tools` package; `setup-android` now installs only `platform-tools`. Workflows are pinned to Ubuntu 24.04 for deterministic SDK setup.
- Existing GitHub release `v1.0.0` remains the latest release. The repository has no configured Actions signing secrets, so a new signed release cannot run yet. Do not replace its signing identity: the existing APK has 21 downloads and a new key would prevent in-place upgrades.

## Architecture decision

Do not rewrite Android UI, Room, USB, audio, or Consumer IR system integration in Rust. Keep Kotlin as the Android shell. Migrate only portable, deterministic logic behind stable interfaces, starting with the 14 protocol encoders and parsers. Preserve IREXT as a separately licensed native dependency until a replacement passes a codebase compatibility corpus.

## Stages and exit criteria

1. **Baseline and CI** — build/lint/test debug and release on Windows and Linux; retain APK artifacts and reports. Windows and GitHub Actions validation are complete for the current Kotlin application.
2. **Rust host core** — implement protocol encoders in a Cargo crate; cross-check every generated frequency, interval, repeat frame, validation error and frame length against Kotlin golden vectors.
3. **Android JNI packaging** — add explicit JNI exports and reproducible Android ABI builds for arm64-v8a and armeabi-v7a; package the native library and test on emulator/device. Keep a Kotlin fallback until coverage and performance are verified.
4. **Cut over protocol registry** — route supported encoders through Rust only after golden parity; retain a kill switch/fallback for unsupported or failing native loads.
5. **Portable import/parse logic** — migrate parsers one at a time with fixture parity tests; leave Room, Android storage and UI in Kotlin.
6. **Release** — restore the established Android signing key through the four repository Actions secrets documented in `ci-signing.md`, bump `versionCode`/`versionName`, then run lint, unit tests, debug/release APK builds and install/device smoke tests; attach APKs and migration notes to a versioned GitHub release.

## Research basis

The repository's current Android implementation and tests are the compatibility specification. Official Android NDK/JNI requirements determine native packaging, and Rust's Android targets require a Rust target toolchain plus NDK linker configuration. A pure Kotlin/JVM build can validate the existing app but cannot validate Rust-to-Android ABI integration. No external project was adopted as a dependency; upstream compatibility and licensing must be reviewed before any such adoption.
