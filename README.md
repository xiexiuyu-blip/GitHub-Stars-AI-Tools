<div align="center">
  <img src="apps/desktop/public/icon.png" alt="Fox Stars Lab 应用图标" width="128" />
  <h1>Fox Stars Lab</h1>
  <p><strong>把 GitHub 收藏和看到的推荐整理成自己的工具库。</strong></p>
  <p>想不起项目名时，按用途找回来，带着原文和笔记去试。</p>
</div>

[下载 Mac v2.2.1](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.2.1/Fox-Stars-Lab_2.2.1_aarch64.dmg) · [安装与更新](docs/release/mac-trial-checklist.md) · [后续计划](docs/ROADMAP.md#public-roadmap) · [反馈与建议](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues/new?template=issue.yml)

**适用设备**　Apple 芯片 Mac，macOS 14 或更高版本。使用临时签名，未经 Apple 公证。可从[正式发布页](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.1)下载 `SHA256SUMS` 核对安装包。更新提醒会带你去下载，退出应用后手动拖入「应用程序」替换。

**Windows 11 x64 正在开发**，尚无正式安装包。两端可以分别发布，请按[全部版本](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases)里实际提供的安装包选择。

## 第一次用，试着找回一个工具

1. **存下推荐**　打开「收集」，粘贴帖子、文字或项目链接，保存原文。没连 GitHub 也能先收下，保存不会替你点 Star。
2. **整理收藏**　想找过去点过 Star 的项目，在「设置 → 账号与同步」连接自己的 GitHub。到「资料库」搜索关键词、看 README、记下为什么想试。
3. **拿去用**　比如只记得“图片加水印”，在「找方案」里检索并核对原文，选出想试的项目，预览后复制给 AI 助手。回到「今日」看待办，在「发现」浏览更多项目。

## 数据、费用与许可

- **本机保存**　收藏资料、笔记和收集记录存放在本机。同步和在线发现需要联网。使用外部 AI 前先看[会发送什么、哪些操作可能收费](docs/PRODUCT.md)。
- **AI 可选**　基础检索和生成交接单不需要模型。每日自动额度默认 0。一次性整理、单张重做另行确认，模型连接测试也可能产生费用。
- **使用范围**　源码按 [PolyForm Noncommercial 1.0.0](LICENSE) 提供。请勿在公开反馈里贴令牌、私人笔记或未遮挡的截图。[安全问题请私下反馈](SECURITY.md)。

## 参与改进

[看已有反馈](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues) · [需求池](docs/backlog/README.md) · [项目文档](docs/README.md) · [贡献指南](CONTRIBUTING.md) · [协作守则](AGENTS.md)

提建议时，写下当时想做的事、卡住的地方和期望结果就够了。请区分你用的电脑和你要找的工具所支持的平台。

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

## 许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。源码可用于个人学习、研究、非营利组织和非商业用途；涉及公司商业使用、商业再分发或商业产品集成前，须先核实并取得对应授权，同时保留原始许可证声明。

感谢 [Tauri](https://tauri.app/)、[React](https://react.dev/)、[Rust](https://www.rust-lang.org/)、[SQLite](https://www.sqlite.org/) 与相关开源社区项目。
