# 贡献指南（Contributing Guide）

欢迎团队同事与开源社区贡献者参与 **Fox Stars Lab** 的开发与维护。提交代码或文档前，请先阅读 [README.md](README.md)、[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 与 [AGENTS.md](AGENTS.md)。

---

新需求与修复先查[需求池](docs/backlog/README.md)，按[接收流程](docs/WORKFLOW.md#intake)去重并评估。维护者把同类反馈归并到一个 B 编号。选入开发后在[路线图](docs/ROADMAP.md)和[测试计划](docs/TEST_PLAN.md)关联同一任务。提出反馈只需描述场景。

从[需求评估与模板](docs/specs/README.md)选择最小记录。通用产品行为同时考虑 macOS 和 Windows，写明两端共用的期望、平台差异与实际未测项。先查已有模块和测试，业务规则只维护一份。小修在 PR 写复现与结果即可。

## 一、协作分支与提交流程

1. **禁止直接向 `main` 提交或强推（force push）**：所有改动必须从最新 `main` 切出独立分支，通过 Pull Request 经审阅及自动检查后再合并。
2. **分支命名建议**：
   - `feat/<简短主题>`：新功能（例如 `feat/mcp-readonly-bridge`）
   - `fix/<简短主题>`：缺陷修复（例如 `fix/discover-feed-fallback`）
   - `refactor/<简短主题>`：结构重构
   - `docs/<简短主题>`：文档与说明完善
   - `test/<简短主题>`：测试补充与用例加固
3. **Commit 信息规范**：采用 Conventional Commits 风格，正文可使用简体中文：
   - `feat(discover): ...` / `fix(solve): ...` / `docs: ...` / `test: ...` / `chore: ...`
4. **保持 PR 聚焦**　功能和修复写 B 编号、任务编号、用例与关联反馈。纯治理、勘误和例行维护可直接写目的与验证方法。一次 PR 对应一个清晰目标。跨端契约和回归一起交付。先开 Draft，附改前改后、未测项与撤回方式。独立复核最新差异和检查结果后，维护者按授权合入。保留普通合并提交和原提交号，方便按历史定位与撤回。
5. **本机协作**　遵守[单仓分工和收尾](docs/WORKFLOW.md#workspace)。对齐主线用普通 `git merge origin/main`。提交和推送前按[隐私检查](docs/CI_GUIDE.md)核对新增内容和署名。

---

## 二、高风险改动必查规范

涉及以下范围，按 [.github/CODEOWNERS](.github/CODEOWNERS) 定位维护者并保留独立复核结果。单维护者项目由维护者决定合入，GitHub 检查以实际配置为准。

### 1. SQLite 数据库迁移（`packages/storage/migrations/fox/`）
- **严禁修改已合入的迁移文件，当前到 043**，也禁止改名或删除 `repositories`、`repo_ai_documents`、`repo_tags`、`annotations` 与 `v_public_*` 既有字段。
- 新增表或列须同步最新 `main` 后按顺序追加编号（以最新主线实际编号为准），并在 `apps/desktop/src-tauri/src/db/migrations.rs` 的 `MIGRATIONS` 中登记与补充迁移测试。
- **并发编号冲突处理**：若两名协作者在同一时间基于 `main` 追加了相同编号的迁移文件，后合并的 PR 先合入最新 `origin/main`，只顺延尚未合入的迁移编号，更新登记、兼容用例与文档后重跑测试。

### 2. AI 额度闸门与费用安全（`spend_guard.rs` / `jobs.rs`）
- 任何调用对话/生成模型的路径都必须走后台队列（`jobs.rs`）或经过 `spend_guard.rs`，不得新增绕过 `dailyBudgetTokens` 的自动调用。
- 新增付费能力必须默认关闭或显式标明代价，并在额度为 `0`、耗尽或离线时提供可用降级方案。

### 3. 凭据、本机 HTTP API 与内容安全
- 禁止把任何 GitHub Token、AI API Key、个人主机名、本机绝对路径（如用户主目录路径）或内部 IP 写入源码、测试夹具或文档。
- 本机 HTTP API（`local_api.rs`）必须保持仅监听 `127.0.0.1`、严格校验 `Host` 与拒绝携带 `Origin` 的浏览器请求。
- 解析外部 HTML、README 或粘贴文本时须采用线性有限状态逻辑与字符边界安全切分，并附带恶意构造输入测试。

### 4. 界面文案与内嵌资源路径
- 新增或修改界面文字、设置项前，请核对 [apps/desktop/DESIGN.md](apps/desktop/DESIGN.md)「文案与设置页写法」与 [docs/rebuild/文案审读.md](docs/rebuild/文案审读.md) 统一用词表。
- **禁止移动** Rust 通过 `include_str!` 编译引用的路径：`docs/rebuild/spec/*.json` 与 `docs/quality/embedding-golden.json`。

---

## 三、发起 Pull Request 前本地必跑验证

请至少确保以下本地检查全部通过（开发环境须使用隔离 `dev` 身份，勿触碰正式数据目录）：

```bash
tools/cards/run.sh web-build     # 共享包与桌面前端编译检查
tools/cards/run.sh web-test      # 前端 Vitest 单测（含文案守卫 old-terms.test.ts）
tools/cards/run.sh rust-fmt      # Rust 格式检查（可用 rust-fmt-fix 自动整理）
tools/cards/run.sh rust-test     # Rust 后端全量单测
tools/cards/run.sh script-test   # 门禁脚本测试
```

涉及核心交互流程或路由改动时，建议同时参照 [tools/dev-ui/README.md](tools/dev-ui/README.md) 补充运行隔离端到端验收 `tools/cards/run.sh ui-test`。

---

## 四、分发与贡献授权

- **分发**　日常开发以 `main` 为主线，Mac 安装包按[发布方案](docs/release/macos-trial-notice.md)提供。内部镜像按实际授权同步。提交中不得留下内网地址、私人账号路径或敏感配置。
- **许可证与贡献授权**：本仓库采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。向本仓库提交 Pull Request，即表示你确认所提交内容为本人原创或具备合法公开授权（不含未授权专有代码或商业机密），并同意你的贡献以仓库现行许可证条款发布。
