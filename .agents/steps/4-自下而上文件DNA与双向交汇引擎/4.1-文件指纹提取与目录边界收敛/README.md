---
schema: agy-steps/v1
kind: segment
id: "4.1"
step: 4
title: 文件指纹提取与目录边界收敛
status: completed
status_label: ✅ 收官
summary: 实现 Windows 离线 Authenticode 数字签名读取、8 类零读盘软件结构指纹识别与自下而上目录内聚度边界收敛，全套 28 项测试与 Clippy 零警告通过并合入主干
---

# 4.1 文件指纹提取与目录边界收敛

> 状态：**✅ 收官（2026-12-19）** ｜ 上级：[步骤 4：自下而上文件DNA与双向交汇引擎](../README.md)

## 计划

让程序仅凭磁盘上的文件本身，就能自下而上提取可执行文件的数字签名与软件框架指纹，并自动判断任意目录层级中哪里是「单个独立软件根」、哪里是「装着多个软件的容器文件夹」、哪里是「缓存数据或个人资料簇」，为 `4.2` 的双向交汇做好准备；本段不做最终归属打分也不改界面。

## 结果

已完成全部 3 个小步并通过 `cargo clippy --all-targets -- -D warnings` 零警告与全部 28 项单元测试/集成测试：
- 新增 `src/scanner/authenticode.rs`：纯离线解析 PE 内嵌 PKCS#7 数字签名主体名（绝不联网检查 CRL/OCSP），带内存缓存并与 PE 版本信息融合为 `SoftwareDna`。
- 新增 `src/classifier/fingerprint.rs`：零读盘识别 Electron、Unity、Unreal、JVM、Python 虚拟环境、Node 工程、Git 仓库与缓存/LevelDB 共 8 类结构指纹，对个人照片/文档零误报。
- 新增 `src/classifier/boundary.rs` 并扩展 `UserRules.container_directories`：单遍自底向上精准区分多应用容器、单应用根（`bin` 自动上收）、缓存原子与个人语义文件簇。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 4.1.1 | 实现可执行文件 Windows Authenticode 数字签名组织名读取，并与现有 PE 版本资源融合为软件 DNA | 已完成 `src/scanner/authenticode.rs`，无签名回退与本机签名提取单测通过 | `8647f76` |
| 4.1.2 | 实现常见软件结构指纹识别（Electron、Unity、Unreal、JVM、Python 虚拟环境、Git 仓库与缓存特征） | 已完成 `src/classifier/fingerprint.rs`，8 类指纹与零误报单测通过 | `f64b8b5` |
| 4.1.3 | 实现自下而上目录内聚度边界识别（自动区分应用根、多软件容器与数据/个人文件簇）并补齐单测 | 已完成 `src/classifier/boundary.rs` 与自定义容器规则，全套 28 项测试通过 | `ffab2d7` |

## 详细材料

- [施工计划：文件指纹提取与目录边界收敛](施工计划：文件指纹提取与目录边界收敛.md)
- [步骤 4 总纲施工计划](../施工计划：自下而上文件DNA与双向交汇引擎.md)
