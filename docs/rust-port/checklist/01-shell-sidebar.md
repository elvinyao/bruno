# 01 App 外壳与导航 / Sidebar 清单（JS 参考版 → Rust Bruno Native）

范围：AppTitleBar、Electron 菜单、StatusBar、StartPage、WelcomeModal、WorkspaceHome、WorkspaceSidebar、ManageWorkspace、Sidebar（collections 树及全部菜单/弹窗）、OpenCollectionModal、Create/SaveTransientRequest、GlobalSearchModal、Notifications、Toast、Help、BrunoSupport、EmptyAppState/AppView、快捷键、拖放。

路径缩写：JS = `packages/bruno-app/src/components/`（另注明 `providers/`、`pages/`、`bruno-electron/`）；Rust = `native/src/`。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| SH-001 | 标题栏：自定义无边框标题栏（macOS 红绿灯内嵌、全屏样式） | AppTitleBar/index.js | 顶部 36px 标题栏，左/中/右三区 | 部分 | app/chrome.rs `toolbar()`；使用系统原生窗口装饰，非无边框 |
| SH-002 | 标题栏：窗口按钮 Minimize / Maximize(Restore) / Close（Win/Linux） | AppTitleBar/index.js | IPC 最小化/最大化/关闭，最大化时图标切换为 Restore | 已有 | 由 OS 原生窗口装饰提供（main.rs ViewportBuilder） |
| SH-003 | 标题栏：AppMenu "Menu" 汉堡按钮（Win/Linux） | AppTitleBar/AppMenu/index.js | 弹出 File/Edit/View/Help 二级菜单 | 部分 | chrome.rs `Icon::Menu` → `menu()`，但菜单项为 Open collection/New request/Requests/WebSocket/gRPC/Run collection/Git/Refresh/Network，无二级结构 |
| SH-004 | 菜单 File/Collection › "Open Collection" | AppMenu；bruno-electron/src/app/menu-template.js | 打开 collection（原生菜单发 IPC 打开） | 已有 | chrome.rs `menu()` "Open collection…"→ rfd 选目录 |
| SH-005 | 菜单 File › "Preferences" | AppMenu | 打开 Preferences 标签页 | 已有 | B9：菜单 "Preferences" 打开偏好设置标签页（Network 仍保留给集合本机覆盖） |
| SH-006 | 菜单 File/Collection › "Quit"（Cmd+Q / Ctrl+Shift+Q） | AppMenu；menu-template.js | 退出应用（含未保存确认流程） | 部分 | 无菜单项；关闭窗口时 app.rs `Confirm::Quit` 弹未保存确认 |
| SH-007 | 原生菜单 Collection › "Force Quit" | menu-template.js | 跳过确认强制退出 | 缺失 |  |
| SH-008 | 原生菜单 Collection › "Open Recent" / "Clear Recent" | menu-template.js | 系统最近文档列表 / 清空 | 部分 | chrome.rs 工作区下拉列出 `prefs.selections` 中历史 collection；B14：点击后加入侧栏（已打开则切过去），不再替换当前集合；无清空；B14：工作区下拉改为工作区列表；最近的集合在 Open collection 弹窗的 Recents（打开/移除时记录，最多 50 条，可多选打开）；无原生菜单 Open Recent / Clear Recent |
| SH-009 | 菜单 Edit › Undo / Redo / Cut / Copy / Paste / Select All（及 macOS Hide / Hide Others） | AppMenu；menu-template.js | 编辑操作 | 部分 | 无菜单；egui TextEdit 内置快捷键可用；Hide 由 macOS 系统处理 |
| SH-010 | 菜单 View › "Developer Tools"（Toggle DevTools） | AppMenu；menu-template.js | 打开 Chromium 开发者工具 | 缺失 | egui 无对应（可用 egui inspection 替代，需决定） |
| SH-011 | 菜单 View › "Reset Zoom"/"Actual Size" / "Zoom In" / "Zoom Out" | AppMenu；menu-template.js | 界面缩放 Cmd+0 / Cmd+Plus / Cmd+- | 部分 | B9：无菜单；Zoom In/Out/Reset 快捷键改为键位表驱动（步长 10%，50–150%）并写入 display.zoomPercentage |
| SH-012 | 菜单 View › "Full Screen"（togglefullscreen） | AppMenu；menu-template.js | 切换全屏 | 缺失 | 可用 ViewportCommand::Fullscreen 实现 |
| SH-013 | 原生菜单 Window › Minimize / Close | menu-template.js | 最小化 / 关闭窗口 | 部分 | 仅 OS 窗口按钮 |
| SH-014 | 菜单 Help › "About Bruno"（About 对话框，bruno-electron/src/app/about-bruno.js） | AppMenu；menu-template.js | 显示版本等信息窗口 | 缺失 | 仅状态栏显示版本号 |
| SH-015 | 菜单 Help › "Documentation" | AppMenu；menu-template.js | 外部浏览器打开文档 | 缺失 |  |
| SH-016 | 标题栏 Home 按钮 | AppTitleBar/index.js | 打开 Workspace Overview 标签页 | 已有 | chrome.rs `Icon::Home`→`Page::Overview`（打开的是当前 collection 概览）；B14：Home 按钮（tooltip "Home"）打开当前工作区的 Overview 标签（统计、Quick Actions、集合卡片） |
| SH-017 | 标题栏 Workspace 名称下拉触发器（名称 + ▾，无名称时 "Untitled Workspace" 斜体） | AppTitleBar/index.js | 打开工作区菜单 | 已有 | chrome.rs 固定文本 "My Workspace" + ▾；B14：标题栏显示当前工作区名 + ▾，无名称时斜体灰色 "Untitled Workspace"；悬停显示路径 |
| SH-018 | 工作区菜单：workspace 列表项（排序、当前项 ✓、点击切换并 toast "Switched to …"） | AppTitleBar/index.js | 切换工作区 | 部分 | Rust 下拉仍列出历史 collection；B14：列出默认工作区、置顶的、其余（按 Bruno sortWorkspaces 排序），当前项 ✓，点击切换并 toast "Switched to …"；切换时停放整组已打开集合（含草稿），换入另一工作区的集合与全局环境；B14b 返修：名称按 localeCompare 近似排序（ICU 根排序：空白、标点、数字、字母；同字母时先比重音、再小写在前）R3 复核：名称排序为 localeCompare 的近似（不是完整的 ICU 排序） |
| SH-019 | 工作区菜单：Pin / Unpin workspace 图标按钮 | AppTitleBar/index.js | 置顶工作区并保存偏好 | 部分 | B14：非默认工作区行右侧 "Pin"/"Unpin" 文字按钮（tooltip "Pin workspace"/"Unpin workspace"，JS 为图钉图标），按 toggleWorkspacePin 写入偏好 workspaces.pinnedWorkspaces/pinnedOrder/unpinnedOrder。R3 复核：文字按钮 "Pin"/"Unpin"（JS 为图钉图标） |
| SH-020 | 工作区菜单："Create workspace" | AppTitleBar/index.js | 打开 CreateWorkspace 弹窗 | 已有 | B14："Create workspace" 打开 Create Workspace 弹窗 |
| SH-021 | 工作区菜单："Open workspace" | AppTitleBar/index.js | 选择 workspace.yml 打开，toast 成功/失败 | 已有 | workspace.rs 仅被动读取 workspace.yml；B14："Open workspace" 选文件夹（标题 "Open Workspace"），workspace.yml 有效则加入列表并切换，toast "Workspace opened successfully"，失败 toast 错误原文（如 "Invalid workspace: workspace.yml not found"）；B14b 返修：workspace.yml 只改动有变化的集合（打开的追加到末尾、移除的删去其全部条目、侧栏重排时按 JS reorder），别处加入的条目（如 git pull）保留；Windows 上 canonicalize 后去掉 \\?\ 前缀，从不写入 //?/ 路径；name/type 只从 info 读，非文本或假值名称无效（同 JS） |
| SH-022 | 工作区菜单："Import workspace" | AppTitleBar/index.js | 打开 ImportWorkspace 弹窗 | 已有 | B15：工作区菜单 Open workspace 下方 "Import workspace"，打开 Import Workspace 弹窗（app/workspace_files.rs） |
| SH-023 | 工作区菜单："Manage workspaces" | AppTitleBar/index.js | 打开 ManageWorkspace 页面 | 已有 | B14："Manage workspaces" 打开 Manage Workspace 页 |
| SH-024 | 标题栏中部 Bruno logo + "Bruno" | AppTitleBar/index.js | 品牌展示 | 已有 | chrome.rs `toolbar()` logo 纹理 + 文本 |
| SH-025 | 标题栏 Toggle sidebar 按钮（"Show sidebar"/"Hide sidebar"） | AppTitleBar/index.js | 折叠/展开侧栏并持久化 | 部分 | chrome.rs `LayoutSidebar`；未持久化。R3 复核：按钮提示为 "Toggle sidebar"（JS 为 "Show sidebar"/"Hide sidebar"），折叠状态不持久化（JS 存 localStorage） |
| SH-026 | 标题栏 Toggle devtools 按钮（"Show devtools"/"Hide devtools"） | AppTitleBar/index.js | 打开/关闭底部 Devtools 控制台 | 已有 | B11：标题栏布局按钮旁的底栏图标，提示 "Show devtools" / "Hide devtools"，开合底部 Devtools 面板（app/tools.rs） |
| SH-027 | 标题栏 ResponseLayoutToggle（响应面板左右/上下切换） | ResponsePane/ResponseLayoutToggle | 切换请求/响应布局方向 | 部分 | chrome.rs 两个按钮 "Side by side"/"Stack request and response"（JS 为单个切换按钮）R3 复核：两个按钮（JS 为单个切换按钮） |
| SH-028 | macOS Rosetta 警告横幅（× 关闭） | pages/Bruno/index.js | x64 版在 Apple Silicon 运行时警告 | 缺失 | 原生构建基本不适用 |
| SH-029 | 全局错误边界页 "Oops! Something went wrong"（返回应用按钮、Stack Trace、Inspect tab） | pages/ErrorBoundary；TabPanelErrorBoundary | 渲染异常兜底 | 缺失 | Rust 以底部错误条显示 Result 错误；panic 无兜底 UI |
| SH-030 | 关闭应用未保存确认 "Unsaved changes"（"Hold on.." 列出未保存项可点击跳转、Don't save / Cancel / "Save and Close"） | providers/App/ConfirmAppClose/SaveRequestsModal | 退出前保存/丢弃 | 部分 | app.rs "Discard unsaved changes?"（Keep editing / Discard），无列表、无"保存并关闭"；B14：检查所有已打开集合的未保存改动 |
| SH-031 | 状态栏 Preferences 齿轮按钮（tooltip "Preferences"） | StatusBar/index.js | 打开 Preferences 标签页 | 已有 | B9：状态栏齿轮 tooltip "Preferences"，打开偏好设置 |
| SH-032 | 状态栏主题下拉（调色板图标 "Change Theme"）：Appearance 模式 Light / Dark / System | StatusBar/ThemeDropdown | 切换明暗模式 | 已有 | B9：状态栏调色板按钮 "Change Theme"：Appearance Light / Dark / System |
| SH-033 | 主题下拉：Light 主题列表 / Dark 主题列表（键盘 Esc/Enter/Tab 导航） | StatusBar/ThemeDropdown | 选择具体主题变体 | 部分 | B9：按模式列出 Light/Dark 主题（System 两列 + Active 标记）；无 Esc/Enter/Tab 键盘导航 |
| SH-034 | 状态栏 Notifications 铃铛（未读数徽标，"Check all Notifications"） | Notifications/index.js | 打开通知弹窗 | 缺失 | cloud（通知来自远端服务） |
| SH-035 | 状态栏 GitHub Repository 按钮 | StatusBar/index.js | 外部打开 GitHub 仓库 | 缺失 |  |
| SH-036 | 状态栏 "Search" 按钮（Global Search） | StatusBar/index.js | 打开 GlobalSearchModal | 部分 | chrome.rs footer "Search" 只聚焦侧栏过滤框 |
| SH-037 | 状态栏 "Cookies" 按钮 | StatusBar/index.js | 打开 Cookies 管理弹窗 | 已有 | B11：状态栏 "Cookies"（提示 "Open Cookies"）打开 Cookies 管理弹窗 |
| SH-038 | 状态栏 "Dev Tools" 按钮（错误数徽标） | StatusBar/index.js | 打开控制台面板 | 已有 | B11：状态栏 "Dev Tools"；有 console.error 行时旁边显示错误数，提示 "Open Dev Tools (n errors)" |
| SH-039 | 状态栏版本号 "v{version}" | StatusBar/index.js | 显示版本 | 已有 | chrome.rs footer `CARGO_PKG_VERSION` |
| SH-040 | 侧栏宽度拖拽手柄 | Sidebar/index.js | 拖动调整宽度 | 已有 | app.rs `SidePanel::left("files").resizable` 208–380 |
| SH-041 | 侧栏拖拽到阈值以下自动折叠/拖回展开；点击手柄展开 | Sidebar/index.js | COLLAPSE_THRESHOLD=150 | 缺失 |  |
| SH-042 | 折叠侧栏手柄 tooltip "Show sidebar" / "Drag to resize" + 快捷键显示 | Sidebar/index.js | 提示 | 缺失 |  |
| SH-043 | 侧栏宽度/折叠状态持久化 | Sidebar/index.js；localStorage | 重启后保持 | 缺失 | hide_sidebar 不持久化 |
| SH-044 | 侧栏分区手风琴（Collections / API Specs / Mock Servers 折叠展开、下方分区固定到底部） | Sidebar/SidebarContent.js；SidebarSection | 多分区展开/收起 | 部分 | sidebar.rs 只有 Collections 头部，不可折叠；B17：Mock Servers 分区固定在侧栏底部（可折叠、可拖动高度），API Specs 分区缺失 |
| SH-045 | Collections 分区标题（盒子图标 + "Collections"） | Sidebar/Sections/CollectionsSection | 分区头 | 已有 | sidebar.rs `draw()` |
| SH-046 | 分区头 "Search requests" 按钮 | CollectionsSection | 切换侧栏搜索框 | 已有 | sidebar.rs `Icon::Search` |
| SH-047 | 分区头 "New collection" (+) 按钮 | CollectionsSection | 显示行内创建 collection | 已有 | Rust 的 + 为 "New request"；B15：分区头 + 改为 "New collection"（同 JS），显示行内创建框；原 Rust 独有的 + New request 去掉（新建请求仍有 Cmd/Ctrl+N 与开始页） |
| SH-048 | 分区头 "Open or Import collection" 按钮（tooltip 含快捷键） | CollectionsSection | 打开 OpenCollectionModal（上次页面） | 部分 | sidebar.rs `FolderPlus` → rfd 选目录；B12：分区 ⋯ 菜单与空态加 "Import collection…" |
| SH-049 | 分区头 "More actions" ⋮ 菜单 | CollectionsSection | 弹出下列菜单项 | 部分 | B14：sidebar.rs ⋮ "More actions"：Sort A-Z/Sort Z-A/Clear sort、Close all、Save all，另有 Open collection…/Import collection…/Refresh（Rust 独有）；无 Open in Terminal、Git (workspace)；B14：顺序同 JS：Sort、Close all、Open in Terminal、Save all、Git (workspace)（非默认工作区才有），其后为 Rust 独有的 Open collection…/Import collection…/Refresh。R3 复核：菜单另有 JS 没有的 Open collection… / Import collection… / Refresh |
| SH-050 | More actions › "Sort A-Z" / "Sort Z-A" / "Clear sort"（循环切换） | CollectionsSection | collection 排序 | 部分 | B14：More actions 循环 Sort A-Z → Sort Z-A → Clear sort，菜单项带 JS 同款图标（A-Z / Z-A / 上下箭头，Rust 自绘）；按名称排序，不区分大小写和常见拉丁重音（é 同 e，近似 Intl.Collator sensitivity base；不做完整 Unicode 分解），数字按值（同 numeric）；同 JS 只在本次运行中保留。R3 复核：排序只近似 Intl.Collator（常见拉丁重音之外不做 Unicode 分解） |
| SH-051 | More actions › "Close all" | CollectionsSection | 关闭全部 collection（走 RemoveCollections 流程） | 已有 | B14：More actions › Close all 对侧栏全部集合走 Remove Collections 流程（无改动时 "Remove Collections"/"Remove All"，有改动时 "Hold on.." 草稿确认） |
| SH-052 | More actions › "Open in Terminal"（快捷键） | CollectionsSection | 打开 Devtools 终端于工作区目录 | 已有 | 无内置终端；B14：打开系统终端，工作目录为当前工作区文件夹（JS 为内置 Devtools 终端，见 D19、RS-151）；菜单项显示 openTerminal 快捷键 |
| SH-053 | More actions › "Save all"（无草稿时禁用，Alt+Shift+S） | CollectionsSection | 保存工作区全部草稿 | 部分 | B14：More actions › Save all（Alt+Shift+S），保存所有已打开集合里有文件的请求标签并重新扫描；无请求草稿时禁用；文件夹/集合设置、环境、.env 的改动不在内（JS 一起保存） |
| SH-054 | More actions › "Git (workspace)" | CollectionsSection | 打开工作区 Git 面板 | 已有 | app/chrome.rs `git_scope()` 在 Git 页提供 "Workspace" 标签，不在此菜单；B14：More actions › "Git (workspace)"（非默认工作区）打开 Git 页并切到工作区文件夹的仓库 |
| SH-055 | 侧栏搜索框 placeholder "Search requests..."（自动聚焦） | Sidebar/Collections/CollectionSearch | 按名称过滤树 | 已有 | sidebar.rs TextEdit hint "Search requests" |
| SH-056 | 搜索框清除 × 按钮 | CollectionSearch | 清空文本（不关闭） | 部分 | sidebar.rs × 关闭整个搜索；Esc 亦关闭 |
| SH-057 | 搜索索引中旋转图标 | CollectionSearch | 后台建索引提示 | 缺失 | Rust 同步扫描，可不需要 |
| SH-058 | 搜索匹配数 "1 match"/"N matches" | CollectionSearch | 显示匹配数 | 缺失 |  |
| SH-059 | 搜索命中文字高亮 | Collections/highlightSearchMatch.js | 高亮匹配片段 | 缺失 |  |
| SH-060 | 搜索时保留层级、可单独折叠命中的 collection | Collections/index.js | 搜索结果树 | 部分 | sidebar.rs 过滤后平铺（depth=0）；B14：一个搜索框过滤全部集合，没有命中的集合整块隐藏，命中的集合可用 chevron 单独折叠，改搜索词后恢复展开（同 JS）；集合名称命中时也显示该集合行（同 doesCollectionHaveItemsMatchingSearchText） |
| SH-061 | 空状态 "No collections found." + "Create" / "Open" 链接 | Collections/CreateOrOpenCollection | 创建或打开 collection | 已有 | sidebar.rs 无 collection 时仅 "Open collection" 按钮；B15：空状态 "No collections found." + "Create"（行内创建）/"Open"（Open collection 弹窗 Choose folder 页）"Collection." |
| SH-062 | 行内创建 collection：名称框（默认 "Untitled Collection"，Enter 确认/Escape 取消）、"Advanced options"、"Create"、"Cancel" | Collections/InlineCollectionCreator | 在默认位置新建 collection | 已有 | B15：app/create_collection.rs + sidebar.rs inline_creator：默认名 "Untitled Collection"（被占用时按 findUniqueFolderName 编号 " - 1"），打开时全选；Enter/✓ 创建、Escape/✕ 取消、点击别处时有名字则创建、空名则关闭；名字须是合法文件名（validateNameError 提示）；无默认位置时提示 "Please set a default location in Preferences > General"；⚙ "Advanced options" 带名字打开 Create Collection 弹窗；格式 yml |
| SH-063 | 空 collection/空文件夹 "+ Add request" 下拉：HTTP / GraphQL / gRPC / WebSocket | SidebarRow/EmptyCtaRow；utils/collections/emptyStateRequest.js | 快速新建对应类型请求 | 缺失 |  |
| SH-064 | Collection 行 chevron 展开/折叠 | Collection/CollectionRow | 切换折叠 | 已有 | B14：sidebar.rs 集合行左侧 chevron 只切换折叠（搜索中切换该集合的搜索折叠），每个集合各自记住；同 JS createCollection，新打开的集合连同文件夹先全部收起，用户打开的集合（及恢复会话时上次的当前集合）展开集合行，文件夹保持收起；行多时只排版可见的行 |
| SH-065 | Collection 行单击：展开并打开 Collection Settings 标签（必要时挂载、写默认 jsSandboxMode=safe） | CollectionRow | 打开设置 | 已有 | B14：单击集合行（chevron 以外）展开并切到该集合、打开其设置页（Overview）；Rust 无 jsSandboxMode 设置，脚本默认即安全模式，无需写入 |
| SH-066 | Collection 行双击：预览标签转为固定标签 | CollectionRow | makeTabPermanent | 缺失 | 无预览标签概念 |
| SH-067 | Collection 行右键 / "…" 按钮弹出上下文菜单 | CollectionRow | 打开菜单 | 已有 | B1：sidebar.rs 右键与悬停 … 菜单 |
| SH-068 | Collection 行名称 tooltip、加载中 spinner | CollectionRow | 状态提示 | 部分 | Rust hover 显示根路径；扫描时全屏 spinner |
| SH-069 | Collection/文件夹 InvalidFilesBadge（无效文件数徽标） | Collection/InvalidFilesBadge | 提示解析失败文件 | 缺失 | workspace.rs 解析失败静默回退 |
| SH-070 | Collection 菜单 "New Request"（快捷键 Cmd+N） | CollectionRow | 打开 NewRequest 弹窗 | 部分 | B1：New Request 弹窗（app/items.rs），类型 HTTP / GraphQL；B13：加 From cURL；gRPC、WebSocket 仍缺 |
| SH-071 | Collection 菜单 "New Folder" | CollectionRow | 打开 NewFolder 弹窗 | 已有 | B1：fsops::create_folder |
| SH-072 | Collection 菜单 "New App" | CollectionRow | 打开 NewApp 弹窗 | 缺失 | App 功能整体缺失（见 SH-196） |
| SH-073 | Collection 菜单 "Run" | CollectionRow | 打开 Collection Runner 标签 | 已有 | B1：侧栏菜单 Run 打开 runner |
| SH-074 | Collection 菜单 "Clone"（Cmd+D） | CollectionRow | 打开 CloneCollection 弹窗 | 缺失 |  |
| SH-075 | Collection 菜单 "OpenAPI" | CollectionRow | 打开 OpenAPI Sync 标签 | 已有 | B18：集合右键/⋯ 菜单 "Run" 与 "Git" 之间（同 JS 顺序）"OpenAPI"，打开该集合唯一的 OpenAPI 标签 |
| SH-076 | Collection 菜单 "Git" | CollectionRow | 打开 Git 面板标签 | 已有 | B1：侧栏菜单 Git |
| SH-077 | Collection 菜单 "Paste"（有复制项时出现，Cmd+V） | CollectionRow | 粘贴到 collection 根 | 已有 | B1：内部剪贴板粘贴 |
| SH-078 | Collection 菜单 "Rename"（Cmd+R） | CollectionRow | 打开 RenameCollection 弹窗 | 已有 | B1：fsops::rename_collection |
| SH-079 | Collection 菜单 "Share" | CollectionRow | 打开 ShareCollection 弹窗 | 已有 | B12：sidebar.rs Command::Share |
| SH-080 | Collection 菜单 "Generate Docs" | CollectionRow | 打开 GenerateDocumentation 弹窗 | 已有 | B12：sidebar.rs Command::GenerateDocs |
| SH-081 | Collection 菜单 "Collapse" | CollectionRow | 折叠整个 collection 所有层级 | 已有 | B1：Collapse 折叠全部层级 |
| SH-082 | Collection 菜单 "Reveal in Finder" / "Reveal in File Explorer" / "Reveal in File Manager" | CollectionRow；utils/common/platform.js | 系统文件管理器中显示 | 已有 | B1：fsops::reveal，按系统显示 Finder / File Explorer / File Manager |
| SH-083 | Collection 菜单 "Create Mock server"（功能开关） | CollectionRow | 打开 CreateMockServerModal | 已有 | B17：集合菜单 "Create Mock server"（Reveal 之后、Settings 之前），打开 Create Mock Server 并选中该集合（同 defaultCollectionUid）；JS 的功能开关恒为开 |
| SH-084 | Collection 菜单 "Settings" | CollectionRow | 打开 Collection Settings 标签 | 已有 | B1：菜单 Settings 打开集合设置页 |
| SH-085 | Collection 菜单 "Open in Terminal"（Cmd+T） | CollectionRow | Devtools 终端切到 collection 目录 | 已有 | B14：集合菜单 "Open in Terminal"（显示 Cmd/Ctrl+T）在集合目录打开系统终端（D19） |
| SH-086 | Collection 菜单 "Move into Workspace" | CollectionRow | 打开 MoveToWorkspace 弹窗 | 已有 | B15：集合在工作区文件夹外时，集合菜单 Open in Terminal 下方 "Move into Workspace"（wsops::is_external，只比较路径文本，每帧无文件操作）；集合就是工作区文件夹本身或包含它时不显示（JS 会显示并在移动时报错）（集合就是工作区文件夹或包含它时不显示此菜单，按 D23） |
| SH-087 | Collection 菜单 "Remove" | CollectionRow | 打开 RemoveCollections 弹窗（关闭 collection） | 部分 | B14：集合菜单最后一项 "Remove"：无改动时 "Remove Collection"（名称与路径卡片、"It will still be available…"、Cancel/Remove），有改动时 "Hold on.."（Saved Requests 列表最多 5 条、Other Changes、Transient Requests 各自 Save、"Discard All and Remove"、Cancel、"Save and Remove"）；toast 同 JS。"Save and Remove" 同 JS 一起写入请求、有文件的 WebSocket/gRPC 请求、文件夹设置、集合设置、环境和 .env 草稿；关闭当前集合时同 JS 转到下方第一个有标签的集合，否则上方最近一个，都没有时回到开始页（工作区概览在 B14b）。差异：没有文件的新 WebSocket/gRPC 请求和 .env 管理器里的草稿无法在此保存，按钮禁用并悬停提示先在各自页面保存 |
| SH-088 | 文件夹行 chevron 展开/折叠 | CollectionItem/CollectionItemRow | 切换折叠 | 已有 | sidebar.rs `tree_row` 目录行点击切换 |
| SH-089 | 文件夹行单击：展开并打开 Folder Settings 标签 | CollectionItemRow | 打开文件夹设置 | 部分 | 单击仅折叠；无文件夹设置页 |
| SH-090 | 请求行单击打开（预览标签） | CollectionItemRow | 在标签中打开请求/WS/gRPC | 已有 | sidebar.rs `Action::Open` → app.rs `open()`（无预览态） |
| SH-091 | 请求/文件夹行双击：转为固定标签 | CollectionItemRow | makeTabPermanent | 缺失 |  |
| SH-092 | 请求行方法徽标 / 类型图标（GET/POST…/GraphQL/WS/gRPC/App） | CollectionItem/CollectionItemIcon；RequestMethod | 显示类型 | 已有 | sidebar.rs `tree_row` 方法文本着色（DEL/OPT 缩写） |
| SH-093 | 行缩进引导线 / 当前打开项高亮 / hover 高亮 | CollectionItemRow | 视觉状态 | 已有 | sidebar.rs `tree_row` |
| SH-094 | 请求行 examples 展开 chevron 及 Example 子行 | CollectionItemRow；ExampleItem | 展开响应示例 | 已有 | B16：src/sidebar.rs。有示例的 HTTP 请求行显示 chevron（默认收起，搜索时不显示 chevron 但列出命中请求的示例，同 flattenSidebarTree），示例子行缩进一级、ExampleIcon + 名称，当前示例标签高亮；示例名在扫描时由 bruno_files::example_names 读取；多选拖动不适用（Rust 无多选） |
| SH-095 | 请求/文件夹行右键或 "…" 菜单 | CollectionItemRow | 打开上下文菜单 | 已有 | B1：sidebar.rs item_menu |
| SH-096 | 文件夹菜单 "New Request" / "New Folder" / "New App" | CollectionItemRow | 在该文件夹下新建 | 部分 | B1：文件夹内 New Request / New Folder；New App 缺失（App 功能整体待定） |
| SH-097 | 文件夹菜单 "Run" | CollectionItemRow | 打开 RunCollectionItem 弹窗 | 部分 | B1：Runner::for_folder 预选该文件夹请求；JS 的 RunCollectionItem 弹窗选项待 B6 |
| SH-098 | 菜单 "Clone"（Cmd+D，一键克隆为 "xxx copy"） | CollectionItemRow | 克隆请求/文件夹 | 已有 | B1：一键克隆为 "X copy"，重名自动加序号 |
| SH-099 | 菜单 "Copy"（Cmd+C，toast "… copied"） | CollectionItemRow | 复制到剪贴板（内部） | 已有 | B1：复制并写入系统剪贴板 |
| SH-100 | 文件夹菜单 "Paste"（Cmd+V） | CollectionItemRow | 粘贴到文件夹 | 已有 | B1：粘贴到文件夹，重名加序号 |
| SH-101 | 菜单 "Rename"（Cmd+R） | CollectionItemRow | 打开 RenameCollectionItem 弹窗 | 已有 | B1：Rename 弹窗，文件名可单独编辑 |
| SH-102 | 请求菜单 "Run"（WS/gRPC 等非 HTTP 请求） | CollectionItemRow | 运行单个请求 | 缺失 |  |
| SH-103 | 请求菜单 "Generate Code"（URL 为空时 toast "URL is required"） | CollectionItemRow | 打开 GenerateCode 弹窗 | 已有 | B11：HTTP/GraphQL 请求行的右键与 "…" 菜单 "Generate Code"（Rename 之后，WS/gRPC 不显示）；URL 为空时 toast "URL is required"；已打开的请求用标签里的草稿，否则读文件 |
| SH-104 | 请求菜单 "Create Example" | CollectionItemRow | 打开 "Create Response Example" 弹窗 | 已有 | B16：仅 HTTP 请求（GQL/WS/gRPC 无），打开 "Create Response Example" 弹窗 |
| SH-105 | 菜单 "Reveal in Finder/File Explorer/File Manager" | CollectionItemRow | 系统中显示文件 | 已有 | B1：fsops::reveal |
| SH-106 | 文件夹菜单 "Ignore" | CollectionItemRow | 打开 "Ignore Folder" 确认 | 缺失 |  |
| SH-107 | 菜单 "Info" | CollectionItemRow | 打开 Info 弹窗 | 已有 | B1：Info 弹窗 |
| SH-108 | 文件夹菜单 "Settings" | CollectionItemRow | 打开 Folder Settings 标签 | 缺失 |  |
| SH-109 | 文件夹菜单 "Open in Terminal" | CollectionItemRow | 终端切到文件夹目录 | 已有 | B14：文件夹菜单 "Open in Terminal" 在该文件夹打开系统终端（D19） |
| SH-110 | 菜单 "Delete" | CollectionItemRow | 打开 DeleteCollectionItems 确认 | 已有 | B1：删除后同级重新排序 |
| SH-111 | Example 行单击打开 / 菜单 "Rename" / "Clone" / "Generate Code" / "Delete"（含 "Rename Example" 弹窗、DeleteResponseExampleModal） | CollectionItem/ExampleItem | 管理响应示例 | 已有 | B16：单击打开示例标签；⋯/右键菜单 Rename、Clone、Generate Code、分隔线、Delete（红色）；"Rename Example" 弹窗（"Enter example name..."，空名禁用 Rename，toast "Example renamed to "{name}""）、"Delete Example" 确认（删除后关闭其标签，后续示例标签序号前移）；Clone 用 nextCopyName 放到末尾并打开；双击转正不适用（Rust 无预览标签） |
| SH-112 | Git 远程"幽灵"collection 行（未克隆，点击克隆；菜单 "Clone from Git" / "Copy Git URL" / "Remove Git Remote"） | Collections/GitRemoteCollectionRow | 工作区声明但本地缺失的 collection | 已有 | B14：工作区里带 remote 但本地没有的集合显示为 ghost 行（Git 图标 + 名称，tooltip "{name} — click to clone from {remote}"），单击打开 Clone 弹窗并填好 URL；⋯/右键菜单 "Clone from Git" / "Copy Git URL"（toast "Git URL copied"）/ "Remove Git Remote" |
| SH-113 | 多选：Cmd/Ctrl+单击切换、Shift+单击范围选择、点空白清除 | hooks/useSidebarSelectionClick | 侧栏多选 | 缺失 |  |
| SH-114 | 批量菜单（多选右键）："Remove Selected" / "Collapse Selected"·"Expand Selected" / "Delete" | Collections/BulkActionsDropdown；BulkActionsMenu | 批量操作 | 缺失 |  |
| SH-115 | 拖放：请求/文件夹拖到其他位置上下排序 | CollectionItemRow（react-dnd） | 改变 seq 并持久化 | 缺失 |  |
| SH-116 | 拖放：拖入文件夹/collection 内（移动文件） | CollectionItemRow；CollectionRow | 移动到目标目录 | 缺失 |  |
| SH-117 | 拖放：collection 之间拖动排序 | CollectionRow | 调整 collection 顺序 | 已有 | B14：拖动集合行放到另一集合行上，插到目标上方（同 moveCollection），拖动内容按集合路径识别，顺序写入偏好；排序开启时按排序显示；无拖动预览（见 SH-118） |
| SH-118 | 拖放：多选整体拖动、拖动预览、不可拖时禁止光标 | CollectionItemDragPreview；utils/dragBlockedCursor | 拖动反馈 | 缺失 |  |
| SH-119 | 键盘焦点：行可 Tab 聚焦，聚焦行上响应 Cmd+D/C/V/R/N | CollectionRow；CollectionItemRow | 行级快捷操作 | 缺失 |  |
| SH-120 | NewRequest 弹窗 "New Request"：Type 单选 HTTP / GraphQL / gRPC / WebSocket / From cURL | Sidebar/NewRequest | 选择请求类型 | 部分 | 集合 New Request 弹窗有 HTTP / GraphQL（B1）与 From cURL（B13）；WebSocket / gRPC 仍由 Menu 切换页面 |
| SH-121 | NewRequest：Request Name 输入、File Name（"Show/Hide Filesystem Name"、Help 提示） | Sidebar/NewRequest | 命名请求与文件 | 部分 | 保存时 rfd 另存为对话框决定文件名（app.rs `save()`） |
| SH-122 | NewRequest：方法下拉 + Request URL 输入 | Sidebar/NewRequest | 预填方法/URL | 缺失 | 标签页内可编辑，但弹窗无 |
| SH-123 | NewRequest：From cURL 文本框 + HTTP/GraphQL 类型下拉 | Sidebar/NewRequest | 从 cURL 导入 | 已有 | B13：New Request 弹窗 From cURL：`cURL Command` 文本框 + HTTP / GraphQL 下拉（自动识别可改），见 PR-005–007 |
| SH-124 | NewRequest：Advanced options、"Cancel" / "Create" | Sidebar/NewRequest | 提交 | 缺失 |  |
| SH-125 | NewFolder 弹窗 "New Folder"：Folder Name、文件系统名切换、Cancel/Create | Sidebar/NewFolder | 新建文件夹 | 已有 | B1：New Folder 弹窗 |
| SH-126 | NewApp 弹窗 "New App"：名称、Create | Sidebar/NewApp | 新建 App 项 | 缺失 |  |
| SH-127 | RenameCollectionItem 弹窗 "Rename Request/Folder"：名称、文件名切换、Rename | CollectionItem/RenameCollectionItem | 重命名（含关闭相关标签） | 已有 | B1：Rename 弹窗 |
| SH-128 | CloneCollectionItem 弹窗（"Enter Item name"） | CollectionItem/CloneCollectionItem | 指定名称克隆 | 已有 | B1：标签菜单 Clone Request 使用该弹窗 |
| SH-129 | DeleteCollectionItems 确认弹窗（"Delete"） | CollectionItem/DeleteCollectionItems | 删除请求/文件夹 | 已有 | B1：Delete 确认弹窗 |
| SH-130 | RunCollectionItem 弹窗 "Collection Runner"："Run" / "Recursive Run"、Delay between requests (ms) | CollectionItem/RunCollectionItem | 运行文件夹 | 缺失 | runner.rs 有 "Run selected (N)" 勾选运行 |
| SH-131 | IgnoreCollectionItem "Ignore Folder" 确认（Ignore） | CollectionItem/IgnoreCollectionItem | 将文件夹加入忽略 | 缺失 |  |
| SH-132 | CollectionItemInfo "Info" 弹窗（名称、文件系统名、路径等表格） | CollectionItem/CollectionItemInfo | 查看信息 | 缺失 |  |
| SH-133 | GenerateCode 弹窗：语言下拉、库按钮组、"Interpolate Variables" 勾选、代码视图、"Copy to clipboard" | CollectionItem/GenerateCodeItem | 生成代码片段 | 部分 | B11：src/codegen/dialog.rs。语言下拉与库按钮按 JS 分组（"Objective-C" 也拆成 "Objective" + "C"），"Interpolate Variables"、复制按钮（toast "Copied to clipboard!"）、"Invalid URL: …" 页；37 个 httpsnippet 3.0.10 client 全部用 Rust 重写，输出按 httpsnippet 源码推导，容器里没有 httpsnippet，未逐字比对；选择只在本次运行内记住；代码视图只读，着色为近似（JS 的 mode 未设） |
| SH-134 | "Create Response Example" 弹窗（名称、描述） | CollectionItemRow | 新建示例并打开编辑 | 已有 | B16：src/app/examples.rs。"Example Name*"（必填，空时 "Example name is required"）、"Description"、Cancel/"Create Example"；初始名 getInitialExampleName（example、example (1)…）；新建为空白 200 OK、text 正文，复制请求（含标签页未保存的改动）的方法/URL/参数/头/全部正文，创建后以编辑模式打开并 toast "Example "{name}" created successfully" |
| SH-135 | RenameCollection 弹窗 "Rename Collection" | Collection/RenameCollection | 重命名 collection | 已有 | B1：Rename Collection 弹窗 |
| SH-136 | CloneCollection 弹窗 "Clone Collection"：名称、位置、文件夹名、Create | Collection/CloneCollection | 复制 collection | 缺失 |  |
| SH-137 | RemoveCollections 弹窗 "Remove Collection(s)" + 草稿确认（"Save and Remove"、放弃、取消、临时请求需先处理提示） | Collection/RemoveCollections；ConfirmCollectionCloseDrafts | 关闭 collection | 缺失 |  |
| SH-138 | DeleteCollection 弹窗 "Delete Collection" | Collection/DeleteCollection | 删除 collection 目录 | 部分 | B15：Overview 卡片 ⋯ › Delete 打开 "Delete Collection"（TypeToConfirm，输入 delete）；JS 永久删除文件，Rust 把文件夹移到回收站（警告文字相应改为 "will be moved to the trash"，D22）；任一工作区（当前或已切走的）打开了该集合且有草稿时拒绝并说明是哪个工作区；先确认能移到回收站（同一磁盘、支持的系统）再关闭，成功后在所有打开它的工作区中关闭；之后移到回收站仍失败时在当前工作区重新打开；不删除包含主目录/工作区/默认工作区/工作区列表中任一工作区的文件夹；Windows 上菜单项禁用并显示提示。R3 复核：确认按钮没有 JS 的 "Deleting..." 进行中状态（Rust 在界面线程里同步移到回收站）；移到回收站而非永久删除、Windows 禁用按 D22 |
| SH-139 | MoveToWorkspace 弹窗 "Move into Workspace"（Destination 选择、草稿确认） | Collection/MoveToWorkspace | 移到其他工作区 | 已有 | B15：Move into Workspace 弹窗（名称/路径卡片、Destination = <工作区>/collections、重新载入提示、Move/Cancel）；有草稿时 "Hold on.." 列出 Saved Request(s)（最多 5 条）与 Transient Request(s)（逐个 Save），"Discard All and Move" / "Save and Move"·"Save All and Move"（有临时请求时禁用）；文件夹重命名到 collections/<名称>（重名为 "名称 - 1"），workspace.yml 换成新路径并去掉旧条目、Recents 跟随；JS 跨盘时复制再删除，Rust 拒绝跨盘移动并提示手动移动（D23）；改名用 renameat2(RENAME_NOREPLACE) / renamex_np(RENAME_EXCL)，目标被占用时换下一个编号，绝不覆盖；集合是符号链接时拒绝（与 JS lstat 一致）；已切走的工作区打开了该集合且有草稿时拒绝，成功后在那些工作区中关闭并显示为缺失（与 JS 一样不改写它们的 workspace.yml）；.git 是文件（worktree/submodule）时弹窗内警告；移动失败时在原处重新打开 |
| SH-140 | ShareCollection 弹窗 "Share Collection"：Bruno Collection (ZIP) / Single File (YAML) / Postman | ShareCollection | 导出分享 | 已有 | B12：transfer/ui.rs |
| SH-141 | ExportToPostman 弹窗 "Export to Postman"（"Preserve scripts"） | Collection/ExportCollection/ExportToPostman | 导出 Postman | 已有 | B12：transfer/ui.rs |
| SH-142 | GenerateDocumentation 弹窗：Environments To Include、Advanced（Requests to include、Include Git repo URL） | Collection/GenerateDocumentation | 生成 HTML 文档 | 缺失 |  |
| SH-143 | ChangeCollectionVersion 弹窗（Current Version / New Version "e.g. v1.0.0"） | Collection/ChangeCollectionVersion | 修改版本号 | 缺失 |  |
| SH-144 | CreateCollection 弹窗 "Create Collection"：Name、Location + "Browse"、Folder Name（可编辑）、格式 OpenCollection (YAML) / BRU Format (.bru) | Sidebar/CreateCollection | 新建 collection | 部分 | engine.rs 仅测试中创建目录；B15：collnew.rs + app/create_collection.rs：Name（全选聚焦，Enter 提交）、Location（点击或 Browse 选目录；默认工作区用偏好的默认位置，其他工作区用 <工作区>/collections）、Folder Name（有名字时显示，跟随名字 sanitize，✎/↺ 手动编辑）、Options › Show/Hide Advanced Options › File Format（OpenCollection (YAML) 默认 / BRU Format (.bru)）、Cancel/Create；校验文案同 Yup；写盘同 renderer:create-collection（空目录复用、非空编号、bruno.json 与 JSON.stringify 一致、opencollection.yml 按 yaml 包输出、DEFAULT_GITIGNORE），在当前工作区打开并记入 Recents，toast "Collection created!"。R3 复核：与 JS 不同处见忽略的 QA 测试 b15c_qa_tests.rs:197（同名文件存在时 JS 报错，Rust 改用 "名称 1"）与 :295（嵌套值 `---doc` / `...x` JS 写成普通标量，Rust 加引号） |
| SH-145 | ImportCollectionLocation 弹窗 "Import Collection"：位置、文件格式、"Preserve scripts"、导入设置（目录结构、Auth 放置、请求名来源、检查规格更新） | Sidebar/ImportCollectionLocation；ImportSettings/* | 导入后选位置 | 已有 | B12：transfer/ui.rs Location |
| SH-146 | BulkImportCollectionLocation 弹窗 "Bulk Import"（Collections/Environments 列表、Location、格式、OpenAPI 配置、Error Details） | Sidebar/BulkImportCollectionLocation | 批量导入 | 部分 | B15d：同 MS-059–068："Bulk Import" 弹窗（Collections 列表、Location、File Format、OpenAPI Import configuration、进度、Error Details）；Environments/Environment Assignment 在 JS 中无来源（见 MS-061）；WSDL 文件被跳过 |
| SH-147 | CloneGitRepository 弹窗（仓库 URL、Branch 下拉、SSH 回退面板、仓库内 collection 列表） | Sidebar/CloneGitRespository | 从 Git 克隆 | 部分 | B10：crates/git/src/ui/clone.rs（仓库 URL、位置、Branch 下拉、进度、集合列表）；B14：可多选并 "Select all"，Open 把所选集合全部加入侧栏；无 SSH 回退面板，见 07-git GT-119~139 |
| SH-148 | PostmanPackageReport "Install packages"（依赖包列表、复制安装命令、Developer Mode / Safe Mode） | Sidebar/PostmanPackageReport | 导入后依赖提示 | 缺失 | B12：包检测已移植（postman.rs package_report），无 UI |
| SH-149 | API Specs 分区："Add new API Spec" 菜单（"Create API Spec" / "Open API Spec"） | Sidebar/Sections/ApiSpecsSection | 管理 API 规格 | 缺失 | 与 API Spec 清单重叠 |
| SH-150 | API Spec 项菜单："Generate Collection" / "Create Mock Server" / "Clone" / "Rename" / Reveal / "Remove" / "Delete" | Sidebar/ApiSpecs/ApiSpecItem | 规格操作 | 缺失 | 与 API Spec 清单重叠 |
| SH-151 | Mock Servers 分区（"Create mock server"） | Sidebar/Sections/MockServersSection | 功能开关控制 | 已有 | B17：见 MS-249 |
| SH-152 | OpenCollectionModal 外壳：左侧菜单 "Open collection" 页面 Recents / Choose folder / Import file or URL / Sources: My computer / Git | OpenCollectionModal/sidebar/pages.js；ModalMenu | 多页打开/导入向导 | 部分 | Rust 直接调用 rfd 目录选择；B14：Open collection 弹窗：左侧 "Open collection"，Recents / Choose folder / Import file or URL，"Sources" 下 Git；记住上次页面，Esc/背景关闭；Import 与 Git 直接转到 Import 与 Clone 弹窗；无 My computer 页；B15：菜单加 "Sources" › "My computer"（含 Locations 子页，带返回）；Import 与 Git 仍转到各自弹窗 |
| SH-153 | Recents 页（最近添加/移除的 collection 列表，空状态） | sidebar/RecentsPage | 快速重开 | 已有 | 工作区下拉列出历史 collection；B14：Recents：用户打开或移除集合时记录（最多 50 条，新的在前，名称最长 256），列出名称、路径、"5m ago" 等相对时间，已打开的显示 "Opened"；搜索、勾选多选、"Open"/"Cancel"、双击打开；空状态 "No Recent collections here.." + "Choose folder"；文件夹已删除的行自动去掉；B14b 返修：再次记录时没有可用名称则保留原名；判断文件夹已删除时按 JS 向上找最近存在的文件夹（非空即删除），断开的链接、/media、/mnt、/Volumes 等未挂载的盘保留 |
| SH-154 | Choose folder 页："Drop Bruno collection folders here" 拖放区、"Choose folder" 按钮、发现列表 | sidebar/ChooseFolderPage；DropZone | 选择/拖入目录 | 部分 | 仅 rfd "Open Bruno collection" 目录对话框；无拖放；B15：foldersearch.rs 移植 find-in-folders/walk/folder-results：拖放区 "Drop Bruno collection folders here"、"Or choose folders"（多选）+ openCollection 快捷键、提示文字；后台线程广度优先搜索（跳过隐藏/依赖/构建目录，链接集合按目标打开，最多 50000 个文件夹），"Looking for collections in …" + Cancel；结果按 JS 规则直接打开、切换、转 Import 或列出（"Selected folder(s)"、"N collections found in ~/…"、搜索、Select all、逐行 Open、"Open N collections"、Cancel、← 返回），各种提示文字同 JS。R3 复核：忽略的 QA 测试 b15c_qa_tests.rs:684：yml 集合名为 `0b101` 这类值时，搜索结果按数字读成 "Untitled Collection"（JS 显示 "0b101"） |
| SH-155 | CollectionList：搜索 "Search collections"、清除、"Select all" 勾选、行勾选、"Open N collections"、单行打开 | components/CollectionList | 批量打开发现的 collection | 缺失 |  |
| SH-156 | Import 页：输入框 "Paste a URL or raw JSON/YAML" + Enter、"Drop anywhere to import"、文件选择 | sidebar/ImportPage | 从文件/URL 导入 | 已有 | B12：transfer/ui.rs ImportPage |
| SH-157 | My computer 页：本机 collection 发现、SearchLocationsBanner（"Find collections on this computer"、Dismiss） | sidebar/MyComputerPage | 扫描本机 | 部分 | B15：mycomputer.rs + app/open_pages.rs：扫描默认位置、Documents/bruno、所有已打开工作区与用户添加的目录（同 buildScanLocations，不含整机搜索），列出集合（"Modified …" 时间）、搜索、Open；横幅 "Showing collections from default and workspace folders" + "Manage locations" + Dismiss（关闭状态存偏好）；Rust 在后台线程扫描（JS 用 utilityProcess）；B15c：同 JS scan.js 不进入网络/FUSE/可移动挂载点、云同步文件夹（iCloud Drive、CloudStorage、Dropbox info.json、OneDrive 环境变量）、包缓存（go/pkg/mod、conda pkgs、scoop、site-packages、steamapps）与 32 层以下目录。缺：结果扫描完才一次显示（JS 边扫边出）、不隐藏仅云端占位文件的集合（macOS dataless、Windows 云端文件）、不读 Windows 注册表的同步根（如 Windows 上的 Google Drive） |
| SH-158 | Locations 子页："Search my whole computer" 开关、"Search locations" 列表、"What Bruno skips" 提示 | sidebar/LocationsPage | 配置扫描位置 | 部分 | B15：Locations 子页："Search locations" 列表（工作区合为 "All open workspace folders" 一行）、"What Bruno skips" 提示（SKIPS_TEXT 同 JS，跳过范围见 SH-157）、状态、"Add folder"、"Stop looking in …"，存 preferences.openCollection.searchFolders；"Search my whole computer" 开关未做（D25） |
| SH-159 | Git 页 "Clone from Git"（"From Git repo URL" 标签） | sidebar/GitPage | 克隆远程 collection | 缺失 |  |
| SH-160 | 弹窗页头 Back / Close、Note Dismiss、Busy 遮罩 | components/PageHeader；Note；BusyOverlay | 导航反馈 | 缺失 |  |
| SH-161 | 拖入文件夹遮罩 "Drop to open"，所选目录动作："Import it" / "Open as workspace" / "Add to search locations" | components/DropOverlay；ModalShell | 拖放处理 | 已有 | B15：Open collection 弹窗上拖入时显示 "Drop to open" 遮罩与 JS 说明文字；放下集合文件夹即打开，文件交给 Import，工作区文件夹给出 "… is a Bruno workspace, not a collection." + "Open workspace"，其他文件夹给出 "… isn’t a Bruno collection." 提示；无文件夹内集合搜索（JS 的 findCollectionsInFolders、"Add to search locations"、"Import it"），只在该弹窗内处理拖放；B15：拖入文件夹改走 Choose folder 搜索（同 openDroppedItems，附带的文件数写进提示）；提示的动作 "Import it" / "Open as workspace"（列表上方）或 "Open workspace" / "Add to search locations"（加入后显示 "Bruno now also searches …"） |
| SH-162 | StartPage 品牌区："Bruno" + 标语 + 三个价值点 | StartPage/index.js | 无标签时的起始页 | 已有 | app/collection.rs 无 collection 时 "My Workspace" 标题；B14：无集合时显示开始页：Bruno logo、"Bruno"、标语、三个价值点（文案同 JS） |
| SH-163 | StartPage Start › "New request" ▾（New HTTP / GraphQL / gRPC / WebSocket request） | StartPage/index.js | 新建临时请求 | 已有 | Rust "New request" 链接只建 HTTP；B14：JS 现为 "Or create new" 中的 New HTTP / GraphQL / gRPC / WebSocket request 按钮，Rust 同样四个（gRPC/WebSocket 打开 Rust 的对应页） |
| SH-164 | StartPage Start › "Workspace overview" | StartPage/index.js | 打开工作区概览 | 已有 | B14：Start › "Workspace overview" 打开工作区 Overview 标签 |
| SH-165 | StartPage Start › "Open or Import collection" ▾（"Open collection folder" / "Import collection"） | StartPage/index.js | 打开 OpenCollectionModal 对应页 | 已有 | Rust "Open collection…" 按钮；B12：工作区页加 "Import collection…" 按钮（非下拉）；B14：Start › "Open or Import collection" 下拉："Open collection folder" / "Import collection" |
| SH-166 | StartPage Start › "Clone a collection from Git" | StartPage/index.js | 打开克隆弹窗 | 已有 | B10：无集合的概览页和主菜单 "Clone a collection from Git" 打开 Clone Git Repository 弹窗 |
| SH-167 | StartPage "Or create new"：New workspace / New collection / New global environment / New API spec / New mock server | StartPage/index.js | 快捷创建 | 部分 | B14：有 New workspace、New global environment（打开 Environments 标签并弹创建框）与四个请求按钮；Rust 无新建集合、API spec、mock server；B15：加 "New collection"（行内创建）；仍无 New API spec、New mock server |
| SH-168 | StartPage Help：Documentation / "Ask the community on Discord" / "Suggest a feature or report an issue" | StartPage/index.js | 外部链接 | 已有 | B14：Help：Documentation / Ask the community on Discord / Suggest a feature or report an issue，用系统浏览器打开 JS 同样的链接 |
| SH-169 | WelcomeModal 首启向导（标题 "Welcome to Bruno"/"Set up Bruno"/"Ready to go!"、步骤圆点可点击） | WelcomeModal/index.js | 新用户引导 | 部分 | B15：app/welcome.rs：标题 "Welcome to Bruno"/"Set up Bruno"/"Ready to go!"、标语、4 个可点击步骤圆点；首次启动（preferences.onboarding.hasLaunchedBefore 为假且无已打开集合/工作区/Recents）写 hasSeenWelcomeModal: false 后显示；JS 还会给新用户导入示例集合，Rust 不导入；B15：新用户首次启动同 JS onboardUser 导入示例集合 "Sample API Collection"（assets/sample-collection.json 取自 bruno-electron/resources/data，已被占用时编号），写入 ~/Documents/bruno（不可用时为应用数据目录），在默认工作区打开；DISABLE_SAMPLE_COLLECTION_IMPORT=true 时跳过。R3 复核：忽略的 QA 测试 app/b15c_qa_tests.rs:184（没有 user-dirs.dirs 时示例集合放进应用配置目录，JS 放 ~/Documents/bruno）与 :191（示例导入失败时 Rust 仍显示欢迎弹窗，JS 只标记已启动） |
| SH-170 | WelcomeModal 步骤1：Filesystem only / Git-friendly / Privacy-focused / Fast and lightweight | WelcomeModal/WelcomeStep | 介绍 | 已有 | B15：四个要点标题与说明文字同 JS |
| SH-171 | WelcomeModal 步骤2 Appearance：Light / Dark / System | WelcomeModal/ThemeStep | 选主题 | 已有 | B15：Appearance 步骤复用偏好设置的 Light/Dark/System 按钮与主题卡片（prefs::theme_picker），立即生效并保存 |
| SH-172 | WelcomeModal 步骤3 Storage："Click to choose a folder..." / "Browse" | WelcomeModal/StorageStep | 默认存储位置 | 已有 | B15：Storage 步骤：路径框（空时 "Click to choose a folder..."）、"Browse"、提示文字；关闭时位置有变化才写入 general.defaultLocation |
| SH-173 | WelcomeModal 步骤4：Create Collection / Import Collection / Open existing collection / Get started with a request | WelcomeModal/GetStartedStep | 快速开始 | 已有 | B15：Import Collection（Open collection 弹窗 Import 页）、Open existing collection（Choose folder 页）、Get started with a request（新 HTTP 请求标签）；Create Collection 卡片显示但不可用（Rust 无新建集合，悬停说明）；B15：Create Collection 卡片可用，打开 Create Collection 弹窗 |
| SH-174 | WelcomeModal 底部按钮 "Skip" / "Back" / "Get Started"·"Next" / 完成 | WelcomeModal/index.js | 导航并保存 hasSeenWelcomeModal | 已有 | B15："Skip"、"Back"（第 2 步起）、"Get Started"（第 1 步）/"Next"、最后一步 "I'll explore on my own"；关闭即写 hasSeenWelcomeModal: true |
| SH-175 | Workspace Overview 标签：统计（Collections / Environments 数） | WorkspaceHome/WorkspaceOverview | 工作区概览 | 已有 | Rust Overview 为单 collection 信息卡（Location/Environments/Requests/Auth）；B14：工作区 Overview 标签：Collections（已打开 + 仅有 remote 的）与 Environments（全局环境）计数 |
| SH-176 | Workspace Overview Quick Actions："Create Collection" / "Open Collection" / "Import Collection" | WorkspaceOverview | 快捷操作 | 已有 | 仅无 collection 时 "Open collection…"；B12：加 "Import collection…"（无 Create Collection）；B14：Quick Actions："Open Collection"（Choose folder 页）、"Import Collection"（Import 弹窗）；无 Create Collection（Rust 无新建集合）；B15：Quick Actions 加 "Create Collection"（行内创建，创建框显示时禁用），顺序同 JS |
| SH-177 | Workspace Overview collection 列表（状态 "Failed to open"/"Not cloned"、空状态 "No collections yet"） | WorkspaceOverview/CollectionsList | 列出工作区 collection | 已有 | B14a：上次会话里文件夹已不存在的集合不再从偏好中删除，侧栏末尾显示为 "Failed to open" 行（单击重试，× 移除）；概览页本身在 B14b；B14：概览页集合卡片：名称、路径、"Git" 徽标与 remote 行（非默认工作区）、"Failed to open" / "Not cloned"；单击打开集合，未克隆 toast "Collection \"{name}\" needs to be cloned first"，丢失 toast "…does not exist on disk"；空状态 "No collections yet" 与说明；B14b 返修：概览缓存解析后的 workspace.yml（文件变化或应用写入后重读），remote 按规范化路径匹配 |
| SH-178 | Workspace collection 行菜单：Rename / Share / Copy Git URL / Connect to Git / Remove Git Remote / Remove / Delete | WorkspaceOverview/CollectionsList | 管理 collection | 已有 | B14：卡片 ⋯：Rename / Share / Reveal / Clone from Git / Copy Git URL / Connect to Git（或 Update Git Remote）/ Remove Git Remote / Remove，按卡片状态显示；无 Delete（无 TypeToConfirmDelete，见 MS-148）；B15：Open 集合卡片加 "Delete"（Delete Collection，移到回收站，见 SH-138） |
| SH-179 | ConnectGitRemote 弹窗（"https://github.com/owner/repo"）/ RemoveGitRemote 确认 | CollectionsList/ConnectGitRemote；RemoveGitRemote | 设置工作区内 git 远程 | 已有 | B14：Connect to Git / Update Git Remote 弹窗与 Remove Git Remote 确认，见 GT-148~150 |
| SH-180 | Workspace Docs 标签：Documentation 查看/编辑（铅笔）、放弃、"Save"、空状态 "Add documentation" | WorkspaceHome/WorkspaceDocs | 工作区文档 | 部分 | Rust 仅 collection 级 "Edit documentation"；B15：工作区 Overview 右侧（窄窗口在下方）"Documentation"：有内容时 Markdown 预览，铅笔 "Edit"（或双击预览）进入编辑，"✕" 放弃，"Save" 写入 workspace.yml 的 docs（其余内容按读到的写回，同 updateWorkspaceDocs），toast "Documentation saved successfully"/"Failed to save documentation"；空状态文字与 "+ Add Documentation"；切换工作区丢弃未保存的编辑（JS 重新挂载）；JS 编辑器的 Markdown 模式开关与滚动位置记忆未做。R3 复核：JS 编辑器的 Markdown 模式开关与滚动位置记忆未做 |
| SH-181 | Workspace Environments 标签（全局环境）：列表、Create / Import / Export、"Search environments..."、激活、行内重命名 Save/Cancel、Copy/Rename/Delete 弹窗、"Unsaved changes" 切换确认 | WorkspaceHome/WorkspaceEnvironments/* | 全局环境管理 | 部分 | 与环境清单重叠；Rust 只有 collection 环境 + dotenv；B14：工作区 "Environments" 标签复用 B4 的全局环境页（列表、创建、导入导出、激活、重命名/复制/删除、未保存提示），细项见 05-environments EV-142~150 |
| SH-182 | ManageWorkspace 页：返回按钮、"Manage Workspace" 标题、创建按钮、空状态 "No workspaces found" | ManageWorkspace/index.js | 工作区管理页 | 已有 | B14：Manage Workspace 页：返回、"Manage Workspace" 标题、"+ Create Workspace"、空状态 "No workspaces found" |
| SH-183 | ManageWorkspace 行："Default" 徽标、"Open" 按钮、Reveal 图标、⋯ 菜单（Open in Terminal / Rename / Remove） | ManageWorkspace/index.js | 工作区操作 | 已有 | B14：行：默认工作区锁形图标 + "Default"，"Open"（切换并 toast），非默认的 Reveal 按钮与 ⋯（Open in Terminal / Rename / Remove）；移除默认工作区 toast "Cannot remove the default workspace" |
| SH-184 | RenameWorkspace 弹窗 / "Remove Workspace" 弹窗 | ManageWorkspace/RenameWorkspace；DeleteWorkspace | 重命名/移除 | 已有 | B14：Rename Workspace（"Workspace Name"，空名 "name is required"、超 255 "must be 255 characters or less"，同名直接关闭）；Remove Workspace（名称、路径、"Are you sure you want to remove workspace …?"、"The workspace will still be available in the file system and can be re-opened later."，红色 Remove）；移除当前工作区时回到默认工作区，文件夹保留；B14b 返修：要移除的工作区（当前或已停放）有未保存的请求标签、Git 冲突编辑或全局环境/.env 草稿时，先弹 "Hold on.."（"… has unsaved changes. Removing it closes them without saving."，Cancel / 红色 Don't Save） |
| SH-185 | CreateWorkspace 弹窗 "Create Workspace"（名称、位置） | WorkspaceSidebar/CreateWorkspace | 新建工作区 | 已有 | B14：Create Workspace：说明文字、Name（自动生成 Folder Name，✎ 可手改、↺ 恢复）、Location（默认位置 + Browse）、校验文案同 JS，"Create Workspace"；同名文件夹已存在且非空时编号（"名 1"），非法字符替换为 "-"；toast "Workspace created!"，失败 "An error occurred while creating the workspace" + 原因 |
| SH-186 | ImportWorkspace 弹窗 "Import Workspace"（Workspace File） | WorkspaceSidebar/ImportWorkspace | 导入工作区 | 已有 | B15："Import Workspace" 弹窗：Workspace File 拖放区（"Drop workspace zip file here or choose a file"、"Supports exported Bruno workspace zip files"，可拖入窗口）、已选文件与 "Remove"、非 zip 提示 "Please select a valid zip file"、Extract Location（只读框点击/Browse 选择，帮助提示，空时 "location is required"）、Import/Cancel；导入先校验 workspace.yml 再写文件（JS 先解压再校验），去掉 .git，单一顶层文件夹时取其内容，名称冲突为 "名称 (1)"，经 _bruno_temp_ 临时文件夹改名，成功后加入列表并切换，toast "Workspace imported successfully!"（先校验后写文件，按 D23） |
| SH-187 | 标签栏 "New Transient Request" + 按钮：左键建默认类型；右键下拉 HTTP / GraphQL / gRPC / WebSocket | CreateTransientRequest | 新建临时请求 | 部分 | chrome.rs `strip()` + 仅新建 HTTP 无标题标签 |
| SH-188 | CreateUntitledRequest 下拉（HTTP / GraphQL / WebSocket / gRPC） | CreateUntitledRequest | 新建无标题请求 | 缺失 | JS 中未被引用（死代码），可不移植 |
| SH-189 | SaveTransientRequest 弹窗 "Save Request"/"Select Collection"：请求名、"Save to Collections" 列表、文件夹面包屑、"Search for folder" | SaveTransientRequest/index.js | 选择保存位置 | 部分 | app.rs `save()` 用 rfd 另存为，限制在当前 collection 内 |
| SH-190 | SaveTransientRequest：行内新建文件夹（"Untitled new folder"、Create folder / Cancel、文件系统名切换） | SaveTransientRequest/index.js | 保存时建目录 | 部分 | 系统保存对话框可建目录 |
| SH-191 | SaveTransientRequest：无 collection 时行内创建 collection（名称、"Select location"、格式 YAML/BRU）、空状态 "No Collections Yet" | SaveTransientRequest/index.js | 保存时建 collection | 缺失 |  |
| SH-192 | "Unsaved Transient Requests" 汇总弹窗（"Discard All"） | SaveTransientRequest/Container | 批量处理临时请求 | 缺失 |  |
| SH-193 | GlobalSearchModal（Cmd+K）："Global Search"、输入 "Search collections, requests, or documentation..."、清除 | GlobalSearchModal/index.js | 全局搜索 | 缺失 |  |
| SH-194 | GlobalSearchModal 结果：类型/方法标签、"Bruno Documentation" 结果、"No results found"、↑↓ 导航 / Enter 打开（未挂载时自动挂载）/ Esc 关闭、底部按键提示 | GlobalSearchModal/index.js；constants | 选择结果 | 缺失 |  |
| SH-195 | Notifications 弹窗 "Notifications"：All / Unread 标签、"Mark all as read"、清空全部、列表+详情（可调宽度）、"You are all caught up!"、"No notifications to show." | Notifications/NotificationsModal/* | 查看通知 | 缺失 | cloud |
| SH-196 | AppView "App mode - {name}" 工具条 + "Exit to editor"、Webview；EmptyAppState "No app yet"（"Add app code" / "Learn more"） | AppView/index.js；EmptyAppState | 自定义 HTML App 运行 | 缺失 | 需内嵌 webview，egui 难 |
| SH-197 | Toast 通知（react-hot-toast 成功/错误提示） | providers/Toaster | 操作反馈 | 已有 | B1：toast.rs，顶部，2 秒自动消失；原错误条保留 |
| SH-198 | ImportIssuesToast："Imported with issues"、"Include failed request data" 勾选、"Report on GitHub"、关闭 | Toast/ImportIssuesToast | 导入问题报告 | 部分 | B12：toast "Imported with issues"（条数 + 首条），无勾选/GitHub 报告 |
| SH-199 | Help 问号提示气泡（表单字段旁 ? 图标） | Help/index.js | 字段说明 | 部分 | Rust 使用 `on_hover_text` 提示，无问号图标 |
| SH-200 | BrunoSupport "Support" 弹窗（Documentation / Report Issues / Discord / GitHub / Twitter） | BrunoSupport/index.js | 支持链接 | 缺失 | JS 中未被引用（死代码） |
| SH-201 | GoldenEdition 弹窗（Buy / One Time Payment） | Sidebar/GoldenEdition | 付费推广 | 缺失 | cloud/付费，且未被引用，不移植 |
| SH-202 | 快捷键 Close Tab（Cmd/Ctrl+W） | providers/Hotkeys/keyMappings.js；RequestTab | 关闭当前标签 | 部分 | app.rs `shortcuts()`（仅 Requests 页）R3 复核：只在请求、Runner、示例页生效；集合/文件夹/环境设置等页在 Rust 不是标签，Cmd/Ctrl+W 不关闭它们（JS 关闭当前标签） |
| SH-203 | 快捷键 Close All Tabs（Cmd/Ctrl+Shift+W） | Hotkeys | 关闭全部标签 | 已有 | B1：Cmd/Ctrl+Shift+W |
| SH-204 | 快捷键 Save（Cmd/Ctrl+S） | Hotkeys；RequestTab | 保存当前 | 已有 | app.rs `shortcuts()`；各设置编辑器亦支持 |
| SH-205 | 快捷键 Save All Tabs（Cmd/Ctrl+Shift+S） | Hotkeys | 保存全部标签 | 已有 | B9：Save All Tabs 保存所有有文件的未保存请求标签 |
| SH-206 | 快捷键 Save All in Workspace（Alt+Shift+S） | Hotkeys | 保存工作区全部草稿 | 部分 | B14：默认 Alt+Shift+S（键位表 saveAllWorkspace）保存所有已打开集合里有文件的请求标签；其他草稿不在内，同 SH-053；B14：只保存当前工作区已打开的集合 |
| SH-207 | 快捷键 Reopen Last Closed Tab（Cmd/Ctrl+Shift+T） | Hotkeys | 重开关闭的标签 | 已有 | B1：Cmd/Ctrl+Shift+T，保留 50 条 |
| SH-208 | 快捷键 Switch to Tab 1–8（Cmd/Ctrl+1…8）/ Last Tab（Cmd/Ctrl+9） | Hotkeys | 按位置切换标签 | 已有 | B9：Cmd/Ctrl+1…8 / 9 按位置切换请求标签 |
| SH-209 | 快捷键 Previous / Next Tab（Shift+Cmd/Ctrl+[ / ]） | Hotkeys | 切换标签 | 已有 | B9：Shift+Cmd/Ctrl+[ / ] 循环切换 |
| SH-210 | 快捷键 Move Tab Left / Right（Cmd/Ctrl+[ / ]） | Hotkeys | 移动标签 | 已有 | B9：Cmd/Ctrl+[ / ] 左右移动当前标签 |
| SH-211 | 快捷键 Search Sidebar（Cmd/Ctrl+F） | Sidebar/index.js | 打开侧栏搜索 | 缺失 | 仅按钮 |
| SH-212 | 快捷键 Copy / Paste / Clone / Rename Item（Cmd/Ctrl+C / V / D / R，焦点在侧栏行时） | CollectionRow；CollectionItemRow | 侧栏项操作 | 已有 | B1：行获得焦点时 Cmd/Ctrl+C/V/D/R |
| SH-213 | 快捷键 Collapse Sidebar（Cmd/Ctrl+\） | Hotkeys | 折叠侧栏 | 已有 | B9：Cmd/Ctrl+\ 折叠/展开侧栏 |
| SH-214 | 快捷键 Send Request（Cmd/Ctrl+Enter） | RequestTabPanel | 发送请求 | 已有 | app.rs `shortcuts()`；空响应区占位提示亦列出 |
| SH-215 | 快捷键 Change Orientation（Cmd/Ctrl+J） | Hotkeys | 切换响应布局 | 已有 | B9：Cmd/Ctrl+J（B3）改由键位表驱动，方向写入 layout.responsePaneOrientation |
| SH-216 | 快捷键 Prettify（Alt+Shift+F） | RequestBodyMode 等 | 格式化正文 | 已有 | B15：HTTP 正文（JSON/XML，编辑器获焦时）、GraphQL、gRPC、WebSocket 均响应 Prettify 快捷键（见 RQ-077、PR-036、PR-124、PR-185） |
| SH-217 | 快捷键 Trigger Autocomplete（Alt+Space / Ctrl+Space） | Hotkeys | 编辑器补全 | 部分 | B7：codeedit 编辑器获焦时 Ctrl+Space / Alt+Space 弹出变量补全（仅精确组合键，不输入空格/macOS 不换行空格）；B7b：WebSocket/gRPC 的 URL、消息与脚本编辑器已接入，脚本编辑器无单词时列出 bru/req/res 全局（同 JS showRootHints）；参数 Bulk Edit 对话框仍为纯文本框（B7c）（同 RQ-150） |
| SH-218 | 快捷键 Import Collection（Cmd/Ctrl+O） | CollectionsSection；OpenCollectionModal | 打开导入页 | 已有 | B12：Cmd/Ctrl+O 打开 Import 页 |
| SH-219 | 快捷键 Open Collection Folder（Cmd/Ctrl+Shift+O） | CollectionsSection；OpenCollectionModal | 打开选目录页 | 已有 | B9：Cmd/Ctrl+Shift+O 打开集合目录（默认起始目录取 Default Location） |
| SH-220 | 快捷键 Edit Environment（Cmd/Ctrl+E） | Hotkeys | 打开环境设置 | 已有 | app.rs → Overview/Environments |
| SH-221 | 快捷键 New Request（Cmd/Ctrl+N） | RequestTab；CollectionRow | 打开 New Request 弹窗 | 部分 | app.rs 直接新建无标题标签 |
| SH-222 | 快捷键 Global Search（Cmd/Ctrl+K） | StatusBar | 打开全局搜索 | 缺失 |  |
| SH-223 | 快捷键 Zoom In / Zoom Out / Reset Zoom（Cmd/Ctrl+= / - / 0） | Hotkeys | 缩放 | 已有 | B9：键位表驱动的缩放，关闭 egui 自带键盘缩放，持久化 |
| SH-224 | 快捷键 Open in Terminal（Cmd/Ctrl+T） | Hotkeys | 打开终端 | 已有 | B14：Cmd/Ctrl+T（键位表 openTerminal）：侧栏聚焦文件夹时在该文件夹，聚焦请求时不动作，否则集合设置页→集合目录、文件夹设置页→文件夹、其他→工作区；打开系统终端（D19） |
| SH-225 | 快捷键 Open Preferences（Cmd/Ctrl+,） | Hotkeys | 打开偏好设置 | 已有 | B9：Cmd/Ctrl+, 打开偏好设置 |
| SH-226 | 快捷键 Close Bruno（Cmd+Q / Ctrl+Shift+Q） | Hotkeys | 退出应用 | 已有 | B9：Cmd+Q / Ctrl+Shift+Q 关闭窗口（有未保存改动时仍弹确认） |
| SH-227 | 快捷键显示文本（菜单项右侧 shortcut、tooltip 中快捷键，按 OS 显示 ⌘/Ctrl/Super） | hooks/useKeybindingDisplayText；keyMappings.js | 提示快捷键 | 部分 | B9：空状态占位按当前键位与 OS 显示（⌘/Ctrl/Super）；菜单项右侧快捷键文本仍为 egui 默认格式 |
| SH-228 | 快捷键可自定义（偏好设置 Keybindings，所有绑定从偏好读取） | Preferences/Keybindings；useKeybinding | 用户重映射 | 已有 | B9：Preferences > Keybindings 自定义，app 快捷键、各编辑器保存、侧栏 Clone/Rename 读取键位表 |

## Notes

- 架构差异（需用户决策）：JS 版是"多工作区 × 多 collection"同时挂载在侧栏的模型；Rust 版是"一次只打开一个 collection"。SH-018~023、SH-050/051/087、SH-112~117、SH-152~161、SH-175~186 是否实现，取决于是否把 Rust 改为多 collection/工作区模型。这是最大的一项决策。 B14a：已按 D16 改为多集合模型（D1 作废），工作区相关条目在 B14b。 B14：工作区模型已做（workspace.yml 按 JS 格式读写，默认工作区在 Rust 自己的配置目录，其余工作区记在偏好里；切换工作区整组换入集合与全局环境）；仍缺 Import/Export workspace、Move into Workspace、Workspace Docs、删除工作区文件夹、WelcomeModal、My computer 页。
- 预览标签（单击为临时标签、双击固定，SH-066/091）需要先在标签系统中引入 preview 状态，与标签清单联动。
- egui 难点：AppView/Webview（SH-196）需要嵌入浏览器内核，egui 不支持，建议放弃或用外部窗口；Devtools 控制台/终端（SH-026/038/052/085/224）需内置伪终端，工作量大；拖放排序与多选拖动（SH-115~118）可用 egui DnD API 实现但需自绘指示线；系统级拖入文件夹（SH-154/161）可用 `dropped_files` 实现。
- 无边框自定义标题栏（SH-001）在 egui 可通过 `with_decorations(false)` 自绘，但 macOS 红绿灯内嵌与窗口拖动需额外处理，建议保留原生装饰。
- 原生菜单栏（SH-004~015）：egui 无原生菜单，可用 `muda` crate 或在应用内菜单中实现；需决定。
- 主题（SH-032/033/171）：需引入暗色 Visuals 与主题变体体系，`theme.rs` 目前硬编码颜色常量（INK/RAIL/EDGE 等），改造面较广。
- cloud/付费：Notifications（SH-034/195）、GoldenEdition（SH-201）依赖远端；BrunoSupport/CreateUntitledRequest/GoldenEdition 在 JS 中未被引用，建议不移植。
- Rust 独有元素（JS 无对应）：侧栏 ⋮ "Refresh"、状态栏 "Git"/"Refresh"/"Network" 按钮、toolbar 菜单 "Requests/WebSocket/gRPC" 页面切换、Collection bar 的 "Script permissions"（Collection modules）开关。移植时需决定保留或对齐。
- 快捷键：JS 的 Cmd+O 为 Import、Cmd+Shift+O 为打开目录，Rust 的 Cmd+O 为打开目录，需统一键位（SH-218/219）。
