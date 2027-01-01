# 07 Git 区域 UI 清单（JS 参照 vs Rust 移植）

JS 路径前缀 `packages/bruno-app/src/components/`；Rust 路径前缀 `native/`。
Rust 现状：已有 = 行为与文案基本一致；部分 = 有对应功能但文案、位置、交互或条件不同；缺失 = 没有对应实现。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| GT-001 | 入口 / 集合右键菜单 "Git" | Sidebar/Collections/Collection/CollectionRow/index.jsx (id `git`) | 确保集合已挂载，打开该集合的单例 Git tab | 部分 | B14：任一集合右键/… 菜单 "Git" 先切到该集合，再打开它自己的 Git 页（每个集合一个，切换集合时各自保留）；另有主菜单与顶栏 "Git" 入口。R3 复核：另有 JS 没有的主菜单与顶栏 "Git" 入口 |
| GT-002 | 入口 / 集合区标题栏菜单 "Git (workspace)" | Sidebar/Sections/CollectionsSection/index.js (id `workspace-git`) | 非默认 workspace 且有路径时显示；打开 workspace 所在仓库的 Git tab | 已有 | src/app/chrome.rs `git_scope`：Git 页顶部 "Collection" / "Workspace" 两个切换 tab，保留各自状态；B14：More actions › "Git (workspace)"：非默认工作区时显示，打开工作区文件夹的 Git 页（Collection/Workspace 两个 tab 保留各自状态） |
| GT-003 | 入口 / Git 特殊 tab（图标 + "Git"） | RequestTabs/RequestTab/SpecialTab.js；utils/tabs/git-panel.js | 每集合一个 tab（uid `${uid}-git`），可关闭 | 已有 | src/app/chrome.rs `strip`：`request_tab(ui, "", "Git", …)`，忙碌或弹窗时不可关闭 |
| GT-004 | 入口 / Git tab 重启后恢复 | utils/snapshot/index.js（`git` 单例类型） | 重启后恢复 Git tab 且沿用同一 uid | 已有 | B21 核对：snapshot.rs 记下 Page::Git 与 Git 范围（集合或工作区），重启后重新打开 Git 页；Rust 的页没有 uid，无需沿用 |
| GT-005 | 入口 / 开始页 "Clone a collection from Git" | StartPage/index.js (id `clone`) | 打开 Clone Git Repository 弹窗 | 已有 | B10：无集合时概览页和主菜单 "Clone a collection from Git" 打开 Clone Git Repository 弹窗（src/app/chrome.rs `clone_from_git`） |
| GT-006 | 面板状态 / "Loading the collection…" | GitPanel/index.js + useCollectionMount | 打开 tab 时挂载集合期间显示 | 缺失 | B24 复查：仍无集合挂载步骤（打开即已扫描），Git 面板读取仓库时显示 "Reading the repository…"，不适用 |
| GT-007 | 面板状态 / 挂载失败错误条（标题 "Git"） | GitPanel/index.js | 挂载失败时显示 ErrorBanner，不循环重试 | 缺失 | B24 复查：同 GT-006，没有挂载失败；仓库读取失败显示错误与 Retry |
| GT-008 | 面板状态 / 未装 Git："Git was not found on this computer. Install Git, then restart Bruno." | GitPanel/index.js | `app.gitVersion` 为空时显示 | 已有 | crates/git/src/ui.rs "missing-git" 区域，文案一致 |
| GT-009 | 面板状态 / "How to install Git" 按钮 | GitPanel/index.js | 打开 GitNotFoundModal | 已有 | ui.rs → `Manager::Missing` |
| GT-010 | GitNotFoundModal：标题 "Git Not Found"、说明文字、链接 "Download Git for {OS}" | Git/GitNotFoundModal、Git/GitNotFoundMessage | 按系统给出 git-scm 下载链接，在浏览器打开 | 部分 | ui/manager.rs `Manager::Missing`：说明文案不同（"Install Git and make sure the git command is available on PATH."），多一个 "Check again" 按钮 |
| GT-011 | 面板状态 / "Reading the repository…" | GitPanel/index.js | 首次读 status 时显示 | 已有 | B10：首次读取显示 "Reading the repository…" |
| GT-012 | 错误条（ErrorBanner，标题 "Git"，可关闭 ×） | GitPanel/index.js | 显示最近一次 Git 错误，× 清除；同时弹 toast.error（首行） | 部分 | B10：底栏红字错误加 "×" 关闭；仍无顶部 ErrorBanner 和 toast |
| GT-013 | "Retry" 按钮 | GitPanel/index.js | status 读取失败时清错并重读 | 已有 | B10：status 读取失败时内容区显示错误 + "Retry"，清错并重读 |
| GT-014 | 成功提示 toast（"Repository initialized" "Fetched" "Pulled" "Pushed" "Committed" "Stashed" "Stash applied" "Stash popped" "Marked as resolved" "Switched to …" "Deleted …" "Updated …" "Added …" 等） | useGitPanel `run(..., {successMessage})` | 操作成功后 toast | 部分 | lib.rs `notice` → 底部绿色文字，文案来自 git/*.rs，与 JS 不同 |
| GT-015 | 忙碌状态（按钮 loading） | 各组件 `loading={busyAction===…}` | 只在对应按钮上转圈 | 部分 | ui.rs 底部 Spinner + 动作名，整个面板禁用 |
| GT-016 | 自动刷新：窗口重新获得焦点时刷新 | useGitPanel（window `focus` 事件） | 外部改动后回到应用即刷新 | 已有 | B10：窗口重新获得焦点时刷新（`ctx.input(focused)` 变化检测），与 JS 一样只在 Git 面板显示时监听（JS 面板标签卸载即移除 focus 监听；重新打开面板时刷新）；有确认框/弹窗打开时推迟到关闭后再刷新一次，以免确认失效（确认框打开时推迟刷新，按 D5） |
| GT-017 | 非仓库页：图标 + "This folder is not in a Git repository" + 路径 + 说明 "Creates a repository on branch main. Add a remote afterwards from the ⋯ menu." | GitPanel/NotARepo | 目标目录不在仓库内时显示 | 部分 | B10：说明改为 "Creates a repository on branch main. Add a remote afterwards from the ••• menu."（菜单图标为 •••）；初始化仍多一个确认框（D5） |
| GT-018 | "Initialize repository" 按钮 | GitPanel/NotARepo | 直接 git init（分支 main） | 部分 | manager.rs：先弹 "Initialize repository" 确认框（"Create a Git repository on branch main in this folder?"）再执行 |
| GT-019 | 工具栏 / 分支按钮（分支图标 + 当前分支，分离时 "detached HEAD"） | GitPanel/Toolbar | 打开 Branches 弹窗 | 已有 | ui.rs `branch_menu`：分离时显示 "Detached · {oid8}"，长名截断，tooltip "Branches · {name}" |
| GT-020 | 工具栏 / ahead/behind 计数 ↑n ↓n（tooltip "Tracking {upstream}" / "No upstream branch"） | GitPanel/Toolbar | 显示与上游的差异 | 部分 | B10：加 tooltip "Tracking {upstream}" / "No upstream branch"；仍仅宽度 >510 时显示 |
| GT-021 | 工具栏 / 上游名或 "no upstream" | GitPanel/Toolbar | 显示跟踪分支 | 已有 | ui.rs 同一 caption |
| GT-022 | 工具栏 / "Fetch" 按钮 | GitPanel/Toolbar | 无 remote 时禁用；执行 fetch | 已有 | ui.rs：子目录范围时还需有 upstream |
| GT-023 | 工具栏 / "Pull" 下拉按钮（带 ▾） | GitPanel/Toolbar（MenuDropdown） | 无 upstream 时禁用；有未保存请求先确认 | 部分 | ui/controls.rs `actions`：在侧栏 menu_button "Pull"；不可用时在菜单里显示说明文字而非禁用 |
| GT-024 | Pull 菜单项 "Pull (merge)" | GitPanel/Toolbar | merge 方式 pull | 已有 | B10：菜单项 "Pull (merge)" |
| GT-025 | Pull 菜单项 "Pull (rebase)" | GitPanel/Toolbar | rebase 方式 pull | 部分 | B10：菜单项 "Pull (rebase)"；保留确认框 "Rebase local commits onto upstream?"（D5） |
| GT-026 | 工具栏 / "Push" 按钮 | GitPanel/Toolbar | 无 remote、无提交或分离 HEAD 时禁用；首次 push 自动设 upstream | 部分 | controls.rs "Push…" 在侧栏，有确认框；子目录范围时禁用（JS 允许） |
| GT-027 | 工具栏 / 刷新图标按钮（tooltip "Refresh"） | GitPanel/Toolbar | 重读 status 和 stash | 已有 | ui.rs 文字按钮 "Refresh" |
| GT-028 | 工具栏 / 更多菜单 ⋯（tooltip "More Git actions"） | GitPanel/Toolbar | 打开菜单 | 已有 | ui.rs menu_button "•••" |
| GT-029 | 更多菜单项 "Remotes…" | GitPanel/Toolbar | 打开 Remotes 弹窗 | 已有 | ui.rs → `Manager::remotes` |
| GT-030 | 更多菜单项 "Access tokens…" | GitPanel/Toolbar | 打开 Access tokens 弹窗 | 已有 | 2026-12-29：ui.rs ••• 菜单在 "Remotes…" 之后加 "Access tokens…"，打开弹窗（D43） |
| GT-031 | 工具栏 / 子目录提示 "Repository {root}. Branch, pull and push affect the whole repository." | GitPanel/Toolbar | 集合是仓库子目录时显示 | 部分 | B21：按 D5 保留 Rust 做法：子目录集合禁用分支、pull、push，提示 "Open the repository root…"，不显示 JS 的 "Repository {root}…" 提示 |
| GT-032 | 操作横幅 / 范围外冲突提示 "Resolve {n} conflicted file(s) outside this folder before committing." | GitPanel/OperationBanner | 无进行中操作但范围外有冲突时显示 | 部分 | ui.rs 提交框下红字 `commit_guard`："Resolve repository conflicts before committing." |
| GT-033 | 操作横幅 / "Merge in progress" / "Rebase in progress" + 状态文字（"All conflicts are resolved." / "{n} conflicted file(s) in this folder." / "Resolve {n} more outside this folder before continuing."） | GitPanel/OperationBanner | merge/rebase 停下时显示 | 部分 | controls.rs `actions`：只显示粗体 "Merge"/"Rebase"；子目录时 "Finish at the repository root." |
| GT-034 | 操作横幅 / "Commit merge" / "Continue rebase" 按钮 | GitPanel/OperationBanner | 有冲突时禁用；继续操作 | 部分 | controls.rs 文案 "Continue"，确认框 "Continue with all staged repository changes?" |
| GT-035 | 操作横幅 / "Abort" 按钮 | GitPanel/OperationBanner | 打开放弃确认 | 已有 | controls.rs "Abort…" |
| GT-036 | 放弃确认框：标题 "Abort the {operation}?"，正文 "The repository goes back to how it was before the {operation} started. Conflict resolutions made so far are lost."，按钮 "Abort"（danger） | GitPanel/OperationBanner | 确认后 git merge/rebase --abort | 已有 | B10：确认框标题 "Abort the {merge|rebase}?"、JS 正文、红色 "Abort" |
| GT-037 | 提交框 / 提交信息 textarea（placeholder "Commit message (Ctrl/Cmd+Enter to commit)"；被禁用时 placeholder 为禁用原因） | GitPanel/CommitBox | 3 行；操作进行中或有冲突时禁用 | 部分 | B10：placeholder "Commit message (Ctrl/Cmd+Enter to commit)"，3 行；操作进行中/有冲突时禁用并以原因作 placeholder；另有 8192 字符上限。R3 复核：另有 JS 没有的 8192 字符上限 |
| GT-038 | 快捷键 Ctrl/Cmd+Enter 提交 | GitPanel/CommitBox | 在 textarea 内触发提交 | 已有 | B10：提交框获得焦点时 Ctrl/Cmd+Enter 提交 |
| GT-039 | 提交框 / 范围外已暂存提示 "{n} file(s) is/are also staged outside this collection and will be committed too." | GitPanel/CommitBox | 提示但允许提交 | 部分 | ui.rs "{n} staged outside this collection"，且 `commit_guard` 阻止提交（"Unstage changes outside the collection first."） |
| GT-040 | 提交按钮 "Commit {n} staged file(s)" / "Commit" | GitPanel/CommitBox | 有暂存且信息非空时可用；成功后清空信息 | 已有 | B10："Commit {n} staged file(s)" / "Commit"，成功后清空 |
| GT-041 | 提交禁用原因 "Finish the {operation} with the button above" / "Resolve all conflicts before committing" | GitPanel/index.js | 作为 placeholder 显示 | 已有 | B10："Finish the {merge|rebase} with the button above" / "Resolve all conflicts before committing" 作为 placeholder；Rust 另有范围外暂存等 guard（D5） |
| GT-042 | 改动列表 / 空状态 "No changes" / "No changes in this folder" | GitPanel/ChangeList | 无改动时显示 | 已有 | B10："No changes" / 子目录 "No changes in this folder" |
| GT-043 | 改动列表 / 分区 "Merge conflicts" + 计数 | GitPanel/ChangeList | 列出冲突文件，行内无按钮 | 已有 | B10：分区名 "Merge conflicts" + 计数 |
| GT-044 | 改动列表 / 分区 "Staged changes" + 计数 | GitPanel/ChangeList | 列出已暂存文件 | 已有 | B10：分区名 "Staged changes" + 计数 |
| GT-045 | 改动列表 / 分区 "Changes" + 计数 | GitPanel/ChangeList | 列出未暂存/未跟踪文件 | 已有 | 分区名 "Changes" |
| GT-046 | 分区头按钮 "Unstage all"（−） | GitPanel/ChangeList | 取消暂存全部（含重命名源路径） | 已有 | B10：分区头 − 图标 tooltip "Unstage all"，`Action::Bulk(files, false)` 一次 `git reset -q -- …`（Rust 关闭重命名检测，无源路径问题） |
| GT-047 | 分区头按钮 "Discard all changes"（↶） | GitPanel/ChangeList | 丢弃全部未暂存改动（经确认） | 已有 | B10：分区头 ↶ 图标 "Discard all changes"：后台先记录每个文件版本（一次 `git hash-object --stdin-paths` 批量 hash；符号链接记链接目标），再弹 "Discard changes?" 确认；任一文件确认后又变则整批拒绝；与 JS 同序先还原已跟踪文件（`restore --worktree --`）再删未跟踪文件；支持符号链接（只删链接本身）、以 '-' 开头或含 '\\' 的文件名；子模块与 JS `checkout --` 一样不动（计数不含，提示 "Submodules were left as they are."）；有未保存草稿时禁用（D5） |
| GT-048 | 分区头按钮 "Stage all"（+） | GitPanel/ChangeList | 暂存全部改动 | 已有 | B10：分区头 + 图标 "Stage all"，一次 `git add -A -- …`（每 200 个路径一批） |
| GT-049 | 文件行：相对集合目录的路径，点击选中，tooltip 为路径或 "{from} → {path}" | GitPanel/ChangeList `FileRow` | 选中后右侧显示 diff 或冲突 | 部分 | ui.rs `file_row`：显示完整仓库路径，重命名无 from→to |
| GT-050 | 文件行状态码徽标（M/A/D/R/U，冲突用三角图标；tooltip "Added" "Modified" "Deleted" "Renamed" "Untracked" "Conflict"） | GitPanel/ChangeList + utils STATUS_LABELS | 按状态着色 | 已有 | B10：tooltip "Added/Modified/Deleted/Renamed/Untracked/Conflict"；未跟踪显示 U，冲突画三角图标；字母仍在行首 |
| GT-051 | 行内按钮 "Stage"（+） | GitPanel/ChangeList | 暂存单个文件 | 已有 | ui.rs `file_row` 行尾 + 号，tooltip "Stage"；diff 头部也有 "Stage" 按钮 |
| GT-052 | 行内按钮 "Unstage"（−） | GitPanel/ChangeList | 取消暂存（重命名时连同源路径） | 已有 | ui.rs 行尾 − 号，tooltip "Unstage" |
| GT-053 | 行内按钮 "Discard changes"（↶） | GitPanel/ChangeList | 丢弃单个文件（经确认） | 已有 | B10：Changes 行内 ↶ 图标 "Discard changes"（经确认），同 GT-047 支持符号链接和特殊文件名；子模块行提示到子模块内丢弃；去掉 diff 头部 "Discard…"；有未保存草稿时禁用（D5） |
| GT-054 | 丢弃确认框：标题 "Discard changes?"，正文 "Discard changes to {n} file(s)? Untracked files are deleted. This cannot be undone."，按钮 "Discard"（danger） | GitPanel/index.js | 确认后丢弃 | 已有 | B10：标题 "Discard changes?"、正文 "Discard changes to {n} file(s)? Untracked files are deleted. This cannot be undone."、红色 "Discard" |
| GT-055 | 未保存请求确认框：标题 "Unsaved requests"，正文 "{n} unsaved request change(s) in this repository. {Action} changes files on disk…"，按钮 "Continue" | GitPanel/index.js `confirmDrafts` | checkout/pull/stash/discard 前提示，可继续 | 部分 | lib.rs `start`：有草稿时直接拒绝，提示 "Save or discard unsaved request or collection edits before changing files." |
| GT-056 | Stash 区 / 标题 "Repository stashes" | GitPanel/StashList | 侧栏底部常驻区块 | 部分 | controls.rs 改为菜单按钮 "Stash ({n})" |
| GT-057 | Stash 区 / 子目录提示 "Stash saves this folder. Apply and Pop affect the whole repository." / "Unstage changes outside this folder to stash here." | GitPanel/StashList | 子目录范围时显示 | 已有 | B21：controls.rs `stash_scope_hint`：子目录集合在 Stash 菜单显示 "Stash saves this folder. Apply and Pop affect the whole repository."，范围外有已暂存改动时显示 "Unstage changes outside this folder to stash here." 并禁用 Stash |
| GT-058 | Stash 消息输入框（placeholder "Stash message (optional)"） | GitPanel/StashList | 可选 stash 消息，成功后清空 | 已有 | B10：placeholder "Stash message (optional)"，256 字符上限 |
| GT-059 | "Stash" 按钮 | GitPanel/StashList | 无改动或范围外有暂存时禁用；先做未保存请求确认 | 部分 | controls.rs "Stash changes + untracked" |
| GT-060 | Stash 条目（消息，tooltip 全文） | GitPanel/StashList | 列出全部 stash | 部分 | controls.rs caption "#{index}  {subject}" |
| GT-061 | Stash 条目按钮 "Apply (keep stash)" | GitPanel/StashList | apply 保留 stash | 已有 | controls.rs "Apply"，B10：tooltip "Apply (keep stash)" |
| GT-062 | Stash 条目按钮 "Pop (apply and remove)" | GitPanel/StashList | pop，无确认 | 部分 | B10：tooltip "Pop (apply and remove)"；保留确认框（D5） |
| GT-063 | Stash 条目按钮 "Drop" + 确认框 "Drop stash?" / "“{message}” is deleted for good." / "Drop"（danger） | GitPanel/StashList | 确认后删除 stash | 已有 | B10：确认框 "Drop stash?" / "“{message}” is deleted for good." / 红色 "Drop"；按钮文字为 "Drop…" |
| GT-064 | 详情区空状态 "Select a file to see its changes." | GitPanel/index.js | 未选文件时显示 | 已有 | B10："Select a file to see its changes." |
| GT-065 | Diff 头部：文件路径 | GitPanel/FileDiff | 显示所选文件 | 部分 | ui.rs `diff_pane`；另有区域名 caption、窄屏 "Back" 按钮。R3 复核：另有 JS 没有的区域名 caption 与窄屏 "Back" 按钮 |
| GT-066 | Diff 视图切换 SegmentedControl "Visual" / "Text" | GitPanel/FileDiff | .bru/.yml 请求文件可切换可视化和文本 diff，默认 Visual | 已有 | B10：.bru/.yml 请求文件（排除 folder/collection 文件）右上 "Visual" / "Text" 切换，默认 Visual；两侧都解析失败时只有文本 diff（crates/git/src/ui/visual.rs） |
| GT-067 | 可视化 diff 列头：staged 为 "HEAD" / "Staged"；changes 为 "Staged or HEAD" / "Working tree" | GitPanel/FileDiff + Git/VisualDiffViewer/VisualDiffContent | 左右两栏标题 | 已有 | B10：staged "HEAD" / "Staged"；changes "Staged or HEAD" / "Working tree" |
| GT-068 | 可视化 diff 折叠分区 "URL" "Params" "Headers" "Auth" "Body"（▸/▾，未变化的默认折叠） | Git/VisualDiffViewer/VisualDiffContent、CollapsibleDiffRow | 点击标题展开/折叠 | 已有 | B10：▸/▾ 折叠分区 URL/Params/Headers/Auth/Body，未变化的默认折叠，切换文件后重置 |
| GT-069 | 可视化 diff / URL 区：方法 + URL 逐词高亮 | Git/VisualDiffViewer/VisualDiffUrlBar | 增删部分着色 | 已有 | B10：方法 + URL 按分隔符逐词 LCS 高亮 |
| GT-070 | 可视化 diff / Params 表 "Query Parameters"、"Path Parameters"（A/D/M 徽标、只读勾选框、Key、Value） | Git/VisualDiffViewer/VisualDiffParams | 按名称比对参数 | 已有 | B10："Query Parameters" / "Path Parameters" 表，A/D/M 徽标、只读勾选（☑/☐）、Key、Value |
| GT-071 | 可视化 diff / Headers 表（A/D/M、勾选框、Key、Value） | Git/VisualDiffViewer/VisualDiffHeaders | 按名称比对请求头 | 已有 | B10：按名称比对，A/D/M、勾选、Key、Value |
| GT-072 | 可视化 diff / Auth 区（"Auth Mode" 行 + 各认证类型字段表，如 "Basic Auth" "Bearer Token"） | Git/VisualDiffViewer/VisualDiffAuth | 比对认证模式和字段 | 部分 | B10："Auth Mode" 行 + 当前模式字段表（AWS Signature v4/Basic Auth/Bearer Token…，字段标签同 JS）；Rust 文件模型只暴露当前模式的字段，JS 会列出文件里所有模式 |
| GT-073 | 可视化 diff / Body 区（body 模式行 + JSON/Text/XML/表单表格/GraphQL "Query" "Variables"） | Git/VisualDiffViewer/VisualDiffBody | 比对请求体 | 已有 | B10："Body Mode" 行 + JSON/Text/XML/SPARQL 逐行 diff、表单/Multipart/File 表、GraphQL "Query" "Variables" |
| GT-074 | 可视化 diff 底注 "Scripts, tests, variables and docs are compared in the Text view." | GitPanel/FileDiff | 提示其余内容看文本视图 | 已有 | B10：底注文案一致 |
| GT-075 | 可视化 diff 空状态 "No content to display" | Git/VisualDiffViewer/VisualDiffContent | 两侧都无数据时显示 | 已有 | B10："No content to display" |
| GT-076 | 文本 diff（整文件逐行，+/− 槽位，增删着色） | GitPanel/FileDiff/TextDiff | diffLines 比较新旧全文 | 已有 | B10：`git diff --unified=1000000` 取整文件，解析为行（去掉 diff/index/@@ 头、"\ No newline"、CRLF 的 \r），+/− 槽位、增删着色；二进制显示 "Binary file changed" |
| GT-077 | "Loading diff…" / diff 错误 | GitPanel/FileDiff | 读取中/失败提示 | 部分 | 读取中在底栏显示 "Reading diff"，错误为红字 |
| GT-078 | 冲突详情头：文件路径 | GitPanel/ConflictResolver | 显示冲突文件 | 已有 | ui.rs `diff_pane` 头部 |
| GT-079 | 冲突按钮 "Use current" / "Keep deleted (current)" | GitPanel/ConflictResolver | 取当前侧并标记解决 | 部分 | controls.rs `resolution`："Use Current…" / "Current · Delete…"，经确认框 |
| GT-080 | 冲突按钮 "Use incoming" / "Keep deleted (incoming)" | GitPanel/ConflictResolver | 取传入侧并标记解决 | 部分 | "Use Incoming…" / "Incoming · Delete…"，经确认框 |
| GT-081 | 冲突按钮 "Save edits and mark resolved"（非二进制） | GitPanel/ConflictResolver | 保存编辑内容并 stage | 部分 | controls.rs "Edit & stage…" 打开弹窗 "Resolve · {path}"，内有 "Save & stage" / "Discard edit" |
| GT-082 | 冲突说明 "Current is {…}. Incoming is {…}. Or edit the file below and remove all conflict markers before saving." / 二进制 "Choose a side for this binary file." | GitPanel/ConflictResolver + utils `conflictLabels` | 按 merge/rebase/stash 解释两侧含义 | 部分 | controls.rs 仅 rebase 时显示 "Rebase · Current is upstream. Incoming is the commit being replayed." |
| GT-083 | 冲突内联编辑器（CodeEditor，json/yaml 语法，切换文件时保留编辑） | GitPanel/ConflictResolver + useGitPanel conflictDrafts | 直接编辑带冲突标记的文件 | 部分 | controls.rs 弹窗内 TextEdit code_editor，无语法高亮，关闭即丢弃；详情区另显示 Current/Incoming 只读预览（JS 无） |
| GT-084 | 冲突过期提示 "The conflict changed. Refresh the Git panel to review it." | GitPanel/ConflictResolver | 冲突版本变化时阻止操作 | 部分 | controls.rs "Status changed. Review the operation again." |
| GT-085 | "Loading conflict…" / 冲突读取错误 | GitPanel/ConflictResolver | 读取中/失败提示 | 部分 | 随 status 一起读，错误进底栏 |
| GT-086 | Branches 弹窗：标题 "Branches"、关闭 | GitPanel/BranchesModal | 打开分支管理 | 已有 | ui/manager.rs，关闭按钮 "×" |
| GT-087 | 新分支输入框（label "New branch from the current HEAD"，placeholder "feature/my-change"） | GitPanel/BranchesModal | 输入分支名 | 已有 | manager.rs `branch_list` |
| GT-088 | "Create and switch" 按钮 | GitPanel/BranchesModal | 名称非空时可用；建分支并切换 | 已有 | manager.rs：还要求非重名、有首个提交、仓库干净，经确认框 |
| GT-089 | 分支列表加载错误 | GitPanel/BranchesModal | 单独请求 branches，失败显示错误 | 部分 | 分支随 status 一起读取，无单独错误 |
| GT-090 | 分区标题 "Local" | GitPanel/BranchesModal | — | 已有 | "LOCAL" |
| GT-091 | 本地分支行：当前分支 ✓、名称、"{upstream} ↑a ↓b" | GitPanel/BranchesModal | 显示跟踪状态 | 已有 | manager.rs，宽度不足时隐藏 upstream |
| GT-092 | 本地分支 "Switch" 按钮 | GitPanel/BranchesModal | 先做未保存确认，有改动时弹 stash 选择 | 已有 | manager.rs "Switch"，确认 "Switch to local branch {name}?" |
| GT-093 | 删除分支图标（tooltip "Delete branch"）+ 确认框 "Delete {name}?" / "The local branch is deleted. The remote branch, if any, stays." / "Delete" | GitPanel/BranchesModal | 删除本地分支 | 部分 | B10：确认框 "Delete {name}?" / "The local branch is deleted. The remote branch, if any, stays." / 红色 "Delete"，tooltip "Delete branch"；按钮为红色文字而非图标，子目录/操作中时禁用（D5） |
| GT-094 | 强制删除："{name} is not merged" / "Its commits are not on any other branch. Deleting it may lose them." / "Delete anyway" | GitPanel/BranchesModal | 普通删除报 not fully merged 时提供 -D | 已有 | B10：`branch -d` 报 not fully merged（或 HEAD 不包含该分支）时弹 "{name} is not merged" / "Its commits are not on any other branch. Deleting it may lose them." / 红色 "Delete anyway" → `branch -D`；失败时显示 Git 原文（如分支被其他 worktree 占用） |
| GT-095 | 分区标题 "Remote" + 远程分支行 | GitPanel/BranchesModal | 列出远程分支 | 部分 | "REMOTE"，空时 "No remote branches"；标题旁多一个 "Fetch" 按钮。R3 复核：标题旁多一个 JS 没有的 "Fetch" 按钮 |
| GT-096 | 远程分支 "Check out" 按钮 | GitPanel/BranchesModal | 唯一匹配直接切换；冲突时弹选择框 | 已有 | manager.rs 相同判定逻辑 |
| GT-097 | 跟踪选择框 "Check out {remote}"：Select "Choose a local branch tracking this remote branch"，按钮 "Switch" | GitPanel/BranchesModal | 多个本地分支跟踪同一远程分支时选择 | 已有 | manager.rs `tracking_choice`，用 selectable 列表替代下拉框；标题 "Check out remote branch" |
| GT-098 | 跟踪名称输入 "Local branch name already in use. Choose a new name." + "Create and switch" | GitPanel/BranchesModal | 默认本地名被占用时输入新名 | 已有 | manager.rs `tracking_choice` |
| GT-099 | 未提交改动框 "You have uncommitted changes" / 正文 / "Stash and switch" | GitPanel/BranchesModal | 先 stash（"Before switching to {name}"）再切换 | 已有 | B21：controls.rs `stash_switch_confirm`：有已跟踪文件改动时弹 "You have uncommitted changes"、JS 正文（clash with {name}，远程检出为远程分支名）、"Stash and switch"；stash 名 "Before switching to {name}"；只有未跟踪文件时不弹任何确认、直接带着它们切换（同 JS requestSwitch） |
| GT-100 | "Switch anyway" 按钮 | GitPanel/BranchesModal（footerLeft） | 不 stash，带着改动切换 | 部分 | B21：确认框左侧 "Switch anyway"（Cancel 左边），不 stash 直接 `git switch`，改动冲突时 Git 拒绝、文件不动。差异：失败时显示 Rust 的 "Could not switch…" 而不是 Git 原始错误（D39②） |
| GT-101 | 切换失败 toast "Your changes are saved in the stash \"Before switching to {name}\". Pop it to get them back." | GitPanel/BranchesModal | stash 后切换失败时提示 | 部分 | B21：stash 成功但切换停止时提示 JS 原文 "Your changes are saved in the stash \"Before switching to {name}\". Pop it to get them back."；显示在 Git 面板底部提示行而非 toast（D39②） |
| GT-102 | Remotes 弹窗：标题 "Remotes" | GitPanel/RemotesModal | 管理 remote | 已有 | manager.rs `remote_list` |
| GT-103 | 已有 remote 行：以 remote 名为 label 的 URL 输入框 | GitPanel/RemotesModal | 编辑 URL | 已有 | manager.rs：名称为粗体标签；拒绝含凭据的 URL；不可显示时提示 "URL hidden · enter a clean replacement" |
| GT-104 | remote 行 "Save" | GitPanel/RemotesModal | URL 改变时可用 | 已有 | manager.rs，经确认 "Replace the URL for {name} with {url}?" |
| GT-105 | remote 行删除图标（tooltip "Remove {name}"） | GitPanel/RemotesModal | 直接删除，无确认 | 部分 | manager.rs 红色 "Remove"，经确认 "Remove {name} and its local remote-tracking references?" |
| GT-106 | 分区标题 "Add a remote" | GitPanel/RemotesModal | — | 已有 | "ADD A REMOTE" |
| GT-107 | Name 输入框（label "Name"，无 remote 时默认 "origin"） | GitPanel/RemotesModal | 新 remote 名 | 已有 | manager.rs，hint "Name" |
| GT-108 | URL 输入框（label "URL"，placeholder "https://github.com/team/collection.git or git@github.com:team/collection.git"） | GitPanel/RemotesModal | 新 remote URL | 部分 | B10：placeholder 与 JS 一致；仍拦截含 @、?、#、% 的值（凭据保护） |
| GT-109 | "Add" 按钮 | GitPanel/RemotesModal | 名称和 URL 非空时可用；成功后清空 | 已有 | manager.rs，额外校验名称合法、不重名，经确认框（额外校验与确认框，按 D5） |
| GT-110 | Remotes 底注 "HTTPS remotes use the access token saved for their host, or your Git credential helper. SSH remotes use your SSH agent." | GitPanel/RemotesModal | 说明认证方式 | 部分 | manager.rs 文案 "Use a clean HTTPS, Git SSH or absolute local URL. Authentication uses your Git helper or SSH agent." |
| GT-111 | Access tokens 弹窗：标题 "Access tokens" + 说明 "A token is used for HTTPS remotes on its host…" | GitPanel/CredentialsModal | 管理按 host 加密保存的 token | 部分 | ui/tokens.rs：标题、关闭按钮同 JS；说明改为 "…It is kept by your Git credential helper ({helper}) and is never written to the collection or to Git config."（JS 为本机加密保存，D43）；`{helper}` 只显示命令第一个词的文件名，不显示整条命令；按输入框里的 host 计算 Git 实际会用的 helper 列表（含 `credential.<url>.helper` 与空值重置）：没有 helper 时显示提示且不改 Git 配置，其中有 store（`store …`、git-credential-store 完整路径、`!git credential-store …`）时提示明文保存，该 host 开了 credential.useHttpPath 或用户配置在本仓库里（includeIf）给出别的 credential 设置时提示 fetch 可能找不到在此保存的令牌（D43） |
| GT-112 | token 列表行（host、username、删除图标 "Remove the token for {host}"） | GitPanel/CredentialsModal | 删除某 host 的 token | 部分 | 行内容、排序（按 host，同 JS localeCompare）与删除图标提示同 JS；某个 host 的应答读不了时只跳过它并红字注明 "Could not read the token for {host} from your Git credential helper."；删除为 `git credential reject`（host + 该用户名）。列表来源不同（D43）：Git 无列出命令，只对已知 host（在此保存过的 host 列表存偏好，仅 host；加当前仓库 HTTPS remote 的 host）逐个 `git credential fill`，有令牌才显示，所以在 Bruno 外保存的其他 host 不列出；remote 的 host 按 Git 交给 helper 的原样（大小写、`:443` 都保留）去问；所有 host 共用一个 20 秒期限；查询中也可关闭弹窗（停止查询，进行中的保存/删除仍会完成并更新 host 列表与 toast） |
| GT-113 | "Host" 输入框（placeholder "github.com"） | GitPanel/CredentialsModal | — | 已有 | ui/tokens.rs：标签 "Host"、placeholder "github.com"，三列中第一列 |
| GT-114 | "Username" 输入框（placeholder "your username"） | GitPanel/CredentialsModal | — | 已有 | ui/tokens.rs：标签 "Username"、placeholder "your username" |
| GT-115 | "Token" 密码输入框 | GitPanel/CredentialsModal | 不回显 | 已有 | ui/tokens.rs：标签 "Token"，password 模式（掩码、不能复制）；保存成功、关闭弹窗或面板被丢弃时清掉输入框的 egui 撤销记录并覆写内存中的值；输入框预留容量，打字不重新分配 |
| GT-116 | "Save token" 按钮 + toast "Saved the token for {host}" | GitPanel/CredentialsModal | 三项非空时可用；保存后清空 | 部分 | 三项按 JS trim（含 U+FEFF）后非空时可用、用户名与令牌合计超过 256 KiB 时保存前拒绝（JS 无上限）、成功 toast "Saved the token for {host}"（小写、trim）、清空三项、host/username/token 校验文案同 JS；保存走 `git credential approve`（令牌只经 stdin，后台线程，GIT_TERMINAL_PROMPT=0、20 秒超时）并用 fill 读回核对；无 helper 时报错不保存；进行中按钮禁用（D43） |
| GT-117 | Access tokens 错误显示 | GitPanel/CredentialsModal | 读取/保存失败提示 | 部分 | 红字显示 "Could not read access tokens" / "Could not update access tokens" 与 JS 的校验文案；另有 helper 相关错误（未配置、没保存住、返回别的令牌、超时、删除后仍在、读不到 Git 配置）（D43） |
| GT-118 | 通用确认框（标题、正文、"Cancel"、确认按钮，danger 色） | components/MockServer/MockConfirmModal（被 GitPanel 各处复用） | 所有危险操作二次确认 | 部分 | B10：JS 有的确认框（discard、删分支、强制删、abort、drop）带标题和红色 JS 按钮文案；Rust 独有确认仍为无标题 "Confirm"（D5） |
| GT-119 | Clone 弹窗标题 "Clone Git Repository" | Sidebar/CloneGitRespository | 从开始页、侧栏 ghost 行打开 | 已有 | B10：crates/git/src/ui/clone.rs `CloneDialog`，标题 "Clone Git Repository"；入口为开始页/主菜单（无 ghost 行，见 GT-141） |
| GT-120 | "Repository URL" 输入框（placeholder "https://github.com/org/repo"）+ 提示 "Any git host: GitHub, GitLab, Bitbucket or self-hosted." | Sidebar/CloneGitRespository | 输入/粘贴仓库地址，改动时重置分支 | 部分 | B10：label、placeholder、提示文案一致，改动时重置分支；Rust 接受干净的 HTTPS、git@/ssh:// 和本机绝对路径（file://），拒绝 http://、git:// 以及带用户名密码/token、?、#、% 的 URL（凭据不进参数或界面） |
| GT-121 | URL 校验错误 "Repository URL is required" / "Please enter a valid git repository URL" | Sidebar/CloneGitRespository | 提交时校验 | 已有 | B10：点 Clone 后校验，文案一致 |
| GT-122 | 已知仓库头（仓库名 + URL，替代 URL 输入框） | Sidebar/CloneGitRespository（`collectionRepositoryUrl`） | 从 ghost 行打开时显示 | 部分 | B14：从 ghost 行或概览卡片打开 Clone 弹窗时 URL 已填好并立即列出分支；无单独的仓库头（仍是可编辑的 URL 输入框） |
| GT-123 | "Clone to location" 只读输入框（点击选目录）+ 错误 "Location is required" | Sidebar/CloneGitRespository | 选择克隆位置，默认 workspace 位置 | 已有 | B10：只读输入框点击选目录（rfd），默认 Preferences 默认位置；"Location is required" |
| GT-124 | "Browse" 链接 | Sidebar/CloneGitRespository | 打开系统目录选择 | 已有 | B10："Browse" 链接 |
| GT-125 | "Branch" 可搜索下拉（placeholder "Loading branches..." / "Repository default"，"No branches match your search"，失败提示 "Branches could not be listed for this repository. Cloning will use the default branch."） | Sidebar/CloneGitRespository + useBranchListing | ls-remote 列出分支 | 已有 | B10：URL 停 500ms 后 `git ls-remote --symref`（10 秒超时）；可搜索下拉，"Loading branches..." / "Repository default" / "No branches match your search" / 失败提示一致 |
| GT-126 | 进度步骤 "Cloning repository" / "Cloning failed"、"Scanning for Bruno files" / "Scan failed"（转圈/错误图标，进度信息框） | Sidebar/CloneGitRespository | 显示 clone 与扫描进度 | 部分 | B10：步骤 "Cloning repository" / "Cloning failed"、"Scanning for Bruno files" / "Scan failed"，转圈/错误图标，进度信息框显示 git --progress 最后一行；服务器 60 秒无响应（`http.lowSpeedLimit/Time` + 无输出计时，ssh `ConnectTimeout=30`）时以 "Cloning failed" 结束（JS 无此超时）R3 复核：60 秒无响应即失败（JS 无此超时） |
| GT-127 | toast "Repository cloned successfully" / "Repository scanned successfully"；失败时 IpcErrorModal | Sidebar/CloneGitRespository | — | 部分 | B10：成功 toast 文案一致；失败时在进度区红字显示 git 的 fatal 文本（非 IpcErrorModal toast） |
| GT-128 | 扫描结果为空 "No Bruno collections were found in this repository." | Sidebar/CloneGitRespository | — | 已有 | B10：文案一致 |
| GT-129 | 集合选择列表 "Collections"（搜索框 "Search Collections"/"Search collections"、全选、逐项勾选、相对路径） | Sidebar/CloneGitRespository（SelectionList） | 选择要打开的集合 | 已有 | B10："Collections" 列表 + "Search Collections" + 勾选 + 相对路径；B14：可多选，"Select all"（只作用于搜索后显示的行，部分勾选时显示半选） |
| GT-130 | 跳过路径警告 | Sidebar/CloneGitRespository（SkippedPathsWarning） | 列出被跳过的集合路径 | 部分 | B10：无法读取的 bruno.json/opencollection.yml 路径列在列表下方，文案为 Rust 自拟 |
| GT-131 | 底栏 "{n} of {m} selected" | Sidebar/CloneGitRespository | 扫描完成后显示 | 已有 | B10："{n} of {m} selected" |
| GT-132 | 底栏确认按钮 "Clone" / "Close" / "Open" + "Cancel" + 错误时 "Back" | Sidebar/CloneGitRespository | 按阶段切换文案；Open 打开所选集合 | 已有 | B10：按阶段 "Clone" / "Close" / "Open"、"Cancel"、失败时 "Back"；B14：Open 把所选集合全部加入侧栏，第一个成为当前集合（需先确认丢弃未属于集合的改动时，一次确认后全部打开）；进行中底栏只有 "Cancel"，它和标题栏 × 都会关闭弹窗并终止 git（含其子进程），删除半成品目录 |
| GT-133 | SSH 回退：标题 "Use your SSH credentials instead?" + 说明 + "Show details" / "Hide details" 原始错误 | Sidebar/CloneGitRespository/SshFallbackPanel | HTTPS 缺凭据且本机有 SSH key 时出现 | 已有 | B21：clone.rs：HTTPS 克隆报 "could not read Username/Password for …" 且 ~/.ssh 有成对的 key（非 Windows）时显示 "Use your SSH credentials instead?"、含原因的说明、"Show details" / "Hide details" 原始错误（D39③） |
| GT-134 | SSH 回退："SSH account" 下拉 + "{n} key(s) found in ~/.ssh" | Sidebar/CloneGitRespository/SshFallbackPanel | 选择 SSH key | 已有 | B21："SSH account" 下拉（🔑 + key 名，按名排序，只收 [\w.@-]）与 "{n} key(s) found in ~/.ssh"；~/.ssh 在克隆线程读取 |
| GT-135 | SSH 回退："Repository URL" 输入框（转换后的 SSH 地址） | Sidebar/CloneGitRespository/SshFallbackPanel | 可修改后再 Clone | 部分 | B21："Repository URL" 输入框，默认 git@host:path.git（toSshRepositoryUrl，按 WHATWG URL 规范化：空格编码、点段、反斜杠、非法端口不提供），可改后 Clone；为空时 Clone 禁用；用所选 key 克隆并把 core.sshCommand 写进克隆仓库（同 JS），Back 回到表单，SSH 克隆失败后 Back 回到此页。差异：克隆与之后的 fetch/pull/push 加 BatchMode 等选项（D39③） |
| GT-136 | 内嵌模式 Enter 键提交 | Sidebar/CloneGitRespository `handleInlineEnter` | 输入框中按 Enter 等同确认按钮 | 已有 | B10：克隆的 URL 输入框按 Enter 等同确认（JS 内嵌模式的 handleInlineEnter；Rust 的弹窗也接受 Enter，只多不少） |
| GT-137 | Clone 时未装 Git（内嵌显示 GitNotFoundMessage，弹窗显示 GitNotFoundModal） | Sidebar/CloneGitRespository | — | 已有 | B10：未装 Git 时弹窗显示 "Git Not Found" 说明和下载链接（`git --version` 在后台线程检查） |
| GT-138 | GitPageFooter："Back"（←）、"Cancel"、确认按钮 | GitPageFooter（经 CloneGitRespository/InlineLayout） | 内嵌 clone 页的底栏 | 部分 | B21：打开集合弹窗 Git 页的内嵌克隆底栏：左 "← Back"（失败或 SSH 页时）与 "{n} of {m} selected"，右 Cancel 与确认按钮。差异：克隆进行中仍显示 Cancel（JS 隐藏底栏）（D39④） |
| GT-139 | GitRepoHeader：图标块 + 仓库名 + "Cloned to {~/path}" | GitRepoHeader（经 CloneGitRespository） | 内嵌 clone 扫描完成后显示 | 部分 | B10：扫描完成后弹窗内显示仓库名 + "Cloned to {path}"（完整路径，不缩写 ~） |
| GT-140 | 打开集合弹窗 Git 页 tab "From Git repo URL"（tablist，←/→/Home/End 键切换，忙碌时锁定） | OpenCollectionModal/sidebar/GitPage、GitPageTabs、GitUrlTab | 内嵌 clone 表单；目前只有一个 tab 时不显示 tab 头 | 部分 | B21：打开集合弹窗 Git 页内嵌克隆表单（JS 只有一个 tab，不显示 tab 头，Rust 同样）；克隆进行中其他页禁用，切到别的页或关闭弹窗即停止克隆。差异：克隆进行中仍显示 Cancel（JS 隐藏底栏，D39④） |
| GT-141 | 侧栏 ghost 行（Git 徽标 + 名称，tooltip "{name} — click to clone from {remote}"） | Sidebar/Collections/GitRemoteCollectionRow | workspace 中有 remote 但本地不存在的集合；点击打开 clone | 已有 | B14：见 SH-112 |
| GT-142 | ghost 行 ⋯ / 右键菜单 "Clone from Git" | Sidebar/Collections/GitRemoteCollectionRow | 打开 clone 弹窗 | 已有 | B14：ghost 行 ⋯ / 右键 "Clone from Git" 打开 Clone 弹窗 |
| GT-143 | ghost 行菜单 "Copy Git URL"（toast "Git URL copied" / "Failed to copy URL"） | Sidebar/Collections/GitRemoteCollectionRow | 复制 remote | 已有 | B14："Copy Git URL" 复制并 toast "Git URL copied" |
| GT-144 | ghost 行菜单 "Remove Git Remote" | Sidebar/Collections/GitRemoteCollectionRow | 打开 RemoveGitRemote 弹窗 | 已有 | B14："Remove Git Remote" 打开确认弹窗（GT-150） |
| GT-145 | Workspace 概览集合卡片：徽标 "Git"、"Not cloned"、remote URL 行 | WorkspaceHome/WorkspaceOverview/CollectionsList | 非默认 workspace 显示 | 已有 | src/workspace.rs 无 remote 字段；B14：非默认工作区概览卡片："Git" 徽标、"Not cloned"、remote URL 行；workspace.yml 的 remote 读写见 workspaces.rs；B14b 返修："Git" 徽标与 remote 行按规范化路径（path_key）查找，同一文件夹的多个条目 set/clear remote 时全部更新（同 JS） |
| GT-146 | 概览卡片菜单 "Copy Git URL" | WorkspaceHome/WorkspaceOverview/CollectionsList | 复制 remote，toast "Git URL copied" | 已有 | B14：卡片 "Copy Git URL"，toast "Git URL copied" |
| GT-147 | 概览卡片菜单 "Connect to Git" | WorkspaceHome/WorkspaceOverview/CollectionsList | 打开 ConnectGitRemote；集合不在本地时报错 | 已有 | B14：卡片 "Connect to Git" 打开 ConnectGitRemote；集合不在本地时 toast "Cannot connect a Git remote to a collection that is not present locally" |
| GT-148 | ConnectGitRemote 弹窗：标题 "Connect to Git" / "Update Git Remote"、说明（"Linking {name} to a remote Git repository." "The URL is saved in workspace.yml only…"）、按钮 "Connect" / "Update" | WorkspaceHome/.../ConnectGitRemote | 写入 workspace.yml 的 remote，toast "Git remote connected" | 已有 | B14：标题 "Connect to Git"/"Update Git Remote"，说明 "Linking {name} to a remote Git repository." 与 "The URL is saved in workspace.yml only…"，按钮 "Connect"/"Update"；写入 workspace.yml 的 remote 并在 .gitignore 的 Bruno 管理段加 "<集合>/"，toast "Git remote connected" |
| GT-149 | ConnectGitRemote 输入框 "Git Remote URL"（placeholder "https://github.com/owner/repo"，自动聚焦，错误 "Git remote URL is required" / "Enter a valid Git URL"） | WorkspaceHome/.../ConnectGitRemote | — | 已有 | B14："Git Remote URL" 输入框，placeholder "https://github.com/owner/repo"，自动聚焦，错误 "Git remote URL is required" / "Enter a valid Git URL"（http(s)://、git@、ssh://、git://） |
| GT-150 | 概览卡片菜单 "Remove Git Remote" + 弹窗（"Disconnect {name} from its Git remote?"、URL、说明、按钮 "Remove"，toast "Git remote removed"） | WorkspaceHome/.../RemoveGitRemote | 只从 workspace.yml 移除 remote | 已有 | B14："Disconnect {name} from its Git remote?"、URL、说明、"Remove"；只从 workspace.yml 去掉 remote 并清理 .gitignore 管理段，toast "Git remote removed" |
| GT-151 | 点击未克隆集合 toast "Collection \"{name}\" needs to be cloned first" | WorkspaceHome/WorkspaceOverview/CollectionsList | — | 已有 | B14：点击未克隆集合卡片 toast "Collection \"{name}\" needs to be cloned first" |

## Notes

- 设计分歧需用户拍板：Rust 版在集合是仓库子目录时禁用 push/pull/切分支，并要求干净仓库才能切分支、禁止范围外已暂存时提交；JS 版允许，只给提示（GT-026、GT-031、GT-039、GT-100）。要 1:1 复刻需改 status.rs 的 guard 和 git/*.rs 的校验。
- Rust 版几乎每个写操作都多一个确认框，有未保存草稿时直接拒绝而不是确认后继续（GT-055）。要 1:1 复刻需删掉多余确认，并改为 "Unsaved requests" / "Continue" 流程。
- Access tokens（GT-030、GT-111~117）：用户 2026-12-29 选定用系统的 Git 凭据管理器（`git credential approve/fill/reject`，应用自己不存 token），见 D43。
- 可视化 diff（GT-066~075）依赖 .bru/.yml 解析成请求结构；native/crates/files 已有解析器，但两栏对齐、可折叠表格、逐词高亮在 egui 里要自己画，工作量大。
- 冲突内联代码编辑器（GT-083）：egui TextEdit 没有 CodeMirror 的语法高亮和冲突标记高亮，需要 egui_extras syntect 或自己写 layouter。
- 窗口焦点刷新（GT-016）可用 `ctx.input(|i| i.focused)` 的变化检测实现。
- Clone 整套流程（GT-119~140）在 Rust 中完全没有，需新建模块：clone 进度流、ls-remote 分支列表、SSH key 枚举、集合扫描、多选列表。开始页、ghost 行、Open collection 弹窗这几个入口都依赖它。
- Workspace remote（GT-141~151）依赖 workspace.yml 的 `remote` 字段读写，src/workspace.rs 目前不支持。 B14：src/workspaces.rs 按 JS 读写 remote 与 .gitignore 管理段，ghost 行与概览卡片已做。
- toast 体系：Rust 用面板底栏 notice 代替 toast，所有成功/失败文案都不同（GT-014）；是否引入全局 toast 需要统一决定（其他区域也会遇到）。
