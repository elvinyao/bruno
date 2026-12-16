# 07 Git 区域 UI 清单（JS 参照 vs Rust 移植）

JS 路径前缀 `packages/bruno-app/src/components/`；Rust 路径前缀 `native/`。
Rust 现状：已有 = 行为与文案基本一致；部分 = 有对应功能但文案、位置、交互或条件不同；缺失 = 没有对应实现。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| GT-001 | 入口 / 集合右键菜单 "Git" | Sidebar/Collections/Collection/CollectionRow/index.jsx (id `git`) | 确保集合已挂载，打开该集合的单例 Git tab | 部分 | src/app/chrome.rs `show_git`：入口是主菜单 Menu→"Git" 和顶栏 "Git" 按钮；单集合应用，无集合右键菜单 |
| GT-002 | 入口 / 集合区标题栏菜单 "Git (workspace)" | Sidebar/Sections/CollectionsSection/index.js (id `workspace-git`) | 非默认 workspace 且有路径时显示；打开 workspace 所在仓库的 Git tab | 部分 | src/app/chrome.rs `git_scope`：Git 页顶部 "Collection" / "Workspace" 两个切换 tab，保留各自状态 |
| GT-003 | 入口 / Git 特殊 tab（图标 + "Git"） | RequestTabs/RequestTab/SpecialTab.js；utils/tabs/git-panel.js | 每集合一个 tab（uid `${uid}-git`），可关闭 | 已有 | src/app/chrome.rs `strip`：`request_tab(ui, "", "Git", …)`，忙碌或弹窗时不可关闭 |
| GT-004 | 入口 / Git tab 重启后恢复 | utils/snapshot/index.js（`git` 单例类型） | 重启后恢复 Git tab 且沿用同一 uid | 缺失 | Page::Git 不进入快照 |
| GT-005 | 入口 / 开始页 "Clone a collection from Git" | StartPage/index.js (id `clone`) | 打开 Clone Git Repository 弹窗 | 缺失 | 无 clone 功能 |
| GT-006 | 面板状态 / "Loading the collection…" | GitPanel/index.js + useCollectionMount | 打开 tab 时挂载集合期间显示 | 缺失 | Rust 没有挂载概念，可能不需要 |
| GT-007 | 面板状态 / 挂载失败错误条（标题 "Git"） | GitPanel/index.js | 挂载失败时显示 ErrorBanner，不循环重试 | 缺失 | — |
| GT-008 | 面板状态 / 未装 Git："Git was not found on this computer. Install Git, then restart Bruno." | GitPanel/index.js | `app.gitVersion` 为空时显示 | 已有 | crates/git/src/ui.rs "missing-git" 区域，文案一致 |
| GT-009 | 面板状态 / "How to install Git" 按钮 | GitPanel/index.js | 打开 GitNotFoundModal | 已有 | ui.rs → `Manager::Missing` |
| GT-010 | GitNotFoundModal：标题 "Git Not Found"、说明文字、链接 "Download Git for {OS}" | Git/GitNotFoundModal、Git/GitNotFoundMessage | 按系统给出 git-scm 下载链接，在浏览器打开 | 部分 | ui/manager.rs `Manager::Missing`：说明文案不同（"Install Git and make sure the git command is available on PATH."），多一个 "Check again" 按钮 |
| GT-011 | 面板状态 / "Reading the repository…" | GitPanel/index.js | 首次读 status 时显示 | 部分 | ui.rs 文案为 "Reading repository…"；失败时 "Git unavailable" |
| GT-012 | 错误条（ErrorBanner，标题 "Git"，可关闭 ×） | GitPanel/index.js | 显示最近一次 Git 错误，× 清除；同时弹 toast.error（首行） | 部分 | ui.rs 底部 feedback 栏红字，无关闭按钮、无 toast |
| GT-013 | "Retry" 按钮 | GitPanel/index.js | status 读取失败时清错并重读 | 缺失 | 只能用工具栏 "Refresh" |
| GT-014 | 成功提示 toast（"Repository initialized" "Fetched" "Pulled" "Pushed" "Committed" "Stashed" "Stash applied" "Stash popped" "Marked as resolved" "Switched to …" "Deleted …" "Updated …" "Added …" 等） | useGitPanel `run(..., {successMessage})` | 操作成功后 toast | 部分 | lib.rs `notice` → 底部绿色文字，文案来自 git/*.rs，与 JS 不同 |
| GT-015 | 忙碌状态（按钮 loading） | 各组件 `loading={busyAction===…}` | 只在对应按钮上转圈 | 部分 | ui.rs 底部 Spinner + 动作名，整个面板禁用 |
| GT-016 | 自动刷新：窗口重新获得焦点时刷新 | useGitPanel（window `focus` 事件） | 外部改动后回到应用即刷新 | 缺失 | 只在打开 Git 页、保存后、手动 Refresh 时刷新 |
| GT-017 | 非仓库页：图标 + "This folder is not in a Git repository" + 路径 + 说明 "Creates a repository on branch main. Add a remote afterwards from the ⋯ menu." | GitPanel/NotARepo | 目标目录不在仓库内时显示 | 部分 | ui/manager.rs `initialize`：说明文案为 "Creates a repository on main. Add a remote from the ••• menu." |
| GT-018 | "Initialize repository" 按钮 | GitPanel/NotARepo | 直接 git init（分支 main） | 部分 | manager.rs：先弹 "Initialize repository" 确认框（"Create a Git repository on branch main in this folder?"）再执行 |
| GT-019 | 工具栏 / 分支按钮（分支图标 + 当前分支，分离时 "detached HEAD"） | GitPanel/Toolbar | 打开 Branches 弹窗 | 已有 | ui.rs `branch_menu`：分离时显示 "Detached · {oid8}"，长名截断，tooltip "Branches · {name}" |
| GT-020 | 工具栏 / ahead/behind 计数 ↑n ↓n（tooltip "Tracking {upstream}" / "No upstream branch"） | GitPanel/Toolbar | 显示与上游的差异 | 部分 | ui.rs caption，仅宽度 >510 时显示，无 tooltip；上游消失时显示 "gone" |
| GT-021 | 工具栏 / 上游名或 "no upstream" | GitPanel/Toolbar | 显示跟踪分支 | 已有 | ui.rs 同一 caption |
| GT-022 | 工具栏 / "Fetch" 按钮 | GitPanel/Toolbar | 无 remote 时禁用；执行 fetch | 已有 | ui.rs：子目录范围时还需有 upstream |
| GT-023 | 工具栏 / "Pull" 下拉按钮（带 ▾） | GitPanel/Toolbar（MenuDropdown） | 无 upstream 时禁用；有未保存请求先确认 | 部分 | ui/controls.rs `actions`：在侧栏 menu_button "Pull"；不可用时在菜单里显示说明文字而非禁用 |
| GT-024 | Pull 菜单项 "Pull (merge)" | GitPanel/Toolbar | merge 方式 pull | 部分 | controls.rs 文案 "Pull with merge" |
| GT-025 | Pull 菜单项 "Pull (rebase)" | GitPanel/Toolbar | rebase 方式 pull | 部分 | controls.rs 文案 "Pull with rebase"，多一个确认框 "Rebase local commits onto upstream?" |
| GT-026 | 工具栏 / "Push" 按钮 | GitPanel/Toolbar | 无 remote、无提交或分离 HEAD 时禁用；首次 push 自动设 upstream | 部分 | controls.rs "Push…" 在侧栏，有确认框；子目录范围时禁用（JS 允许） |
| GT-027 | 工具栏 / 刷新图标按钮（tooltip "Refresh"） | GitPanel/Toolbar | 重读 status 和 stash | 已有 | ui.rs 文字按钮 "Refresh" |
| GT-028 | 工具栏 / 更多菜单 ⋯（tooltip "More Git actions"） | GitPanel/Toolbar | 打开菜单 | 已有 | ui.rs menu_button "•••" |
| GT-029 | 更多菜单项 "Remotes…" | GitPanel/Toolbar | 打开 Remotes 弹窗 | 已有 | ui.rs → `Manager::remotes` |
| GT-030 | 更多菜单项 "Access tokens…" | GitPanel/Toolbar | 打开 Access tokens 弹窗 | 缺失 | 无 token 存储 |
| GT-031 | 工具栏 / 子目录提示 "Repository {root}. Branch, pull and push affect the whole repository." | GitPanel/Toolbar | 集合是仓库子目录时显示 | 缺失 | Rust 策略相反：子目录时禁用分支/pull/push 并提示 "Open the repository root…" |
| GT-032 | 操作横幅 / 范围外冲突提示 "Resolve {n} conflicted file(s) outside this folder before committing." | GitPanel/OperationBanner | 无进行中操作但范围外有冲突时显示 | 部分 | ui.rs 提交框下红字 `commit_guard`："Resolve repository conflicts before committing." |
| GT-033 | 操作横幅 / "Merge in progress" / "Rebase in progress" + 状态文字（"All conflicts are resolved." / "{n} conflicted file(s) in this folder." / "Resolve {n} more outside this folder before continuing."） | GitPanel/OperationBanner | merge/rebase 停下时显示 | 部分 | controls.rs `actions`：只显示粗体 "Merge"/"Rebase"；子目录时 "Finish at the repository root." |
| GT-034 | 操作横幅 / "Commit merge" / "Continue rebase" 按钮 | GitPanel/OperationBanner | 有冲突时禁用；继续操作 | 部分 | controls.rs 文案 "Continue"，确认框 "Continue with all staged repository changes?" |
| GT-035 | 操作横幅 / "Abort" 按钮 | GitPanel/OperationBanner | 打开放弃确认 | 已有 | controls.rs "Abort…" |
| GT-036 | 放弃确认框：标题 "Abort the {operation}?"，正文 "The repository goes back to how it was before the {operation} started. Conflict resolutions made so far are lost."，按钮 "Abort"（danger） | GitPanel/OperationBanner | 确认后 git merge/rebase --abort | 部分 | controls.rs 通用确认框 "Abort this operation and discard its resolutions?" + "Confirm" |
| GT-037 | 提交框 / 提交信息 textarea（placeholder "Commit message (Ctrl/Cmd+Enter to commit)"；被禁用时 placeholder 为禁用原因） | GitPanel/CommitBox | 3 行；操作进行中或有冲突时禁用 | 部分 | ui.rs `changes`：hint "Commit message"，2 行，8192 字符上限，禁用原因另行红字显示 |
| GT-038 | 快捷键 Ctrl/Cmd+Enter 提交 | GitPanel/CommitBox | 在 textarea 内触发提交 | 缺失 | — |
| GT-039 | 提交框 / 范围外已暂存提示 "{n} file(s) is/are also staged outside this collection and will be committed too." | GitPanel/CommitBox | 提示但允许提交 | 部分 | ui.rs "{n} staged outside this collection"，且 `commit_guard` 阻止提交（"Unstage changes outside the collection first."） |
| GT-040 | 提交按钮 "Commit {n} staged file(s)" / "Commit" | GitPanel/CommitBox | 有暂存且信息非空时可用；成功后清空信息 | 部分 | ui.rs 固定文案 "Commit staged"，满宽橙色 |
| GT-041 | 提交禁用原因 "Finish the {operation} with the button above" / "Resolve all conflicts before committing" | GitPanel/index.js | 作为 placeholder 显示 | 部分 | status.rs `commit_guard` 文案不同 |
| GT-042 | 改动列表 / 空状态 "No changes" / "No changes in this folder" | GitPanel/ChangeList | 无改动时显示 | 部分 | ui.rs "No collection changes" |
| GT-043 | 改动列表 / 分区 "Merge conflicts" + 计数 | GitPanel/ChangeList | 列出冲突文件，行内无按钮 | 部分 | ui.rs 分区名 "Conflicts"（status.rs `Area::label`） |
| GT-044 | 改动列表 / 分区 "Staged changes" + 计数 | GitPanel/ChangeList | 列出已暂存文件 | 部分 | 分区名 "Staged" |
| GT-045 | 改动列表 / 分区 "Changes" + 计数 | GitPanel/ChangeList | 列出未暂存/未跟踪文件 | 已有 | 分区名 "Changes" |
| GT-046 | 分区头按钮 "Unstage all"（−） | GitPanel/ChangeList | 取消暂存全部（含重命名源路径） | 缺失 | Action 只有单文件 Toggle |
| GT-047 | 分区头按钮 "Discard all changes"（↶） | GitPanel/ChangeList | 丢弃全部未暂存改动（经确认） | 缺失 | — |
| GT-048 | 分区头按钮 "Stage all"（+） | GitPanel/ChangeList | 暂存全部改动 | 缺失 | — |
| GT-049 | 文件行：相对集合目录的路径，点击选中，tooltip 为路径或 "{from} → {path}" | GitPanel/ChangeList `FileRow` | 选中后右侧显示 diff 或冲突 | 部分 | ui.rs `file_row`：显示完整仓库路径，重命名无 from→to |
| GT-050 | 文件行状态码徽标（M/A/D/R/U，冲突用三角图标；tooltip "Added" "Modified" "Deleted" "Renamed" "Untracked" "Conflict"） | GitPanel/ChangeList + utils STATUS_LABELS | 按状态着色 | 部分 | ui.rs 在行首画字母并着色，无 tooltip，无冲突图标 |
| GT-051 | 行内按钮 "Stage"（+） | GitPanel/ChangeList | 暂存单个文件 | 已有 | ui.rs `file_row` 行尾 + 号，tooltip "Stage"；diff 头部也有 "Stage" 按钮 |
| GT-052 | 行内按钮 "Unstage"（−） | GitPanel/ChangeList | 取消暂存（重命名时连同源路径） | 已有 | ui.rs 行尾 − 号，tooltip "Unstage" |
| GT-053 | 行内按钮 "Discard changes"（↶） | GitPanel/ChangeList | 丢弃单个文件（经确认） | 部分 | ui.rs `diff_pane` 头部 "Discard…"，只对选中的 Changes 文件；有未保存草稿时禁用 |
| GT-054 | 丢弃确认框：标题 "Discard changes?"，正文 "Discard changes to {n} file(s)? Untracked files are deleted. This cannot be undone."，按钮 "Discard"（danger） | GitPanel/index.js | 确认后丢弃 | 部分 | controls.rs 通用确认框：未跟踪 "Permanently delete the untracked file {path}?"，否则 "Discard unstaged changes to {path}? …" |
| GT-055 | 未保存请求确认框：标题 "Unsaved requests"，正文 "{n} unsaved request change(s) in this repository. {Action} changes files on disk…"，按钮 "Continue" | GitPanel/index.js `confirmDrafts` | checkout/pull/stash/discard 前提示，可继续 | 部分 | lib.rs `start`：有草稿时直接拒绝，提示 "Save or discard unsaved request or collection edits before changing files." |
| GT-056 | Stash 区 / 标题 "Repository stashes" | GitPanel/StashList | 侧栏底部常驻区块 | 部分 | controls.rs 改为菜单按钮 "Stash ({n})" |
| GT-057 | Stash 区 / 子目录提示 "Stash saves this folder. Apply and Pop affect the whole repository." / "Unstage changes outside this folder to stash here." | GitPanel/StashList | 子目录范围时显示 | 缺失 | — |
| GT-058 | Stash 消息输入框（placeholder "Stash message (optional)"） | GitPanel/StashList | 可选 stash 消息，成功后清空 | 部分 | controls.rs hint "Optional stash message"，256 字符上限 |
| GT-059 | "Stash" 按钮 | GitPanel/StashList | 无改动或范围外有暂存时禁用；先做未保存请求确认 | 部分 | controls.rs "Stash changes + untracked" |
| GT-060 | Stash 条目（消息，tooltip 全文） | GitPanel/StashList | 列出全部 stash | 部分 | controls.rs caption "#{index}  {subject}" |
| GT-061 | Stash 条目按钮 "Apply (keep stash)" | GitPanel/StashList | apply 保留 stash | 已有 | controls.rs "Apply" |
| GT-062 | Stash 条目按钮 "Pop (apply and remove)" | GitPanel/StashList | pop，无确认 | 部分 | controls.rs "Pop…"，多确认框 "Apply stash #{i} and drop it on success?" |
| GT-063 | Stash 条目按钮 "Drop" + 确认框 "Drop stash?" / "“{message}” is deleted for good." / "Drop"（danger） | GitPanel/StashList | 确认后删除 stash | 部分 | controls.rs "Drop…"，通用确认 "Drop stash #{i} permanently? {subject}" + "Confirm" |
| GT-064 | 详情区空状态 "Select a file to see its changes." | GitPanel/index.js | 未选文件时显示 | 部分 | ui.rs "Select a file to inspect changes" |
| GT-065 | Diff 头部：文件路径 | GitPanel/FileDiff | 显示所选文件 | 已有 | ui.rs `diff_pane`；另有区域名 caption、窄屏 "Back" 按钮 |
| GT-066 | Diff 视图切换 SegmentedControl "Visual" / "Text" | GitPanel/FileDiff | .bru/.yml 请求文件可切换可视化和文本 diff，默认 Visual | 缺失 | 只有文本 diff |
| GT-067 | 可视化 diff 列头：staged 为 "HEAD" / "Staged"；changes 为 "Staged or HEAD" / "Working tree" | GitPanel/FileDiff + Git/VisualDiffViewer/VisualDiffContent | 左右两栏标题 | 缺失 | — |
| GT-068 | 可视化 diff 折叠分区 "URL" "Params" "Headers" "Auth" "Body"（▸/▾，未变化的默认折叠） | Git/VisualDiffViewer/VisualDiffContent、CollapsibleDiffRow | 点击标题展开/折叠 | 缺失 | — |
| GT-069 | 可视化 diff / URL 区：方法 + URL 逐词高亮 | Git/VisualDiffViewer/VisualDiffUrlBar | 增删部分着色 | 缺失 | — |
| GT-070 | 可视化 diff / Params 表 "Query Parameters"、"Path Parameters"（A/D/M 徽标、只读勾选框、Key、Value） | Git/VisualDiffViewer/VisualDiffParams | 按名称比对参数 | 缺失 | — |
| GT-071 | 可视化 diff / Headers 表（A/D/M、勾选框、Key、Value） | Git/VisualDiffViewer/VisualDiffHeaders | 按名称比对请求头 | 缺失 | — |
| GT-072 | 可视化 diff / Auth 区（"Auth Mode" 行 + 各认证类型字段表，如 "Basic Auth" "Bearer Token"） | Git/VisualDiffViewer/VisualDiffAuth | 比对认证模式和字段 | 缺失 | — |
| GT-073 | 可视化 diff / Body 区（body 模式行 + JSON/Text/XML/表单表格/GraphQL "Query" "Variables"） | Git/VisualDiffViewer/VisualDiffBody | 比对请求体 | 缺失 | — |
| GT-074 | 可视化 diff 底注 "Scripts, tests, variables and docs are compared in the Text view." | GitPanel/FileDiff | 提示其余内容看文本视图 | 缺失 | — |
| GT-075 | 可视化 diff 空状态 "No content to display" | Git/VisualDiffViewer/VisualDiffContent | 两侧都无数据时显示 | 缺失 | — |
| GT-076 | 文本 diff（整文件逐行，+/− 槽位，增删着色） | GitPanel/FileDiff/TextDiff | diffLines 比较新旧全文 | 部分 | ui.rs 显示 git unified diff（含 diff/index/@@ 头，只有上下文行），空时 "No text changes" |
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
| GT-093 | 删除分支图标（tooltip "Delete branch"）+ 确认框 "Delete {name}?" / "The local branch is deleted. The remote branch, if any, stays." / "Delete" | GitPanel/BranchesModal | 删除本地分支 | 部分 | manager.rs 红色文字按钮 "Delete"，确认 "Delete the merged local branch {name}?" |
| GT-094 | 强制删除："{name} is not merged" / "Its commits are not on any other branch. Deleting it may lose them." / "Delete anyway" | GitPanel/BranchesModal | 普通删除报 not fully merged 时提供 -D | 缺失 | git/branches.rs 只用 `branch -d`，未合并直接报错 |
| GT-095 | 分区标题 "Remote" + 远程分支行 | GitPanel/BranchesModal | 列出远程分支 | 已有 | "REMOTE"，空时 "No remote branches"；标题旁多一个 "Fetch" 按钮 |
| GT-096 | 远程分支 "Check out" 按钮 | GitPanel/BranchesModal | 唯一匹配直接切换；冲突时弹选择框 | 已有 | manager.rs 相同判定逻辑 |
| GT-097 | 跟踪选择框 "Check out {remote}"：Select "Choose a local branch tracking this remote branch"，按钮 "Switch" | GitPanel/BranchesModal | 多个本地分支跟踪同一远程分支时选择 | 已有 | manager.rs `tracking_choice`，用 selectable 列表替代下拉框；标题 "Check out remote branch" |
| GT-098 | 跟踪名称输入 "Local branch name already in use. Choose a new name." + "Create and switch" | GitPanel/BranchesModal | 默认本地名被占用时输入新名 | 已有 | manager.rs `tracking_choice` |
| GT-099 | 未提交改动框 "You have uncommitted changes" / 正文 / "Stash and switch" | GitPanel/BranchesModal | 先 stash（"Before switching to {name}"）再切换 | 部分 | controls.rs：确认文案后拼接 stash 说明，按钮 "Stash and switch" |
| GT-100 | "Switch anyway" 按钮 | GitPanel/BranchesModal（footerLeft） | 不 stash，带着改动切换 | 缺失 | status.rs `switch_guard` 要求干净仓库 |
| GT-101 | 切换失败 toast "Your changes are saved in the stash \"Before switching to {name}\". Pop it to get them back." | GitPanel/BranchesModal | stash 后切换失败时提示 | 缺失 | — |
| GT-102 | Remotes 弹窗：标题 "Remotes" | GitPanel/RemotesModal | 管理 remote | 已有 | manager.rs `remote_list` |
| GT-103 | 已有 remote 行：以 remote 名为 label 的 URL 输入框 | GitPanel/RemotesModal | 编辑 URL | 已有 | manager.rs：名称为粗体标签；拒绝含凭据的 URL；不可显示时提示 "URL hidden · enter a clean replacement" |
| GT-104 | remote 行 "Save" | GitPanel/RemotesModal | URL 改变时可用 | 已有 | manager.rs，经确认 "Replace the URL for {name} with {url}?" |
| GT-105 | remote 行删除图标（tooltip "Remove {name}"） | GitPanel/RemotesModal | 直接删除，无确认 | 部分 | manager.rs 红色 "Remove"，经确认 "Remove {name} and its local remote-tracking references?" |
| GT-106 | 分区标题 "Add a remote" | GitPanel/RemotesModal | — | 已有 | "ADD A REMOTE" |
| GT-107 | Name 输入框（label "Name"，无 remote 时默认 "origin"） | GitPanel/RemotesModal | 新 remote 名 | 已有 | manager.rs，hint "Name" |
| GT-108 | URL 输入框（label "URL"，placeholder "https://github.com/team/collection.git or git@github.com:team/collection.git"） | GitPanel/RemotesModal | 新 remote URL | 部分 | manager.rs placeholder 只有 HTTPS 示例；输入时拦截含 @、?、#、% 的值 |
| GT-109 | "Add" 按钮 | GitPanel/RemotesModal | 名称和 URL 非空时可用；成功后清空 | 已有 | manager.rs，额外校验名称合法、不重名，经确认框 |
| GT-110 | Remotes 底注 "HTTPS remotes use the access token saved for their host, or your Git credential helper. SSH remotes use your SSH agent." | GitPanel/RemotesModal | 说明认证方式 | 部分 | manager.rs 文案 "Use a clean HTTPS, Git SSH or absolute local URL. Authentication uses your Git helper or SSH agent." |
| GT-111 | Access tokens 弹窗：标题 "Access tokens" + 说明 "A token is used for HTTPS remotes on its host…" | GitPanel/CredentialsModal | 管理按 host 加密保存的 token | 缺失 | — |
| GT-112 | token 列表行（host、username、删除图标 "Remove the token for {host}"） | GitPanel/CredentialsModal | 删除某 host 的 token | 缺失 | — |
| GT-113 | "Host" 输入框（placeholder "github.com"） | GitPanel/CredentialsModal | — | 缺失 | — |
| GT-114 | "Username" 输入框（placeholder "your username"） | GitPanel/CredentialsModal | — | 缺失 | — |
| GT-115 | "Token" 密码输入框 | GitPanel/CredentialsModal | 不回显 | 缺失 | — |
| GT-116 | "Save token" 按钮 + toast "Saved the token for {host}" | GitPanel/CredentialsModal | 三项非空时可用；保存后清空 | 缺失 | — |
| GT-117 | Access tokens 错误显示 | GitPanel/CredentialsModal | 读取/保存失败提示 | 缺失 | — |
| GT-118 | 通用确认框（标题、正文、"Cancel"、确认按钮，danger 色） | components/MockServer/MockConfirmModal（被 GitPanel 各处复用） | 所有危险操作二次确认 | 部分 | controls.rs `dialogs`：统一 "Cancel" / "Confirm"（stash 切换为 "Stash and switch"），无标题；确认前若 status 变化则作废 |
| GT-119 | Clone 弹窗标题 "Clone Git Repository" | Sidebar/CloneGitRespository | 从开始页、侧栏 ghost 行打开 | 缺失 | — |
| GT-120 | "Repository URL" 输入框（placeholder "https://github.com/org/repo"）+ 提示 "Any git host: GitHub, GitLab, Bitbucket or self-hosted." | Sidebar/CloneGitRespository | 输入/粘贴仓库地址，改动时重置分支 | 缺失 | — |
| GT-121 | URL 校验错误 "Repository URL is required" / "Please enter a valid git repository URL" | Sidebar/CloneGitRespository | 提交时校验 | 缺失 | — |
| GT-122 | 已知仓库头（仓库名 + URL，替代 URL 输入框） | Sidebar/CloneGitRespository（`collectionRepositoryUrl`） | 从 ghost 行打开时显示 | 缺失 | — |
| GT-123 | "Clone to location" 只读输入框（点击选目录）+ 错误 "Location is required" | Sidebar/CloneGitRespository | 选择克隆位置，默认 workspace 位置 | 缺失 | — |
| GT-124 | "Browse" 链接 | Sidebar/CloneGitRespository | 打开系统目录选择 | 缺失 | — |
| GT-125 | "Branch" 可搜索下拉（placeholder "Loading branches..." / "Repository default"，"No branches match your search"，失败提示 "Branches could not be listed for this repository. Cloning will use the default branch."） | Sidebar/CloneGitRespository + useBranchListing | ls-remote 列出分支 | 缺失 | — |
| GT-126 | 进度步骤 "Cloning repository" / "Cloning failed"、"Scanning for Bruno files" / "Scan failed"（转圈/错误图标，进度信息框） | Sidebar/CloneGitRespository | 显示 clone 与扫描进度 | 缺失 | — |
| GT-127 | toast "Repository cloned successfully" / "Repository scanned successfully"；失败时 IpcErrorModal | Sidebar/CloneGitRespository | — | 缺失 | — |
| GT-128 | 扫描结果为空 "No Bruno collections were found in this repository." | Sidebar/CloneGitRespository | — | 缺失 | — |
| GT-129 | 集合选择列表 "Collections"（搜索框 "Search Collections"/"Search collections"、全选、逐项勾选、相对路径） | Sidebar/CloneGitRespository（SelectionList） | 选择要打开的集合 | 缺失 | — |
| GT-130 | 跳过路径警告 | Sidebar/CloneGitRespository（SkippedPathsWarning） | 列出被跳过的集合路径 | 缺失 | — |
| GT-131 | 底栏 "{n} of {m} selected" | Sidebar/CloneGitRespository | 扫描完成后显示 | 缺失 | — |
| GT-132 | 底栏确认按钮 "Clone" / "Close" / "Open" + "Cancel" + 错误时 "Back" | Sidebar/CloneGitRespository | 按阶段切换文案；Open 打开所选集合 | 缺失 | — |
| GT-133 | SSH 回退：标题 "Use your SSH credentials instead?" + 说明 + "Show details" / "Hide details" 原始错误 | Sidebar/CloneGitRespository/SshFallbackPanel | HTTPS 缺凭据且本机有 SSH key 时出现 | 缺失 | — |
| GT-134 | SSH 回退："SSH account" 下拉 + "{n} key(s) found in ~/.ssh" | Sidebar/CloneGitRespository/SshFallbackPanel | 选择 SSH key | 缺失 | — |
| GT-135 | SSH 回退："Repository URL" 输入框（转换后的 SSH 地址） | Sidebar/CloneGitRespository/SshFallbackPanel | 可修改后再 Clone | 缺失 | — |
| GT-136 | 内嵌模式 Enter 键提交 | Sidebar/CloneGitRespository `handleInlineEnter` | 输入框中按 Enter 等同确认按钮 | 缺失 | — |
| GT-137 | Clone 时未装 Git（内嵌显示 GitNotFoundMessage，弹窗显示 GitNotFoundModal） | Sidebar/CloneGitRespository | — | 缺失 | — |
| GT-138 | GitPageFooter："Back"（←）、"Cancel"、确认按钮 | GitPageFooter（经 CloneGitRespository/InlineLayout） | 内嵌 clone 页的底栏 | 缺失 | — |
| GT-139 | GitRepoHeader：图标块 + 仓库名 + "Cloned to {~/path}" | GitRepoHeader（经 CloneGitRespository） | 内嵌 clone 扫描完成后显示 | 缺失 | — |
| GT-140 | 打开集合弹窗 Git 页 tab "From Git repo URL"（tablist，←/→/Home/End 键切换，忙碌时锁定） | OpenCollectionModal/sidebar/GitPage、GitPageTabs、GitUrlTab | 内嵌 clone 表单；目前只有一个 tab 时不显示 tab 头 | 缺失 | — |
| GT-141 | 侧栏 ghost 行（Git 徽标 + 名称，tooltip "{name} — click to clone from {remote}"） | Sidebar/Collections/GitRemoteCollectionRow | workspace 中有 remote 但本地不存在的集合；点击打开 clone | 缺失 | — |
| GT-142 | ghost 行 ⋯ / 右键菜单 "Clone from Git" | Sidebar/Collections/GitRemoteCollectionRow | 打开 clone 弹窗 | 缺失 | — |
| GT-143 | ghost 行菜单 "Copy Git URL"（toast "Git URL copied" / "Failed to copy URL"） | Sidebar/Collections/GitRemoteCollectionRow | 复制 remote | 缺失 | — |
| GT-144 | ghost 行菜单 "Remove Git Remote" | Sidebar/Collections/GitRemoteCollectionRow | 打开 RemoveGitRemote 弹窗 | 缺失 | — |
| GT-145 | Workspace 概览集合卡片：徽标 "Git"、"Not cloned"、remote URL 行 | WorkspaceHome/WorkspaceOverview/CollectionsList | 非默认 workspace 显示 | 缺失 | src/workspace.rs 无 remote 字段 |
| GT-146 | 概览卡片菜单 "Copy Git URL" | WorkspaceHome/WorkspaceOverview/CollectionsList | 复制 remote，toast "Git URL copied" | 缺失 | — |
| GT-147 | 概览卡片菜单 "Connect to Git" | WorkspaceHome/WorkspaceOverview/CollectionsList | 打开 ConnectGitRemote；集合不在本地时报错 | 缺失 | — |
| GT-148 | ConnectGitRemote 弹窗：标题 "Connect to Git" / "Update Git Remote"、说明（"Linking {name} to a remote Git repository." "The URL is saved in workspace.yml only…"）、按钮 "Connect" / "Update" | WorkspaceHome/.../ConnectGitRemote | 写入 workspace.yml 的 remote，toast "Git remote connected" | 缺失 | — |
| GT-149 | ConnectGitRemote 输入框 "Git Remote URL"（placeholder "https://github.com/owner/repo"，自动聚焦，错误 "Git remote URL is required" / "Enter a valid Git URL"） | WorkspaceHome/.../ConnectGitRemote | — | 缺失 | — |
| GT-150 | 概览卡片菜单 "Remove Git Remote" + 弹窗（"Disconnect {name} from its Git remote?"、URL、说明、按钮 "Remove"，toast "Git remote removed"） | WorkspaceHome/.../RemoveGitRemote | 只从 workspace.yml 移除 remote | 缺失 | — |
| GT-151 | 点击未克隆集合 toast "Collection \"{name}\" needs to be cloned first" | WorkspaceHome/WorkspaceOverview/CollectionsList | — | 缺失 | — |

## Notes

- 设计分歧需用户拍板：Rust 版在集合是仓库子目录时禁用 push/pull/切分支，并要求干净仓库才能切分支、禁止范围外已暂存时提交；JS 版允许，只给提示（GT-026、GT-031、GT-039、GT-100）。要 1:1 复刻需改 status.rs 的 guard 和 git/*.rs 的校验。
- Rust 版几乎每个写操作都多一个确认框，有未保存草稿时直接拒绝而不是确认后继续（GT-055）。要 1:1 复刻需删掉多余确认，并改为 "Unsaved requests" / "Continue" 流程。
- Access tokens（GT-111~117）需要加密存储（对应 electron-store + encryption.js）和 token 走环境变量的安全要求（spec 安全表），Rust 端要选 keyring 或自带加密方案，属于架构决策。
- 可视化 diff（GT-066~075）依赖 .bru/.yml 解析成请求结构；native/crates/files 已有解析器，但两栏对齐、可折叠表格、逐词高亮在 egui 里要自己画，工作量大。
- 冲突内联代码编辑器（GT-083）：egui TextEdit 没有 CodeMirror 的语法高亮和冲突标记高亮，需要 egui_extras syntect 或自己写 layouter。
- 窗口焦点刷新（GT-016）可用 `ctx.input(|i| i.focused)` 的变化检测实现。
- Clone 整套流程（GT-119~140）在 Rust 中完全没有，需新建模块：clone 进度流、ls-remote 分支列表、SSH key 枚举、集合扫描、多选列表。开始页、ghost 行、Open collection 弹窗这几个入口都依赖它。
- Workspace remote（GT-141~151）依赖 workspace.yml 的 `remote` 字段读写，src/workspace.rs 目前不支持。
- toast 体系：Rust 用面板底栏 notice 代替 toast，所有成功/失败文案都不同（GT-014）；是否引入全局 toast 需要统一决定（其他区域也会遇到）。
