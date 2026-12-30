# 项目级 Skills 索引

本目录存放 `win-software-mgr`（WinAtlas）仓库专属的可复用执行流程 Skill。

| Skill | 调用方式 | 用途 |
| --- | --- | --- |
| [orphan-cleanup-loop](orphan-cleanup-loop/SKILL.md) | 显式调用 `/orphan-cleanup-loop` 或 `$orphan-cleanup-loop` | 连接本地 WinAtlas CLI/MCP，循环执行「全量盘点孤立残留 → 实盘四分流 → 迭代 Rust 代码修误判 / 归到现有应用 / 回收站清理无风险残留」，直至无无风险孤立并输出高风险清理建议 |
