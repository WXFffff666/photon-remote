# Photon Remote v1.3.3 正式产物核心流程复验（2027-01-01）

本次验收使用 GitHub 正式发布的 [PhotonRemote-release-v1.3.3.apk](https://github.com/WXFffff666/photon-remote/releases/download/v1.3.3/PhotonRemote-release-v1.3.3.apk)，不是调试包。

- 正式标签提交：`b4f4cc0087e342f60563a1086296a893ecf64565`
- APK 大小：4,695,134 字节
- SHA-256：`a4e8a93741f17c3e163d979dcc93f3244d1564f7e3b7f26c13b23cd88113bf06`
- 签名证书 SHA-256：`50d81aad91374211f838abb8239ca40b19c4a96029aca2b92a2b982b85d745dd`（与历史正式签名一致；APK 签名 v2/v3 验证通过）
- Android versionCode 8、versionName 1.3.3；[正式 Release](https://github.com/WXFffff666/photon-remote/releases/tag/v1.3.3)
- [PR CI 完成](https://github.com/WXFffff666/photon-remote/actions/runs/53140512995)：下载真实 JUnit XML 报告核实 JVM 285/285、Android 35 x86_64 instrumented 8/8，零失败、零跳过。
- [正式发布 CI](https://github.com/WXFffff666/photon-remote/actions/runs/53141510494)：Rust 检查、Lint、全量单测、正式签名 APK、引擎完整性和签名一致性门禁均通过。

## 实际 Android 模拟器核心流程

在独立 Android 35/x86_64 模拟器中，仅配置人工测试设备；不接入实体家电、真实红外硬件或用户数据。

| 核心流程 | 实际结果 |
| --- | --- |
| 正式 APK 无损覆盖 | v1.3.2 → v1.3.3 直接覆盖安装成功，versionCode 7 → 8；既有合成测试设备仍在 |
| 内置码库添加遥控器 | UI 选择电视 → ACROSS → 型号 1 → 保存，主页新增遥控器、正常打开遥控器中按键布局 |
| 宏故障处理 | 原有两步合成宏执行时，第一步无有效码，实际显示「第 1 步发送失败，已停止执行；请检查发射器或遥控码」；没有误显示完成 |
| 宏创建和保存 | 实际新建宏、命名 Audit_Macro、选择合成设备与按键，保存后宏列表新增对应步骤摘要 |
| JSON 导出 | 正式 UI 导出备份，实际文件 7,957 字节，schemaVersion 1，2 台合成设备 / 26 个按键 / 2 条宏；程序核对每个按键所属设备和每个宏步骤的设备-按键成对引用，全部有效 |
| JSON 重新导入 | 选择刚导出的 JSON，实际显示2 台设备/26 个按键/2 条宏（无跳过）；确认恢复后 UI 显示两台设备、两条宏及完整步骤摘要 |

宏成功执行、发送失败后终止、停止/重新执行竞争、排队任务取消及发送原子性还有定向 JVM 回归覆盖。实体 IR 传输、USB 红外配件及真实电视反应**未**在本次验收中测试；无有效码的合成故障测试不证明真实家电已收到信号。此次仅补充验收文档，无需重构或另发版本。
