---
schema: agy-steps/v1
kind: segment
id: "6.4"
step: 6
title: Agy 接入规范、内置提示词与全流程验收
status: completed
status_label: 收官
summary: 补齐面向 Agy 的 MCP 安全引导资源与内置工作流提示词、桌面与 MCP 并存时的防并发写保护、开箱配置片段输出与说明文档，并完成真实子进程端到端测试与 Agy 实机联调，收官步骤 6（M6）全部交付
---

# 6.4 Agy 接入规范、内置提示词与全流程验收

> 状态：**✅ 已收官（2026-12-19）** ｜ 上级：[步骤 6：MCP 模式与 AI 助手磁盘治理](../README.md)

## 计划

把前面 `6.1`～`6.3` 落地的 MCP 分析、整理与安全清理工具打磨成 Agy（Antigravity）及其他本地 MCP 客户端拿来就能安全顺手使用的成品：在协议层内置安全行为准则资源与场景化工作流提示词，补齐桌面端与 MCP 服务同时运行时对配置文件的原子写防损坏保护，提供一键打印 Agy 配置 JSON 片段的命令并同步文档，最后用真实子进程端到端集成测试和 Agy 实机冒烟联调完成 `M6` 收官终验；本段不自动改写用户本机 Agy 全局配置，也不开放远程网络端口。

- **打算怎么做**：
  - 在 MCP 服务中实现 `resources/list`、`resources/read`、`prompts/list` 与 `prompts/get`：暴露安全红线说明与当前磁盘摘要资源，内置「全盘空间瘦身诊断」「下载与桌面目录智能整理」「孤立软件残留与缓存安全清理」三套工作流引导提示词。
  - 为 `config.toml`、`rules.toml` 与审计日志升级原子临时文件替换写入（写临时文件并刷盘后原子替换），并妥善处理 Git 锁文件冲突，确保桌面版和 `--mcp` 进程并存时不写坏配置。
  - 在 `src/main.rs` 新增 `--mcp-config-snippet` 输出可直接粘贴进 Agy MCP 配置的标准 JSON 片段，同步更新 `README.md`；编写拉起真实 `win-software-mgr --mcp` 子进程的端到端测试，并完成 Agy 实机只读分析与沙箱整理/清理闭环终验。
- **明确不碰什么**：不自动修改用户电脑上的 Agy 配置文件；不开放 HTTP/SSE 网络端口；不改动既有桌面端浅白淡黄色视觉设计。

## 结果

已完成面向 Agy 及本地 MCP 客户端的开箱接入打磨与全流程终验：注册 `winatlas://guide/safety-policy` 与 `winatlas://status/summary` 两项只读资源及三套标准工作流提示词（`disk_space_audit` / `smart_organize_folder` / `safe_cleanup_residues`）；为 `config.toml`、`rules.toml`、`snapshot.json` 补齐 Windows `MoveFileExW` 原子替换写入与 `.git/index.lock` 并发锁退避检测；新增 `--mcp-config-snippet` 配置输出命令并更新 `README.md`；新增 `tests/mcp_e2e.rs` 拉起真实 `--mcp` 子进程走通全链路。全仓库通过 `cargo clippy --all-targets -- -D warnings` 零警告、`cargo test` 48 项测试全绿、`cargo build --release` 及 Release 二进制本机只读 `--mcp`（21 工具 / 2 固定盘符 / 退出码 0）与配置片段实机核验。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 6.4.1 | 实现 MCP Resources（安全准则/状态摘要）与内置工作流 Prompts，并补齐清册配置与审计日志的原子写防并发损坏保护 | 已落地 2 项资源、3 套工作流提示词与 Windows 原子替换写入，通过协议与 4 线程并发压测 | `eedb76f` |
| 6.4.2 | 新增 `--mcp-config-snippet` 配置输出命令，编写 Agy 接入指南并同步更新项目 `README.md` | 已新增 `--mcp-config-snippet` 并更新 `README.md` 工具表与安全红线说明，实跑 JSON 校验通过 | `41267ab` |
| 6.4.3 | 补齐真实 `stdio` 子进程端到端集成测试，完成本机 Agy 实机只读分析 + 沙箱整理清理联调与全仓库终验 | 已新增 `tests/mcp_e2e.rs`，48 项测试、`clippy` 与 Release 实机冒烟全部通过 | `62a0942` |

## 详细材料

- [施工计划：Agy 接入规范、内置提示词与全流程验收](施工计划：Agy接入规范内置提示词与全流程验收.md)
- [步骤 6 总纲施工计划](../施工计划：MCP模式与AI助手磁盘治理.md)
