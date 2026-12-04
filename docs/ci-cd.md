# CI/CD 使用说明

## 工作流总览

| 工作流 | 文件 | 触发 | 产物 | 权限 |
|--------|------|------|------|------|
| CI | `.github/workflows/ci.yml` | `push: master` + `pull_request: master` | `PhotonRemote-debug|release-v*.apk` + `test/lint 报告` | `contents: read` |
| Release | `.github/workflows/release.yml` | `push: tags v*.*.*` + `workflow_dispatch` | GitHub Release + `PhotonRemote-*.apk` 资产 | `contents: write` |
| Dependabot | `.github/dependabot.yml` | 每周一 03:00 | PR 自动提依赖更新 | — |

## 提交即构建（CI）

```bash
git add .
git commit -m "feat: xxx"
git push origin master
# 60s 内触发
gh run list --workflow=ci.yml --limit 1
gh run view <run-id> --log | grep PhotonRemote
gh run download <run-id> -n apk-<sha> --dir /tmp/ci-apk && ls /tmp/ci-apk
```

- **并发**：`ci-${{ github.ref }}` + `cancel-in-progress: true`，密集 push 自动取消旧运行。
- **产物**：`actions/upload-artifact@v4` 上传 `app/build/outputs/apk/**/PhotonRemote-*.apk`（保留 14 天）与 `build/reports`。
- **质量门**：`cargo fmt --check` + `cargo clippy -D warnings` + `cargo test` + `lintDebug` + `testDebugUnitTest` + 双 `assemble` 均成功才算通过。
- **Rust 门禁**：CI 安装 Rust（含 3 个 Android target）与 `cargo-ndk 4.1.2`；`testDebugUnitTest` 会加载 host 版 Rust 引擎做 Rust↔Kotlin 逐字节比对。
- **原生库校验**：CI 额外 `unzip -l` 检查 debug/release APK 里都有 `libphoton_ir_core.so`，防止打包链路失效却显示成功。

## 发布 Release（tag 触发）

```bash
# 1) 先改版本（必须与 tag 一致）
# 编辑 app/build.gradle.kts: versionName = "1.0.1" + versionCode = 2
# 2) 提交并打 tag
git add app/build.gradle.kts
git commit -m "chore: bump version to 1.0.1"
git tag v1.0.1
git push origin master --follow-tags   # 或 git push origin v1.0.1
# 3) 观察
gh run list --workflow=release.yml --limit 1
gh release view v1.0.1 --json tagName,assets | jq .assets[].name
curl -I https://github.com/WXFffff666/photon-remote/releases/download/v1.0.1/PhotonRemote-release-v1.0.1.apk
```

- **tag 校验**：`release.yml` 校验 `tag == v<versionName>`，不符直接失败（防止误发）。
- **签名**：见 `docs/ci-signing.md` 配置 4 个 secrets；未配则硬失败（不再产出 debug 签名包）。
- **发布前校验**：APK 内必须含 `libphoton_ir_core.so`；`mapping.txt` 里 `NativeIrBridge` 不得被 R8 重命名（否则 JNI 静默回退）；`apksigner verify` 拒绝 debug 证书。
- **幂等/并发**：`release-${{ github.ref }}` + `gh release view` 检查已存在则更新资产与说明；重复 push 同 tag 旧运行被取消。
- **手动触发**：Actions 页 → Release → Run workflow → 输入 tag（如 `v1.1.0`）。

## 回滚

```bash
gh release delete v1.0.1 --yes --repo WXFffff666/photon-remote
git push --delete origin v1.0.1
git tag -d v1.0.1
# 修复后重打
git tag v1.0.1 && git push origin v1.0.1
```

## 本地冒烟（与 CI 一致）

```powershell
tools\smoke.bat
# 等价于 CI 的：rust 检查 + lintDebug + testDebugUnitTest + assembleDebug + assembleRelease
cd native\ir-core; cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test; cd ..\..
.\gradlew.bat :app:lintDebug
.\gradlew.bat :app:testDebugUnitTest
.\gradlew.bat :app:assembleDebug :app:assembleRelease
ls app/build/outputs/apk/debug/PhotonRemote-debug-v*.apk
ls app/build/outputs/apk/release/PhotonRemote-release-v*.apk
# 确认 Rust 引擎进了包
unzip -l app/build/outputs/apk/release/PhotonRemote-release-v*.apk | Select-String photon_ir_core
```

## 产物命名

`app/build.gradle.kts: applicationVariants` 统一产出 `PhotonRemote-<buildType>-v<versionName>.apk`，CI 与本地一致，下载后可 `sha256sum` 对比本地与 CI 产物。

## 排障

- `gh workflow view ci --yaml` / `gh workflow view release --yaml` 查看生效配置
- `grep -R storePassword .github` 应无明文（仅 `secrets.` 引用）
- `git ls-files | grep -E "jks|keystore"` 应为空（密钥不入库）
