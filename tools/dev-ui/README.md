# 界面验收工具

## 当前可重复的隔离验收

`acceptance.mjs` 验收生产构建的页面，`acceptance-fixture.js` 替换 Tauri、剪贴板和数据。无需启动开发 App，不访问真实库、账号、预算或 AI。使用独立 Chrome 上下文，仅允许随机本地端口；结束时关闭浏览器与临时 HTTP 服务。

```bash
cd <repo-root>
tools/cards/run.sh web-build
FSL_BROWSER_CHANNEL=chrome \
FSL_PLAYWRIGHT_PATH=<playwright-path> \
FSL_ACCEPTANCE_OUT=<output-dir> \
tools/cards/run.sh ui-test
```

可设置 `FSL_BUILD_DIR` 指向另一份已构建的 `apps/desktop/dist` 来作原版对照。默认查找现有 `playwright` 包与浏览器。输出 `results.json` 以及截图，任一操作失败返回非零退出码。默认执行全部日常旅程，编号以当前提交的 [verify.py](../cards/verify.py) 为准。原 01–25 涵盖主流程和失败恢复。UI-01 至 UI-05 直接调用整组升级验收。[26–43](sync.mjs) 检查同步期间的交互，[44–59](flow.mjs) 检查交接单，[60–83](flow-session.mjs) 检查账号与复制顺序，[84–92](library-navigation.mjs) 检查资料库跳转，[93–113](library-reading.mjs) 检查阅读状态和分页，[114–120、128](library-target.mjs) 检查同步定位与返回，[121–127、129–130](library-receipts.mjs) 检查跨页写入和撤销。UI-01 的 `evidence.reads` 记录列表与详情，26 另记今日读取。43 单独检查 `list_scenarios`，按后端的全场景标记显示「偏少」。

177–186 另由 [收集箱重新核对旅程](inbox-recheck.mjs)检查。运行 `ui-test --inbox-star` 时，本机会先用仓内 Rust 测试从临时 SQLite 生成列表和详情；CI 使用同次 Rust 作业产生的合成数据。需要已完成 `web-build` 并具备 `rust-test` 的离线依赖，不读取个人资料或固定的本地验收文件。

`tools/cards/run.sh ui-test --trial-inbox` 在 188–192 检查长列表视口回执、仓库定位、提示优先级、紧凑空预览和换主警示。新版提示与收藏和撤销同时到达时，用真实按键和点击核对撤销及导航。194 在收藏后切换到已入库，验证旧提示消失、归档仍可撤销且行内能打开正确仓库。

| 日常编号 | 保护的行为 |
| --- | --- |
| UI-01、26 | 资料库手动同步、今日启动自动同步。提交先于命令返回，重复通知只刷新一次，详情和焦点保留 |
| 27、28 | 保留筛选和确认框，读取失败可本地重试。同一时间戳的两次同步、漏事件、零新增、失败与迟到详情 |
| 29、30 | 切筛选后丢弃迟到列表，今日读取失败后重试。命令面板同步、三页滚动锚点及移除后选相邻项 |
| 31、32 | 切换合成账号后忽略旧事件和返回。先切走再切回、刷新中修改阅读状态，旧请求不能覆盖新结果 |
| 33 | 一次新增 251 条时保留跨页详情，首屏最多查两次列表。加载原行后无重复，修改状态后正常退出筛选 |
| 34–37 | 延迟列表或详情，改选第 80 条后被挤到第 81 位。只复查最新 ID，加载更多后仍唯一。移除或不再符合筛选时改选相邻项 |
| 38–40 | 入库后归类才发生，筛选、计数、今日卡片和详情标签及时更新。重复、迟到、错账号、漏通知、旧列表晚返回和无变化分别验证 |
| 41、42 | 页外详情读取失败，重试只读原项目。归类抢在首次列表之前完成，仍提示一次筛选外新增 |
| 43 | 搜索优化全场景 14 → 15 → 14，局部只剩 1 条时仍按后端全场景标记「偏少」。模拟场景读取失败并本地重试 |
| UI-02、44–47、49 | 改题、清空、改回、切页、旧生成和失败晚到。用剪贴板原文检查抽屉迟到和正常单工具复制 |
| 48 | 两句任务、工具顺序反转，用工具与直接交接各验三种格式。JSON 检查 `task.problem`、`task.mode` 和工具顺序。实际后端文本另用 [Rust 测试](../../apps/desktop/src-tauri/src/packs/tests/flow.rs) 验证 |
| UI-05、50–52 | 保留增删、全取消和主次顺序。后备仍可选，失效点名，不用默认项补齐。空选和主动进入直接模式分别验 |
| 53–57 | 精选与搜索乱序，重试、切页、同页命令面板重开和默认推荐 |
| 58、59 | 中断重查时从资料库追加工具，直接模式重新加入原工具时回到工具清单且不重复 |
| 60–63 | A 未提交文字不能混进 B 新工具，已提交草稿不能在 B 恢复。断开、同 ID 重连、当前连接同步失效和旧生成迟到 |
| 64–67 | 令牌清理失败但清库成功、离线清库、同账号正常同步与普通网络失败、旧搜索晚于新账号从今日追加 |
| 68–73 | 今日、资料库正常复制后再挂起一次。切页、换账号、复制怎么试、改选与快捷键、同工具再复制。比对实际文字和写入次数 |
| 74–77 | 主动加入默认项视为手选。单工具首句摘要提示、抽屉等待时键盘复制交接单、窄屏返回 |
| 78–83 | 旧 README 在换账号或同 ID 重连后报 401、旧 Gist 失败、当前连接失效、普通网络失败、旧断开回执最后返回。账号与草稿一起核对 |
| UI-03、84–87 | 键盘、鼠标按 ID 区分近似项目，同词重选、回车搜词与焦点还原。第 120 条的筛选、排序、选项和位置恢复。项目移除后同步仍不误选 |
| 88–92 | 窄屏详情、迟到跳转、换号、改名后页外定位、同步期间改选后切页 |
| UI-04、93–98 | 0、1、79、80、81、161 条的真实阅读筛选。改首行、末行或第 80 条，撤销后继续翻页，逐项核对顺序与数量 |
| 99–103 | 迟到计数、过期追加页、零条与失败回执、读取失败保留原范围并仅重查本地 |
| 104 | 首次场景读取时触发同步，后一次失败后放行旧响应。结束加载提示，重试恢复 5 条，实际同步仅 1 次 |
| 105–109 | 两行写入回执反序、撤销零条、跨页和换号、旧详情晚于写回、在今日撤销及防止旧操作覆盖新状态 |
| 110–113 | 窄屏移出末项、同项连续标记、后一次失败仍可撤销前一次、恢复时读取失败后重试 |
| 114–120 | 同 ID 改名、非首项和页外重现，首页插入两条后返回原行，鼠标、键盘与改词优先 |
| 121–127 | 抽屉新写入先于旧回执完成，撤销同步到抽屉，第二次写入失败或零条仍能撤销第一次，今日切筛选不丢计数 |
| 128 | 720×560 下从 120 详情跳到 160，返回 120 详情再返回列表，原行位置偏差不超过 1 像素 |
| 129–130 | 「想试」已显示成功，「在用」保存中点撤销。失败后再点可回没看，成功后再点只回想试，核对实际三次请求 |
| [131–132](sync-contract.mjs) | 注入 [Rust 同步样本](sync-wire.json)，校验错号、迟到事件、两阶段刷新与旧摘要登录名兜底 |
| [133–135](sync-entries.mjs) | 设置直接同步与动态按钮、失败重试、自检与备份分流，欢迎页连接后再同步，旧选中项重试单仓 README |
| [136](sync-reads.mjs) | 5,001 项启动、进入资料库、新增 1 项。记录各阶段命令数、实际分页返回行数和首行可点击耗时 |

沿用上方构建和环境变量，`tools/cards/run.sh ui-test --sync-reads` 另开五个全新上下文，结果在 `FSL_ACCEPTANCE_OUT` 的 `results.json` 中。比较[基线](../../docs/SYNC_COMMANDS.md#reads)时核对最终项目和读取范围，不要求重复旧列表开销。

所有连接、清库、README 和 Gist 操作均由页面内的 Tauri 替身处理。剪贴板写入只记录到当前测试上下文。

### macOS 试用新版提醒 171–176、187

187 在同一浏览器存储中关闭开关，分别重开同版和模拟升级版；对照归焦前后真实 `config`、`check` 命令与手动检查。

`tools/cards/run.sh ui-test --macos-notice` 在宽窄隔离窗口用可控时钟与宿主替身验更新提醒。它不访问 GitHub Release 或真实清单。前后台用例要求浏览器实际失焦并重新归焦：本机可用完整 Chrome；Linux CI 用 `FSL_BROWSER_HEADED=1` 在 Xvfb 内运行完整 Chromium，不用无标签激活能力的 headless shell，也不合成焦点事件。另跑 `tools/cards/run.sh ui-test --macos-notice-wire`：先运行 Rust 回环 GET 专项，再将当次真实序列化结果送入新浏览器上下文，核对版本、日期、中文说明、原渠道文案和零安装调用；传输日志保存在本次验收目录。原生读取、权限与不跟随重定向另用 `rust-test macos_notice` 和 `sync-native` 核对。

### 升级回归

先按上文完成构建。需要指定 Playwright 和 Chrome 时，沿用上面的环境变量。单独运行升级验收只执行 [upgrade.mjs](upgrade.mjs) 中的 5 项。默认日常包含这五项。`verify all` 只启动一轮浏览器，从本轮日常结果提取升级报告并标明 `derivedFrom`，失败截图仍在日常目录。CI 和 `verify` 会校验编号集合及结果。直接执行 `ui-test` 适合定位问题，正式验收用 `verify`。

```bash
out="$(mktemp -d)"
FSL_ACCEPTANCE_OUT="$out" tools/cards/run.sh ui-test --upgrade
```

| 编号 | 操作 | 通过条件 |
| --- | --- | --- |
| UI-01 | 停在资料库，点击同步，夹具新增一条收藏 | 不切页即可看到新项目，列表只出现一次，总数变为 5，原详情更新，列表和详情各重读一次 |
| UI-02 | 复制「制作封面」的交接单，把任务改为「剪辑视频」 | 修改后复制按钮立即禁用，剪贴板原文不变。提交后只能复制新任务 |
| UI-03 | 资料库筛到「待 AI 整理」，按 ⌘K 选中已整理的 cover | 直接打开 cover 详情，不受之前的筛选影响 |
| UI-04 | 筛出 81 条「没看」，在已加载的 80 条中把首条改为「想试」 | 当前页补上第 81 条，按原顺序完整显示第 2 至 81 条 |
| UI-05 | 在找方案中取消一项、手选另一项，同题再点「找」 | 再次复制的 JSON 保留选中项与顺序。基线第 17 项仍要求通过命令面板显式新建任务时重新选取 |

脚本会继续执行其余用例，任一失败以非零状态退出。查看 `$out/results.json` 中的 `results` 数组，每项使用 `name` 和 `passed` 记录编号与结果。失败项另含 `error` 和 `pageErrors`，同目录保留对应的 `UI-01-failed.png` 等截图。自动验收时核对 5 个编号均存在、均通过及进程退出码。浏览器夹具只验证界面交互，原生权限、数据库写入和 GitHub 实际同步需另行验收。

`tools/cards/run.sh script-test` 覆盖校验脚本、任务与用例编号、发布演练。发布演练只在临时目录替换 Git、构建和预算文件，不执行实际发布。

以下保留旧工具说明作参考；旧 App/真实数据操作仍需对应授权，不能因这里有命令就直接执行。

---

# 看真实界面的小工具（macOS）

**为什么有它**：开发版（`pnpm dev:desktop`）是没有 bundle id 的裸可执行文件，computer-use 控制不了它；而「页面能打开、测试通过」不等于「界面能用」。2026-10-02 之前，这个项目从没人真正看过自己做出来的界面。这里的工具只用系统自带能力：窗口截图，加辅助功能接口按名称点按钮、给输入框赋值。

**前提**：运行它们的应用（Claude 桌面版或终端）已在「系统设置 → 隐私与安全性」里获得**屏幕录制**和**辅助功能**权限。

## 编译（一次）

```bash
cd <repo-root>
swiftc -O -o /tmp/winlist tools/dev-ui/winlist.swift
swiftc -O -o /tmp/axui tools/dev-ui/axui.swift
```

## 用法

```bash
PID=$(pgrep -f "target/debug/gsat-desktop" | head -1)

/tmp/winlist                         # 找到窗口 id 和位置（标题应为 Fox Stars Lab Dev）
/tmp/axui move  $PID 0 40            # 把窗口挪到屏幕空白处（被盖住时 WebKit 会停止渲染，截图是旧的）
/tmp/axui front $PID                 # 置前
/tmp/axui dump  $PID                 # 列出可点的按钮、链接、输入框
/tmp/axui dump  $PID --all           # 列出所有有文字的元素
/tmp/axui press $PID 资料库           # 按名称包含「资料库」的第一个按钮；末尾可加序号，如 press $PID 资料库 1
/tmp/axui settext $PID "搜索" "小红书" # 给占位符或名称为「搜索」的输入框赋值
/tmp/axui text  $PID                 # 按顺序打印页面上的文字（读结果用）

screencapture -x -o -l <窗口id> /tmp/shot.png   # 只截这个窗口
```

## 注意

- `axui` 只认标题含 `Fox Stars Lab Dev` 的窗口，不会操作正式版。
- 只在 dev 版上用。会写库的按钮（把当前页标为想试、加入收集箱、生成建议卡和分类、重试失败任务、备份、导出）不要乱点；点之前先 `.backup` 一份 dev 库。
- 旧版曾有命令面板（⌘K）无法用 `Escape` 关闭的问题；批次 A 已修复并通过隔离页面验证，原生窗口仍需发布后验证。

## 假后端看界面（mock-host）

不碰开发版、开发库和钥匙串，在浏览器里看新界面、读页面报错、换窗口宽度：

```bash
# 前提：开发版已经在跑（vite 在 127.0.0.1:1420）
python3 tools/dev-ui/mock-host/serve.py 38413
# 然后用浏览器打开 http://127.0.0.1:38413/
```

- `serve.py` 把 vite 原样转发，只在首页里先塞一段 `shim.js`，让页面以为自己跑在 Tauri 里。
- 所有后端命令由 `shim.js` 里的假数据回答；没写的命令 `list_*` 返回 `[]`，其余返回 `null`，并在控制台打 `[mock]` 提示。要看某个页面的真实数据形状，就在 `HANDLERS` 里补一个。
- 不转发 websocket，热更新不起作用，改完代码刷新页面即可。
- 真正的 WKWebView 里的渲染（字体、窗口被盖住时停止绘制等）仍要用上面的窗口截图方法看一眼开发版。
- 注意：开发窗口被别的窗口完全盖住时，WebKit 会停止绘制，截图会是一片空白或旧画面（看起来像「白屏」），先用 `axui front <pid>` 把它拉到最前面再截图。

### 真后端桥：假外壳 + 真 Rust 代码 + 开发库副本

`serve.py` 带第三个参数时，页面里的命令先交给「真后端桥」回答（桥在 `review-harness/review_dump.rs` 里，跑真的 `library_view`、`solve`、`inbox_view`、`packs`、`card_handler` 等函数，数据库是**开发库的副本**），桥不认识的命令才退回 `shim.js` 的假数据：

```bash
python3 tools/dev-ui/mock-host/serve.py 38415 http://127.0.0.1:1422 http://127.0.0.1:38500
```

## 用真数据验收（review-harness）

`tools/dev-ui/review-harness/review_dump.rs` 是总控的临时审核夹具，**不编译进仓库**。用法：

1. 建一个临时工作区（例如 `git worktree add -b review/tmp ../fox-stars-lab-wt/_review fox-integration`），克隆编译缓存（`cp -c -R <集成区>/apps/desktop/src-tauri/target <临时区>/...`）并把 `apps/desktop/dist` 拷过去（否则 `tauri::generate_context!` 编译失败）。
2. 把 `review_dump.rs` 放进 `apps/desktop/src-tauri/src/`，在 `lib.rs` 里加 `#[cfg(test)] mod review_dump;`（这两处都**不要提交**）。
3. 取开发库副本：`cp` 开发库的 `.sqlite3`（和 `-wal`）到草稿目录，不要碰开发目录里的原文件；正式库目录只能 `stat`。
4. 三个 `#[ignore]` 测试，都要环境变量 `FSL_REVIEW_DB`（副本路径）和 `FSL_REVIEW_OUT`（输出目录），**测试名要写全**（`review_dump::review_dump` 只是 dump；过滤词 `review_dump` 会连 `review_server` 一起启动，它会一直阻塞）：
   - `review_dump::review_dump`：对副本跑迁移、种子、规则归类和所有新后端函数，把真实结果存成 JSON，并打印耗时。
   - `review_dump::review_server`：在 `127.0.0.1:38500`（`FSL_REVIEW_PORT` 可改）起 HTTP 桥，供上面的 `serve.py` 第三个参数使用。
   - `review_dump::review_pipeline_rehearsal`：**流水线演练**。起一个本机假的 OpenAI 兼容服务（返回固定合法理解卡，每次记 3600 token），用真队列、真处理器、真流水线在副本上跑：预算 0 时不调模型；授权 30000 后到预算就停；检查「调用次数 = 成功任务数」（曾靠它发现并发时 `database is locked` 白花模型费用）。不花钱、不读钥匙串。
   ```bash
   cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib review_dump::review_pipeline_rehearsal -- --ignored --nocapture --test-threads=1
   ```


### 收集箱单仓操作 164–170

构建后用 `tools/cards/run.sh ui-test --inbox-star` 单跑；`--inbox` 同时覆盖既有分页和撤销。浏览器断言的是发往宿主的命令与参数，不把它当作 GitHub 请求。真实 HTTP 方法、次数和数据库提交另在 `tools/cards/run.sh rust-test capture_inbox` 的回环服务与临时库中验证。

### 收集箱翻页和跨页签撤销 143–159

先运行 `tools/cards/run.sh web-build`，再用 `tools/cards/run.sh ui-test --inbox` 单验。日常浏览器套件也执行这 17 项。215 条合成记录按 ID 降序，写入与页面收到回执可独立放行。143–145 核对两种操作顺序的完整分页和计数，146–147 核对前页、末页撤销及阅读位置，148–149 核对撤销期间翻页和再次归档，150–151 核对切页签与失败后重试。

152–159 冻结页签首屏与撤销回读，分别放行成功和失败结果。核对三个计数、列表顺序、空状态和读写失败恢复。若旧操作仍可用，实际点击并核对写入序列，防止把已恢复的 ready 条目改成 pending。另验失败页和撤销「恢复」后的待处理页。
