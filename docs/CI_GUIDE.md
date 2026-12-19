# Fox Stars Lab 本地开发与 CI 接入指南

协作顺序为主仓短分支 → 本地检查 → Draft PR → 核对最新检查和独立复核 → 维护者按授权合入 → 更新本地主线。触发条件查 [ci.yml](../.github/workflows/ci.yml)，实际分支规则按当时 GitHub 配置核对。GitHub Release 的步骤见[发布方案](release/macos-trial-notice.md)。

## 1. 从本地开发接入 CI

1. 先按[工作区规则](WORKFLOW.md#workspace)核对当前分支、写入人和未提交改动。接续已有任务沿用原分支。新任务在工作区可切换时同步 `origin/main`，从最新主线创建短分支。
2. 在本机跑[测试计划](TEST_PLAN.md)指定的检查，逐文件暂存，复核 `git diff --cached --check`、`git diff --cached` 和下方的隐私检查。已有待提交内容必须核对归属。
3. 获准推送时，先核对目标、提交范围和署名。新分支向 `origin` 推送，开指向 `main` 的 Draft PR。追加修改在同一分支提交。在 Checks 核实对应提交的结果和未测范围。
4. 对齐主线时先 `git fetch origin`，再在任务分支执行 `git merge origin/main`，复查冲突和受影响测试。维护者按[贡献指南](../CONTRIBUTING.md)使用普通合并提交。合入后核对结果、主线 CI 和本地独有改动，再快进本机 `main`。其他镜像同步依照实际授权执行。

## 2. 了解触发条件和检查结果

| 你的操作 | 当前工作流如何运行 |
|---|---|
| 推送 `feat/**` / `fix/**` 开发分支（即使还没开 PR） | 自动运行全套 4 项 Checks |
| 创建指向 `main` 的 PR（含 Draft），或向该 PR 推送新提交 | 自动运行全套 4 项 Checks（若同时属于 `feat/**` / `fix/**`，会各自产生一次 `push` 与 `pull_request` 检查） |
| PR 合入 `main` | 自动运行全套校验，守卫主线质量 |
| 其他分支想在开 PR 前单独验证 | 有仓库写权限时，在 **Actions → CI → Run workflow** 选择对应分支手动触发 |

在 PR 的 **Checks** 或仓库 **Actions** 中会看到以下 4 项作业（定义见 [ci.yml](../.github/workflows/ci.yml)）：

| 检查名称 | 检查内容 |
|---|---|
| `Web Build, Unit Tests & Hygiene` | 共享包与前端 TypeScript/Vite 构建、Vitest 单测（含文案守卫）、脚本测试及文档脱敏检查 |
| `Rust Format Check` | Rust 源码 `cargo fmt --check` 格式校验 |
| `Rust Check & Unit Tests` | Linux 环境 Cargo 编译检查与全量后端单测（跳过 1 条依赖 macOS 钥匙串的用例） |
| `UI Browser Acceptance` | Chromium 接入隔离测试夹具跑端到端 UI 验收（含窄窗口、深色模式、收集/发现/资料库回归等） |

检查失败时，先点开第一个失败步骤查看日志。如果 `UI Browser Acceptance` 失败，可在该次运行的 **Artifacts** 中下载 `ui-acceptance-failure`（包含 `results.json` 与失败现场截图）。修复并推回同一分支后，PR 上会自动更新新一轮结果。

> **平台说明**　这里的检查在 Linux 上运行。Mac 原生权限、打包、安装、升级及公开下载需分别验证。旧版 [release.yml](../.github/workflows/release.yml) 涉及其他平台和产物，当前 Mac 分发路径见[发布方案](release/macos-trial-notice.md)。

---

## 3. 推送前在本地跑全套检查

本地运行 `tools/cards/run.sh verify all`，覆盖下方各项、Node 脚本和受测提交的全部日常浏览器旅程。CI 的 `UI Browser Acceptance` 与本地共用[验收编号检查](../tools/cards/verify.py)，要求进程成功、编号完整且唯一、结果全部通过。五项升级验收在日常中各执行一次。`verify all` 从本轮日常结果单列五项，`verify upgrade` 可独立构建并只运行五项。见[测试计划](TEST_PLAN.md)。[同步域](SYNC_COMMANDS.md#access)的权限反例由 Python 脚本测试检查，Rust 与前端共用一份样本。macOS 的 `sync-native` 是独立专项，常规 CI 和 `verify all` 不启动原生窗口。

准备好 Node.js `>= 24`、pnpm `>= 11` 与 Rust 稳定版工具链后，在仓库根目录**统一使用 `tools/cards/run.sh`**（内置离线 `COREPACK_HOME="$PWD/.corepack"` 与防误连网配置，详见 [HANDOFF.md](HANDOFF.md)）：

```bash
# 如需首次在本机/CI 安装依赖，使用仓库内置 Corepack 离线配置：
COREPACK_HOME="$PWD/.corepack" COREPACK_ENABLE_NETWORK=0 pnpm install --frozen-lockfile

tools/cards/run.sh web-build
tools/cards/run.sh web-test
tools/cards/run.sh rust-fmt
tools/cards/run.sh rust-check
tools/cards/run.sh rust-test
tools/cards/run.sh script-test
```

本机运行 Playwright 隔离浏览器验收前，需先完成 `tools/cards/run.sh web-build`，再参照 [浏览器验收说明](../tools/dev-ui/README.md) 指定本地 Chrome / Playwright 路径并执行 `tools/cards/run.sh ui-test`。

---

## 4. 让修过的 Bug 持续受 CI 保护

1. 复现问题时，顺手记下所在页面、操作顺序、实际结果与预期结果。
2. 用 [acceptance-fixture.js](../tools/dev-ui/acceptance-fixture.js) 中的确定性测试替身或临时 SQLite 构造先失败、再通过的回归测试：
   - **界面/状态竞态/交互流程**：补进 [acceptance.mjs](../tools/dev-ui/acceptance.mjs) 或前端 Vitest 单测；
   - **数据结构/迁移/去重/接口契约**：补进对应 Rust 模块单测或 `db/migrations.rs` 升级测试。
3. 修复时把回归用例加入 CI 执行的套件，核对作业日志中确实命中该用例。
4. 需要 Codex 协助排查失败 CI 时，可在对话中附上 PR 或 Actions 运行链接及预期表现，例如：

> 请查看这个 PR 的 CI 失败日志（附链接），在本地复现并补一条回归测试，修复验证后推送到原开发分支，我确认后再合并。

---

<a id="新增内容的隐私检查"></a>

## 5. 复核与新增内容的隐私检查

同一个头提交出现 8 个结果时，先区分分支推送与 PR 事件各自的 4 项作业。一次事件的通过不能消除另一次的失败。记录首次失败、复现条件及重跑原因，核对当前合入目标对应的结果。按 [AGENTS.md](../AGENTS.md) 复核命令权限、预算、兼容和用户资料边界。

提交前执行 `python3 -B tools/cards/privacy_check.py --staged` 检查暂存区。推送前检查当前 HEAD，已有分支用 `--base <该分支远端当前提交>`，首次推送用 `--base origin/main --merge-base`。先同步所需的远端引用，确保本地有完整历史。检查覆盖基线尚未包含的每个可达提交、合并中新写入的内容和最终差异。首次推送从和主线的共同祖先比较最终差异。即使后续提交删除了敏感行，前面的提交仍须通过。

CI 使用同一检查器。PR 以目标提交为基线，已有分支推送以前一提交为基线，首次推送与主线比较。无法读取基线或必要历史时返回 2，发现敏感内容时返回 1。CI 在提交上传后才运行，公开前应先在本机完成范围检查。

检查覆盖新增文本的用户目录、非示例邮箱、常见凭据形态、Authorization 请求头中的 Bearer、Basic 和 token 实值、X-API-Key 实值和本机网络标识。可提交变量引用和不含凭据的请求头示例。输出只有规则、文件和行号。示例请使用保留域、`$HOME` 或合成用户 `fixture-user`，公开署名保留在许可文件或标明版权的行内。

图片新增或替换会收到 `review-image` 提示。提交前用原尺寸人工复看并检查缩略图和元数据。有个人内容时，在本机用不透明像素覆盖或换取合成截图，再用离线 OCR 复核。提交仍使用同一份已复核文件。

项目维护者按 [GitHub 提交邮箱说明](https://docs.github.com/en/account-and-profile/how-tos/email-preferences/setting-your-commit-email-address) 配置本仓的 GitHub noreply 邮箱。提交前后均应核对作者、提交者和共同作者，特别留意本地环境变量和 GitHub 网页提交各自采用的设置。
