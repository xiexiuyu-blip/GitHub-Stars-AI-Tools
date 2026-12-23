<div align="center">
  <img src="apps/desktop/public/icon.png" alt="Fox Stars Lab 应用图标" width="128" />
  <h1>Fox Stars Lab</h1>
  <p><strong>把 GitHub 收藏和看到的推荐整理成自己的工具库。</strong></p>
  <p>想不起项目名时，按用途找回来，带着原文和笔记去试。</p>
</div>

## 下载 v2.2.2

| 电脑 | 安装包 | 安装说明 |
| --- | --- | --- |
| Apple 芯片 Mac，macOS 14 及以上 | [下载 Mac 版 v2.2.2（.dmg）](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.2.2/Fox-Stars-Lab_2.2.2_aarch64.dmg) | [安装与更新](docs/release/mac-trial-checklist.md) · 临时签名，未经 Apple 公证 |
| Windows 11 x64 | [下载 Windows 版 v2.2.2（.exe）](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.2.2/Fox-Stars-Lab_2.2.2_x64-setup.exe) | [首次安装](docs/release/windows-x64.md) · 首个公开 Windows 版本，安装程序未签名，尚未在干净的 Windows 11 真机上验证 |

更新前请在「设置 → 备份与导出」备份资料，退出应用后手动安装。可在[发布页](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.2)下载 `SHA256SUMS` 核对文件。

[后续计划](docs/ROADMAP.md#public-roadmap) · [反馈与建议](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues/new?template=issue.yml) · [全部版本](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases)

## 第一次用，从这里开始

**只想存一条推荐？** 打开「收集」，粘贴帖子、文字或链接，保存原文。无需登录，回来时在「收集」里按关键词找。保存不会自动点 Star，单独收下的条目也不会自动出现在「资料库」或「找方案」。

**已经在 GitHub 收藏过很多项目？** 在「设置 → 账号与同步」连接 GitHub 并同步 Stars。到「资料库」筛选项目、查看中文说明和推荐出处，给想试的工具做个标记。

**想用收藏解决问题？** 在「找方案」输入“批量制作文章封面”，从已同步的收藏里核对候选，选好后预览并复制交接单，决定是否发给 AI 助手。

![找方案界面，左侧按用途选择两个工具，右侧预览交接单](docs/images/solve-v2.2.1.png)

<details>
<summary>展开查看资料库中的中文说明、推荐出处和「怎么试」入口</summary>

![资料库界面，查看工具说明和推荐出处](docs/images/library-v2.2.1.png)

</details>

两图来自 v2.2.1 前端的浏览器演示，项目、来源和检索结果为示例数据。AI 精选可关闭，当前版本暂停自动整理也会暂停精选。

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

<a id="五许可证"></a>

## 许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。源码可用于个人学习、研究、非营利组织和非商业用途；涉及公司商业使用、商业再分发或商业产品集成前，须先核实并取得对应授权，同时保留原始许可证声明。

感谢 [Tauri](https://tauri.app/)、[React](https://react.dev/)、[Rust](https://www.rust-lang.org/)、[SQLite](https://www.sqlite.org/) 与相关开源社区项目。
