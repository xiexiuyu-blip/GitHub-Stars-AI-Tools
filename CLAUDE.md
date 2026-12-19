# Fox Stars Lab · Claude Code 接手入口

与其他人和 AI 共用 [AGENTS.md](AGENTS.md)。先读守则，按[项目入口](docs/README.md)找资料。版本、分工和用例随代码更新，直接查看对应原文。

1. **先查工作区。** 运行 `git status -sb`、`git worktree list`、`git log -1 --oneline` 和 `git log --oneline main..HEAD`。按[主仓协作](docs/WORKFLOW.md#workspace)接续已有改动，避免运行历史派工脚本。
2. **确认任务。** 先按[需求池](docs/backlog/README.md)查重并核对编号、状态和授权，再查[产品定义](docs/PRODUCT.md)、[路线图](docs/ROADMAP.md)、[本轮计划](docs/plans/next-cycle.md)和[架构](docs/ARCHITECTURE.md)。从用户动作追到调用与测试，不按旧任务卡重新派工。
3. **使用隔离环境。** 按[开发交接](docs/HANDOFF.md)准备依赖。需要桌面窗口时只用 `COREPACK_HOME="$PWD/.corepack" pnpm dev:desktop`。禁止访问正式库、真实凭据或调用付费服务。测试使用临时库和替身。
4. **验证并交接。** 按[测试计划](docs/TEST_PLAN.md)从 `tools/cards/run.sh` 运行对应检查。按[贡献指南](CONTRIBUTING.md)提交前核对差异、署名、脱敏与未测项。打包、发布和真机操作遵循[发布流程](docs/release/macos-trial-notice.md)和当次授权。
