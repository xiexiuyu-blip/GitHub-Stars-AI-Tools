<div align="center">
  <img src="apps/desktop/public/icon.png" alt="灵狐仰星，Fox Stars Lab 图标" width="112" />
  <h1>Fox Stars Lab</h1>
  <p><strong>想不起项目名时，按用途找回你收藏的 GitHub 工具。</strong></p>
  <p>
    <a href="#下载与安装">下载 Mac / Windows 版</a> ·
    <a href="docs/ROADMAP.md#public-roadmap">接下来做什么</a> ·
    <a href="https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues/new?template=issue.yml">提个建议</a> ·
    <a href="#五许可证">许可证</a>
  </p>
</div>

我经常给 GitHub 项目点 Star。等到真要给一批图片去背景，只记得几个月前存过一个好用的工具。叫什么？在哪篇帖子里看到的？上次试过，为什么又换了一个？

我做这个小工具，想让下次的自己少翻几页历史记录。看到推荐先收好，试过就留一句心得，下次直接搜「抠图」。

## 下载与安装

| 电脑 | 安装包 | 安装说明 |
| --- | --- | --- |
| Apple 芯片 Mac，macOS 14 及以上 | [下载 Mac 版 v2.3.1（.dmg）](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.3.1/Fox-Stars-Lab_2.3.1_aarch64.dmg) | [安装与更新](docs/release/mac-trial-checklist.md) · Ad-hoc 临时签名，未经 Apple 公证 |
| Windows 11 x64 | [下载 Windows 版 v2.3.1（.exe）](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.3.1/Fox-Stars-Lab_2.3.1_x64-setup.exe) | [安装与更新](docs/release/windows-x64.md) · 安装程序和应用均未签名，尚未在干净的 Windows 11 真机上验证 |

[v2.3.1 发布说明](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.3.1) · [下载校验文件 SHA256SUMS](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.3.1/SHA256SUMS)。应用会提醒你有新版本，安装包需要手动下载和安装。

**升级前先做整库备份。** 备份完成后完全退出应用（Mac 按 ⌘Q），再用上方安装包覆盖安装。

- **从 v2.3.0 升级**，在「设置 → 备份、恢复与导出」点「现在备份」。沿用原资料库（046 → 046），按需和后台两项额度都保留。之前已授权、仍在排队的整理任务，重新打开应用后可能继续并产生用量。想先停用，升级前可在「设置 → 额度与自动整理」点「暂停全部付费 AI」。
- **从 v2.2.2 升级**，在「设置 → 备份与导出」点「现在备份」。首次打开时资料库会从 043 升到 046，原后台整理额度保留，新增的按需额度默认关闭。

正常升级无需手动恢复。只有选择用整库备份替换当前资料库时，按需和后台两项日额度才会清零，旧的单张重做和整批整理授权也会失效。历史费用记录会保留。

## 可以从这几件事试起

> 三张图均实拍自 v2.3.0 的隔离演示环境，项目名、封面、星数和试用记录都是示例。

**先存一篇推荐帖。** 打开「收集」，粘贴原文或链接就能保存，不需要账号。帖子里有存过的项目时，点「只选新项目」就能跳过它们。存到本机不会自动替你点 Star。想整理自己的 GitHub 收藏，再连上账号同步到资料库。

**想找个新工具，去「发现」。** 在「中文找工具」里试试“最近半年还有维护、有 Windows 安装包的字幕工具”，再点开依据看安装包和项目说明。看到「待确认」时，点回原文核对。常看的主题可以在「主题频道」里设置。

![发现里用中文找工具，核对筛选条件和项目依据](docs/images/discover-v2.3.0.png)

**看不懂英文说明时，切到「中文阅读」。** 逐段看译文，安装命令和代码保留原样。试完写一句“字幕时间轴很准，但处理长视频有点慢”，下次就知道该不该用它。

![在资料库读中文说明，核对原始命令并查看试用记录](docs/images/reading-v2.3.0.png)

**手里已有不少工具，到「找方案」里挑。** 写下这次想做什么，选好用得上的工具，先看交接单，再决定要不要复制给你常用的助手。

![找方案里挑选已收藏的工具，在右侧预览交接单](docs/images/solve-v2.3.0.png)

## 哪些操作会联网，哪些可能花钱

- **不配 AI 也能用。** 收藏资料、收集记录和笔记保存在本机。可以本机查找、做笔记、生成交接单。同步 Stars、查公开项目、读取网页和检查更新会联网。
- **用自己的模型服务。** 中文找项目会把问题、筛选条件和日期交给你配置的服务，再用生成的关键词搜 GitHub。用 AI 起草频道条件会发送你填写的主题。翻译和整理会发送相应的项目文字。「找方案」里的 AI 精选默认关闭，开启后会发送需求和候选资料。如果另选了云端向量服务，用于匹配的文字也会发送给它。请不要在问题中填写隐私信息。
- **先看额度再使用。** 「设置 → 额度与自动整理」分开管理按需使用和后台整理。即使按需额度为零，测试连接也可能收费。单独重做和一次性整理也可能产生费用。想停止新的付费请求，请点「暂停全部付费 AI」。已经发出的请求仍可能计费。
- **分享前看一眼内容。** 导出或上传到 GitHub 私密 Gist 可能包含笔记和标签。Gist 只备份部分资料，换电脑前请另做整库备份。[了解数据和费用](docs/PRODUCT.md#everyday)

## 反馈和开发

[查看已有反馈](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues) · [需求池](docs/backlog/README.md) · [项目文档](docs/README.md) · [贡献指南](CONTRIBUTING.md) · [协作守则](AGENTS.md)

告诉我你用的系统和软件版本、想做什么、在哪一步卡住了。截图请先遮住账号、路径和私密内容。[安全问题请私下反馈](SECURITY.md)。

### 本地运行与验证

需要 Node.js 24 或更高版本、pnpm 11 或更高版本和 Rust 工具链。先按[开发指南](docs/HANDOFF.md)准备依赖和 Playwright。

```bash
COREPACK_HOME="$PWD/.corepack" pnpm dev:desktop
tools/cards/run.sh verify all
```

请使用上面的隔离开发入口。直接运行 `pnpm tauri dev` 会使用正式应用标识。

<a id="五许可证"></a>

## 许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。源码可用于个人学习、研究、非营利组织和非商业用途。涉及公司商业使用、商业再分发或商业产品集成前，须先核实并取得对应授权，同时保留原始许可证声明。

感谢 [Tauri](https://tauri.app/)、[React](https://react.dev/)、[Rust](https://www.rust-lang.org/)、[SQLite](https://www.sqlite.org/) 与相关开源社区项目。
