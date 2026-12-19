<div align="center">
  <img src="apps/desktop/public/icon.png" alt="Fox Stars Lab 应用图标" width="128" />
  <h1>Fox Stars Lab</h1>
  <p><strong>在 Mac 上整理 GitHub Stars 和工具推荐</strong></p>
  <p>收进来 · 看得懂 · 找得到 · 选得准 · 交出去给 AI 用</p>
  <p>
    <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-111827?style=for-the-badge" /></a>
    <a href="https://tauri.app/"><img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white" /></a>
    <a href="https://react.dev/"><img alt="React" src="https://img.shields.io/badge/React-19-087EA4?style=for-the-badge&logo=react&logoColor=white" /></a>
    <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-backend-B7410E?style=for-the-badge&logo=rust&logoColor=white" /></a>
  </p>
</div>

从 GitHub 同步收藏，或把群聊和帖子里的推荐保存起来。下次想找“能给图片批量加水印的工具”，可以从资料库查原文和说明，挑出要试的项目，再把要求和链接一起复制给 AI 助手。基础检索和生成交接单不需要模型。

[Mac 安装与更新](docs/release/mac-trial-checklist.md) · [产品能力与限制](docs/PRODUCT.md) · [版本和开发进度](docs/ROADMAP.md) · [项目资料入口](docs/README.md)

---

## 一、核心工作台

应用主界面收敛为 **5 大核心工作台 + 单层 6 页签设置**，无多余嵌套入口：

| 入口 | 核心职责 |
|---|---|
| **今日** | 展示需要优先关注与“值得先看”的收藏、整理进度与待办入口 |
| **资料库** | 按业务场景、我的状态（没看 / 想试 / 试过 / 在用 / 不要了）、中文说明状态、形态、维护状态多维筛选与排序；支持 `↑/↓` 与 `J/K` 导航、切页状态保持、查看/确认中文说明及一键「加入当前方案」 |
| **找方案** | 任务驱动检索：描述要解决的事（如“把群聊记录整理成日报”），结合本地匹配、维护状态提醒与可选 AI 精选，一键生成可直接复制给 Claude / Codex 等 AI 助手的**任务交接单**（Markdown / AGENTS.md / JSON） |
| **发现** | **热门趋势**（GitHub 今日飙升 / 本周热门 / 7 天新锐 / 30 天黑马 / HN Show 热门）、**自由搜索**（关键词 + 时间窗口 + 排序 + 语言）与 **按场景补缺**（经典高星 + 近 90 天新锐），支持复用已连接 GitHub 令牌 |
| **收集** | 整段群聊/帖子粘贴抽取 GitHub / 网页链接、抓取标题摘要、提取文中提及的 GitHub 项目，并支持通过本机 HTTP 接口接收外部投递 |
| **设置** | 单层 6 页签：**账号与同步** / **AI 设置** / **自动整理** / **备份与导出** / **外部连接** / **外观与关于** |

---

## 二、设计特性与边界

- **本地优先与凭据隔离**　收藏仓库、README 缓存、中文说明、笔记与收集箱全量保存在本机 SQLite（发布标签 `v2.1.1-fox.1` 到 039，开发主线迁移见[路线图](docs/ROADMAP.md)）。GitHub 令牌与 AI 密钥写入系统钥匙串，不落明文配置。
- **AI 花费**　每日额度默认为 0。一次性全部整理、单张重做单独确认。手动连接测试或包含模型探测的检查即使在零额度或暂停时也可能付费，详见[使用边界](docs/PRODUCT.md)。
- **收集与同步**　当前收集依赖 GitHub 账号。收集箱可明确在 GitHub 上 Star，已有远端收藏可只补本机同步。无账号独立保存还在计划中。
- **安全与只读兼容**：不可信网页/README 解析采用线性有限状态逻辑与安全切分；开发版（`com.foxwork.fox-stars-lab.dev`）与正式版（`com.foxwork.fox-stars-lab`）数据目录与钥匙串完全隔离。

---

## 三、开发与维护

从[项目入口](docs/README.md)查资料和目录用途。接手先读[协作守则](AGENTS.md)与[环境说明](docs/HANDOFF.md)。新想法先查[需求池](docs/backlog/README.md)，按[开发流程](docs/WORKFLOW.md#intake)记录和评估，查调用看[技术架构](docs/ARCHITECTURE.md)，按[测试计划](docs/TEST_PLAN.md)验证。提交前阅读[贡献指南](CONTRIBUTING.md)，敏感问题按[安全策略](SECURITY.md)反馈。

---

## 四、快速开始

### 桌面端使用（最终用户）

- 安装包以 GitHub Release 中的 DMG 为准。若尚无公开版本，最新版链接可能暂时打不开。
- [GitHub 最新版](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest) · [全部版本](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases) · [Mac 一分钟安装与更新](docs/release/mac-trial-checklist.md)。本轮面向 Apple 芯片的 Mac，当前内置组件要求至少 macOS 14。以发布页实际提供的 `.dmg` 和系统说明为准。
- 在「设置 → 账号与同步」连接自己的 GitHub 账号并同步收藏。需要 AI 功能时使用自己的服务商和密钥，按需设置额度。
- 安装和更新都将应用拖入「应用程序」。升级前先退出，选择「替换」即可。未公证的版本首次打开可能出现提示，按[安装说明](docs/release/mac-trial-checklist.md)确认来源后处理。

### 开发者本地运行与验证

环境要求：**Node.js >= 24**、**pnpm >= 11**、**Rust 工具链**（`cargo` / `rustfmt`）。

```bash
# 1. 启动隔离开发版（加载 dev 身份，不触碰正式库）
COREPACK_HOME="$PWD/.corepack" pnpm dev:desktop

# 2. 一次运行现有自动化与升级验收，先按 docs/HANDOFF.md 准备 Playwright
tools/cards/run.sh verify all

# 或按需单独运行以下步骤
tools/cards/run.sh web-build     # 共享包 + 前端类型检查与 Vite 构建
tools/cards/run.sh web-test      # 前端 Vitest 单元测试（含文案守卫）
tools/cards/run.sh rust-fmt      # Rust 代码格式检查
tools/cards/run.sh rust-test     # Rust 全量单元测试（排除 1 条钥匙串用例）
tools/cards/run.sh script-test   # 发布门禁脚本测试
tools/cards/run.sh ui-test       # Playwright 隔离端到端验收（见 tools/dev-ui/README.md）
```

> 请勿直接运行 `pnpm tauri dev`：该命令使用正式版 Bundle ID，会在调试期命中安全防护并退出。详细开发规范见 [CLAUDE.md](CLAUDE.md)、[AGENTS.md](AGENTS.md) 与 [docs/HANDOFF.md](docs/HANDOFF.md)。

---

## 五、许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。源码可用于个人学习、研究、非营利组织和非商业用途；涉及公司商业使用、商业再分发或商业产品集成前，须先核实并取得对应授权，同时保留原始许可证声明。

感谢 [Tauri](https://tauri.app/)、[React](https://react.dev/)、[Rust](https://www.rust-lang.org/)、[SQLite](https://www.sqlite.org/) 与相关开源社区项目。
