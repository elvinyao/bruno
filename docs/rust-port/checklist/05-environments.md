# 05 Environments 与变量 — JS → Rust 对照清单

JS 根目录：`packages/bruno-app/src`（下文省略）。Rust 根目录：`native/`。
“状态”只取 已有 / 部分 / 缺失。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| EV-001 | 集合标题栏 · 环境选择器触发按钮（未选） | components/Environments/EnvironmentSelector/index.js `DropdownTrigger` | 无任何激活环境时显示 "No Environment" + 下拉三角 | 已有 | src/app/environment.rs `select_environment` → `picker(... "No Environment")` |
| EV-002 | 环境选择器触发按钮 · 集合环境徽标 | EnvironmentSelector `EnvironmentBadge` (IconDatabase) | 显示集合环境图标+名称，名称≥7字符时 1s 悬停提示全名；背景按环境颜色着色 | 已有 | B4：environment.rs badge：数据库图标+名称，按环境颜色着色、背景 12% 透明；≥7 字符悬停全名 |
| EV-003 | 环境选择器触发按钮 · 全局环境徽标 | EnvironmentSelector `DropdownTrigger` (IconWorld) | 全局环境单独一段（地球图标），两者都选时中间分隔线、三角跟在全局段 | 已有 | B4：触发按钮分段，集合段数据库图标、全局段地球图标，两者都选时中间分隔线，三角在最后一段 |
| EV-004 | 环境选择器下拉 · Tab "Collection" | EnvironmentSelector `TABS` | 切换到集合环境列表，清空搜索 | 已有 | B4：下拉顶部 Collection/Global Tab，切换时清空搜索 |
| EV-005 | 环境选择器下拉 · Tab "Global" | EnvironmentSelector `TABS` | 切换到全局环境列表 | 已有 | B4：Global Tab 列出全局环境，选择后持久化到偏好（按工作区） |
| EV-006 | 环境选择器下拉 · 工作区模式标题 "Global Environments" | EnvironmentSelector (`isWorkspace`) | 工作区首页里只显示全局环境，标题替代 Tab | 已有 | B4：未打开集合（My Workspace）时标题 Global Environments 代替 Tab |
| EV-007 | 环境下拉 · 搜索框 "Search environments..." | EnvironmentListContent `SearchInput` | 按名称过滤（不区分大小写）；Esc 先清空再失焦；下拉打开时直接打字自动聚焦搜索框 | 已有 | B4：搜索框 Search environments...，Esc 清空并失焦、下拉不关闭（同 JS），打字自动聚焦 |
| EV-008 | 环境下拉 · "No Environment" 项 | EnvironmentListContent | 取消激活当前 Tab 的环境，toast "No Environments are active now" | 已有 | B4：No Environment + toast No Environments are active now |
| EV-009 | 环境下拉 · 环境项（ColorBadge+名称） | EnvironmentListContent | 点击激活，toast "Environment changed to X"，关闭下拉；当前项高亮；名称≥90字符悬停提示 | 已有 | B4：颜色圆点+彩色名称，toast Environment changed to X，选后关闭；≥90 字符悬停 |
| EV-010 | 环境下拉 · "No results found" | EnvironmentListContent | 搜索无匹配时显示 | 已有 | B4：No results found |
| EV-011 | 环境下拉 · "Configure" 按钮 | EnvironmentListContent `configure-env` | 打开 Environments 设置 Tab（集合）或 Global Environments Tab | 已有 | B4：Configure（设置图标）跳到 Environments 区；全局属 B4b |
| EV-012 | 环境下拉 · 空状态 "Ready to get started?" | EnvironmentListContent `empty-state` | 无环境时显示标题和说明文字（集合/全局两种文案） | 已有 | B4：Ready to get started? + 集合说明文案 |
| EV-013 | 环境下拉空状态 · "Create" 按钮 | EnvironmentListContent `create-env` | 打开 Create Environment 模态（集合）/ Create Global Environment（全局），创建后打开设置 Tab | 已有 | B4：Create → Create Environment 模态，创建后打开 Environments 区 |
| EV-014 | 环境下拉空状态 · "Import" 按钮 | EnvironmentListContent `empty-state-import-env-btn` | 打开导入模态，导入后打开设置 Tab | 已有 | B4：空状态 Create + Import，按当前 Tab 打开对应导入模态 |
| EV-015 | 环境下拉宽度 | EnvironmentSelector `calculateDropdownWidth` | 按最长环境名估算下拉宽度 | 已有 | B4：envmodel::dropdown_width，8px/字符，192–650 |
| EV-016 | 切换环境失败提示 | EnvironmentSelector `handleEnvironmentSelect` | 失败 toast "An error occurred while selecting the environment" | 已有 | B4：env_toast，失败 toast An error occurred while selecting the environment 并回滚（集合与全局激活环境、偏好一起恢复） |
| EV-017 | 集合标题栏 · .env 钥匙按钮（ActiveDotEnvSelector） | components/ActiveDotEnvSelector/index.js | 环境选择器左侧，钥匙图标+当前文件名+三角；`aria-label` "Select the .env file in use" | 已有 | environment.rs `select_environment` 第二个 `picker`（Icon::Key）；right_to_left 布局使其位于环境选择器左侧 |
| EV-018 | 钥匙按钮 · 状态 ok 提示 | ActiveDotEnvSelector `TITLES.ok` | 悬停 "<file> is in use for {{process.env.*}} in this collection" | 部分 | Rust 文案 "Use <file> for {{process.env.*}}"，与 JS 不同 |
| EV-019 | 钥匙按钮 · 状态 none（无 .env） | ActiveDotEnvSelector `state-none` | 无任何 .env 文件时灰色 ".env"，提示 "This collection has no .env file" | 已有 | color MUTED + 同文案 |
| EV-020 | 钥匙按钮 · 状态 missing | ActiveDotEnvSelector `state-missing` | 所选文件不存在：警告三角图标、变红，提示 "<file> is selected but no longer exists: requests get no .env variables" | 部分 | 图标/红色已有；提示文案为 "<file> (missing)" |
| EV-021 | 钥匙菜单 · 标签 ".env file in use" | ActiveDotEnvSelector items | 菜单首行标签 | 已有 | `ui.weak(".env file in use")` |
| EV-022 | 钥匙菜单 · 文件项 + 勾 | ActiveDotEnvSelector fileItems | 每个 `.env*` 一项，当前项右侧勾；点击切换（失败 toast 错误信息 / "Could not switch the .env file"） | 已有 | selectable_label + Icon::Check；失败走 `apply_selection` 错误 |
| EV-023 | 钥匙菜单 · "<file> (missing)" 项 | ActiveDotEnvSelector | 缺失的当前文件也列出并标 (missing) | 已有 | `ui.colored_label(RED, "... (missing)")`（不可点） |
| EV-024 | 钥匙菜单 · "No .env files yet" | ActiveDotEnvSelector | 无文件时的占位标签 | 已有 | 同文案 |
| EV-025 | 钥匙菜单 · "Manage .env files" | ActiveDotEnvSelector `MANAGE_ID` | 打开集合 Environments 设置 Tab | 部分 | 打开 Rust 独立模态 `dotenv::Manager`（不是设置页） |
| EV-026 | .env 选择持久化 | hooks/useActiveDotEnvFile + electron store | 选择按集合路径存本机，重启保留，不进 Git | 已有 | app.rs `store()` → prefs.selections |
| EV-027 | 打开集合环境设置（Tab "Environments"） | RequestTabs/RequestTab/SpecialTab.js `environment-settings` | 以特殊 Tab 打开，Tab 图标 IconDatabase、标题 "Environments"；Tab 记住上次查看的环境 | 部分 | Overview 页内的 Environments 区块（`collection::Section::Environments`），不是 Tab |
| EV-028 | 快捷键 Cmd/Ctrl+E "Edit Environment" | providers/Hotkeys `editEnvironment` | 打开当前集合的 Environments 设置 | 已有 | app.rs `shortcuts` Key::E；空状态也列出 "Edit Environments" |
| EV-029 | 设置页左栏 · 折叠区 "Environments" | Environments/CollapsibleSection | 标题可点击折叠/展开，带箭头 | 已有 | B4：可折叠 ENVIRONMENTS 标题（箭头） |
| EV-030 | 折叠区头部按钮 · Create environment（+） | EnvironmentList `create-environment` | 展开区块并开始行内新建；有未保存修改时弹 ConfirmSwitchEnv | 已有 | B4：标题右侧 + 开始行内新建；有草稿时弹 ConfirmSwitch |
| EV-031 | 折叠区头部按钮 · Import environment | EnvironmentList `import-environment-btn` | 打开 Import environments 模态 | 已有 | B4：列表头部导入图标按钮 |
| EV-032 | 折叠区头部按钮 · Export environment | EnvironmentList | 打开 Export Environments 模态 | 已有 | B4：列表头部导出图标按钮（无环境时禁用） |
| EV-033 | 环境列表搜索框 "Search environments..." + 清除 X | EnvironmentList `collection-env-search-input` | 过滤左栏列表；有内容时显示 "Clear search" 按钮 | 已有 | B4：列表搜索框 + Clear search |
| EV-034 | 搜索无匹配 · "Create "xxx"" 行 | EnvironmentList `collection-env-create-from-search` | 用搜索词直接新建环境，校验失败在下方显示错误 | 已有 | B4：Create "xxx" 行，校验错误显示在下方 |
| EV-035 | 环境列表项（颜色圆点+名称） | EnvironmentList `collection-env-list-item` | 单击打开该环境详情；当前打开项高亮；已激活项有 activated 样式 | 已有 | B4：颜色圆点+名称，打开项高亮，多选项着色 |
| EV-036 | 列表项 · 激活按钮（勾） | EnvironmentList `env-activate-btn` | "Activate environment"，toast `Environment "X" activated` | 已有 | B4：悬停显示勾按钮 Activate environment，toast Environment "X" activated / Failed to activate environment |
| EV-037 | 列表项 · 已激活标记 | EnvironmentList `activated-checkmark` | 当前激活环境显示绿勾 "Active environment" | 已有 | Icon::Check GREEN + hover "Active environment" |
| EV-038 | 列表 · 取消激活 | （JS 通过选择器 "No Environment"） | — | 部分 | Rust 额外有链接 "Deactivate environment"。R3 复核：多一个 JS 没有的 "Deactivate environment" 链接 |
| EV-039 | 列表项 · 双击行内重命名 | EnvironmentList `handleEnvironmentDoubleClick` | 双击变输入框，Enter 保存/Esc 取消/点外面保存；校验 "Name is required"/重名 "Environment already exists"；toast "Environment renamed!" | 已有 | B4：双击行内重命名，Enter/点外保存，Esc 取消，JS 校验文案，toast Environment renamed! |
| EV-040 | 行内重命名 · Save(✓)/Cancel(✕) 按钮 | EnvironmentList `inline-action-btn` | 保存或取消重命名 | 已有 | B4：✓/✕ 按钮 |
| EV-041 | 行内新建 · 输入框 "Environment name..." | EnvironmentList `env-create-name-input` | Enter 创建、Esc/点外取消；toast "Environment created!" | 已有 | B4：行内输入 Environment name...，Enter 创建，Esc/点外取消，toast Environment created!；格式随集合（yml/bru） |
| EV-042 | 行内新建 · Save(✓)/Cancel(✕) | EnvironmentList `env-create-save` | 同上 | 已有 | B4：✓/✕ 按钮 |
| EV-043 | 行内错误提示 | EnvironmentList `env-error` | 名称校验错误显示在行下方 | 已有 | B4：envmodel::name_error 与 JS 同规则（必填/文件名/重名），显示在行下 |
| EV-044 | 列表空状态 "No environments" | EnvironmentList `collection-env-empty` | 无环境时显示 | 已有 | B4：No environments |
| EV-045 | 列表项 · 行菜单按钮（…）"More actions" | Common/EnvironmentSelection/RowActionsMenu | 打开行菜单 | 已有 | B4：悬停显示 … More actions |
| EV-046 | 行菜单/右键菜单 · "Export" | buildEnvironmentMenuItems | 以选中环境预选打开导出模态 | 已有 | B4：行菜单/右键 Export，以选中环境预选（连同其父环境显示） |
| EV-047 | 行菜单/右键菜单 · "Rename" | buildEnvironmentMenuItems | 进入行内重命名（单选时） | 已有 | B4：单选时 Rename → 行内重命名 |
| EV-048 | 行菜单/右键菜单 · "Duplicate" | buildEnvironmentMenuItems | 打开 Copy Environment 模态（单选时） | 已有 | B4：单选时 Duplicate → Copy Environment 模态 |
| EV-049 | 行菜单/右键菜单 · "Select all"/"Unselect all" | buildEnvironmentMenuItems | 全选/取消全选过滤后的环境，显示快捷键提示 ⌘A / Ctrl+A | 已有 | B4：Select all/Unselect all，提示 ⌘A / Ctrl+A |
| EV-050 | 行菜单/右键菜单 · "Delete" / "Delete (N)" | buildEnvironmentMenuItems | 打开删除确认模态，显示快捷键 ⌘⌫ / Delete | 已有 | B4：Delete / Delete (N) → 删除模态，提示 ⌘⌫ / Delete |
| EV-051 | 列表右键菜单（ContextMenu） | EnvironmentList `env-context-menu` | 右键行弹出同一组菜单 | 已有 | B4：右键弹出同一菜单，多选时作用于选中项 |
| EV-052 | 多选：Cmd/Ctrl+点击 | useEnvironmentListSelection | 切换单个选中 | 已有 | B4：envmodel::Selection Toggle |
| EV-053 | 多选：Shift+点击 | useEnvironmentListSelection | 范围选择 | 已有 | B4：Shift 范围选择（锚点为上次点击或打开项） |
| EV-054 | 点击列表空白处清除选择 | useEnvironmentListSelection `handleBackgroundClick` | 清除多选 | 已有 | B4：点击列表下方空白清除 |
| EV-055 | 快捷键 Cmd/Ctrl+A（列表内） | useEnvironmentShortcuts | 全选（焦点在列表或菜单打开时） | 已有 | B4：列表聚焦且未输入时 Cmd/Ctrl+A |
| EV-056 | 快捷键 Delete / Cmd+Backspace | useEnvironmentShortcuts | 删除选中（无选中时删当前打开的环境） | 已有 | B4：Delete / Cmd+Backspace，无选中删当前打开项 |
| EV-057 | 快捷键 Esc（列表内） | useEnvironmentShortcuts | 清除多选 | 已有 | B4：Esc 清除多选 |
| EV-058 | 详情空状态 "No Environments" + "Create Environment"/"Import Environment" | EnvironmentList `renderContent` | 无环境时右侧显示图标和两个按钮 | 已有 | B4：No Environments + Create Environment / Import Environment |
| EV-059 | 未保存切换拦截 ConfirmSwitchEnv | WorkspaceHome/.../ConfirmSwitchEnv.js | 有未保存修改时切换/新建/导入弹 "Unsaved changes" / "Hold on.." / "You have unsaved changes in this environment." + "Close" | 已有 | B4：env_dialogs ConfirmSwitch：Unsaved changes / Hold on.. / Close；切换、新建、导入（环境或 .env 草稿未保存时）都拦截 |
| EV-060 | 详情头部 · 环境标题 | EnvironmentDetails `env-details-title` | 显示环境名 | 已有 | 粗体文件名（hover 显示含扩展名） |
| EV-061 | 详情头部 · "Unsaved" 标记 | （JS 用 Tab 计数 sup 的 unsaved 样式） | 标示有草稿 | 已有 | B4：去掉 Unsaved 文字，Variables 计数上标在有草稿时变强调色 |
| EV-062 | 详情头部 · ColorPicker（"Change color"） | components/ColorPicker | 点开颜色面板设置环境颜色，立即保存 | 已有 | B4：env_editor color_picker，立即写 color:（bru 末行/yml name 后），保留草稿 |
| EV-063 | ColorPicker · "No color" | ColorPicker | 清除颜色 | 已有 | B4：No color |
| EV-064 | ColorPicker · 6 个预设色块 | ColorPicker `PRESET_COLORS` | #CE4F3B/#2E8A54/#346AB2/#C77A0F/#B83D7F/#8D44B2，当前色加边框 | 已有 | B4：6 预设色，当前色加边框 |
| EV-065 | ColorPicker · "Custom color" 圆点 + 色带滑块 | ColorPicker + ColorRange | 拖动滑块插值自定义颜色，松开时保存；点圆点应用 | 已有 | B4：Custom color 圆点+渐变滑块，松开保存 |
| EV-066 | ColorBadge（列表/下拉中的颜色圆点） | components/ColorBadge | 8px 圆点显示环境颜色 | 已有 | B4：theme::color_dot 8px（列表、下拉、继承菜单） |
| EV-067 | 详情头部 · "Inherit variables from" 图标/药丸 | Common/InheritsFrom | 无继承时图标按钮；有继承时药丸 "Inherits from: <name>"；无可选父环境时隐藏 | 已有 | B4：无继承时图标，有继承药丸 Inherits from: X；无候选隐藏 |
| EV-068 | InheritsFrom 菜单 · "No Environment" 与候选环境（带颜色点） | InheritsFrom items | 选择父环境；toast "Inheriting variables from X" / "Stopped inheriting variables" | 已有 | B4：带颜色点菜单，立即保存，toast Inheriting variables from X / Stopped inheriting variables |
| EV-069 | 继承警告条 | Common/EnvironmentInheritanceWarning | "Referenced parent environment not found: X" 或 "Circular inheritance: a → b" | 已有 | B4：envmodel::inheritance_warning 文案与 JS 一致 |
| EV-070 | 详情头部 · "Save All"（软盘图标） | EnvironmentDetails `save-all-env` | 保存 Variables 与 Secrets 两个 Tab 的全部修改；无修改 toast "No changes to save" | 已有 | B4：Save All 图标；No changes to save toast |
| EV-071 | 详情头部 · "Rename" | EnvironmentDetails `env-rename-action` | 标题变输入框；Enter/✓保存，Esc/✕取消；1–255 字符、重名校验 | 已有 | B4：标题变输入框，✓/✕、Enter/Esc，1–255 与重名校验，保留草稿 |
| EV-072 | 详情头部 · "Copy" | EnvironmentDetails `env-copy-action` | 打开 Copy Environment 模态 | 已有 | B4：Copy 图标 → Copy Environment 模态 |
| EV-073 | 详情头部 · "Delete" | EnvironmentDetails `env-delete-action` | 打开删除确认模态 | 已有 | B4：Delete 图标 → 删除模态；有子环境时 Rust 仍拒绝删除父环境 |
| EV-074 | 详情头部 · "Reload from disk" | （JS 无，文件监视自动刷新） | — | 部分 | B4：Rust 额外 Reload from disk 图标，有草稿时禁用。R3 复核：JS 无 "Reload from disk"（Rust 独有） |
| EV-075 | 变量 Tab · "Variables"（含计数） | hooks/useEnvironmentTabs | 显示非 secret 变量；上标计数（启用的自有+继承），未保存时计数变色 | 已有 | B4：Variables Tab + 上标计数（启用自有+继承） |
| EV-076 | 变量 Tab · "Secrets"（含计数） | hooks/useEnvironmentTabs | 只显示 secret 变量，新行默认 secret | 部分 | B4：Secrets Tab 只读（名称+遮罩），Rust 不存 secret 值 |
| EV-077 | 变量搜索（"Search" 图标 → 输入框 "Search variables..."/"Search secrets..."） | EnvironmentDetails `env-search-action` | 展开搜索框，按名称/值/描述过滤（300ms 防抖），失焦且空时收起；"Clear search"；编辑过的行保持可见 | 已有 | B4：搜索图标展开 Search variables.../Search secrets...，Clear search，空且失焦收起，编辑行保持可见（无 300ms 防抖） |
| EV-078 | 搜索无结果 "No results found for "x"" | EnvironmentVariablesTable `env-vars-no-results` | 搜索无匹配 | 已有 | B4：No results found for “x” |
| EV-079 | 变量表 · 表头 Name / Value / Description | EnvironmentVariablesTable | 固定表头 | 已有 | B4：env_table 表头 Name/Value/Description |
| EV-080 | 变量表 · Name 表头排序 | EnvironmentVariablesTable `useSortCycle` | 点击在 默认/升序/降序 间循环，按环境+Tab 持久化 | 已有 | B4：默认/A-Z/Z-A 循环，按环境+Tab 记住，新行追加在后 |
| EV-081 | 变量表 · 列宽拖拽调整 | useResizableColumns `env-vars-resize-handle-*` | 拖动 Name/Value 列边界，宽度按 Tab 持久化 | 部分 | B4：拖动列边界，按 Tab 记住（仅本次会话） |
| EV-082 | 变量行 · 拖拽手柄排序 | useMouseRowDrag `drag-handle` | 默认排序且无搜索时可拖动行重排 | 部分 | B20：app/env_table.rs 默认排序且无搜索时行首显示拖拽手柄（"Drag to reorder"），拖到目标行重排（EnvironmentDocument::move_variable），保存时整行移动（.bru 行连同其注解和上方注释，YAML 条目连同全部键与注释）并原子写入；差异：secret 声明行不可拖动、保持原位（D10/D37） |
| EV-083 | 变量行 · 启用复选框 | EnvironmentVariablesTable `env-var-enabled-checkbox` | 勾选/取消启用 | 已有 | `Checkbox::without_text(&mut field.enabled)` hover "Enable variable" |
| EV-084 | 变量行 · Name 输入框（placeholder "Name"） | EnvironmentVariablesTable `env-var-name-input` | 编辑变量名；Enter 触发校验 | 已有 | B4：placeholder Name |
| EV-085 | 变量行 · 名称错误图标+提示 | EnvironmentVariablesTable `ErrorMessage` | 非法名/空名/重复 secret 名 "Secret names must be unique" 时红色图标悬停提示 | 部分 | B4：空名/非法名红色图标+提示；Secrets 只读故无重复 secret 校验 |
| EV-086 | 变量行 · Value 编辑器（MultiLineEditor） | EnvVarValueCell | CodeMirror 单/多行，{{ 变量高亮与自动补全，Cmd+S 保存 | 部分 | 普通 TextEdit，含换行时 2 行多行；无高亮/补全 |
| EV-087 | 变量行 · Secret 值遮罩 + 眼睛切换 | EnvVarValueCell `secret-reveal-toggle` | secret 值显示为 *，点眼睛显示/隐藏 | 部分 | B20：环境 secret 按 D10 只存名称不存值，表内无可显隐的 secret 值；变量侧栏/悬停卡片里 process.env 值遮罩 + "Show value"/"Hide value" |
| EV-088 | 变量行 · 数据类型选择器 | components/DataTypeSelector | 下拉 string/number/boolean/object；窄列时显示图标；值与类型不符时黄色警告图标 | 已有 | B4：editor::type_selector，string/number/boolean/object + 警告；环境 .bru/.yml 读写类型 |
| EV-089 | 变量行 · 窄列紧凑布局 | components/VarValueCell | 宽度<150px 时类型选择器变图标并悬停显示 | 部分 | B4：Value 列设最小宽度，不做图标紧凑模式 |
| EV-090 | 变量行 · Description 编辑器（placeholder "Description"） | EnvironmentVariablesTable | 编辑描述（支持 {{ 补全） | 已有 | `cell(ui, &mut field.description, ...)` |
| EV-091 | 变量行 · 删除（垃圾桶） | EnvironmentVariablesTable `handleRemoveVar` | 删除该行 | 已有 | Icon::Trash "Remove variable" |
| EV-092 | 变量表 · 末尾空行自动新增 | EnvironmentVariablesTable | 在最后空行输入名称/值/描述即自动追加下一空行 | 已有 | B4：末尾空行输入即追加（搜索时隐藏） |
| EV-093 | 变量行 · 敏感字段警告（三角） | SensitiveFieldWarning/SensitiveWarningPopover | 变量被用于敏感字段且非 secret 时显示；悬停弹出 "This variable is used in sensitive fields. Add it as a secret for security" | 部分 | B20：env_table 行内，变量被当前集合请求的敏感字段（auth 密码/token 等）引用且不是 secret 时显示三角；悬停弹出同文案浮层（secret_popover.rs，扫描在后台线程 sensitive_scan.rs，集合重新扫描或变量写入后重读，不定时轮询）；差异：JS 还扫描代理密码与客户端证书口令、未保存的草稿、其他集合对全局变量的引用，这里只扫已保存的请求/文件夹/集合文件 |
| EV-094 | 敏感警告弹层 · "Mark as secret" | SensitiveWarningPopover `ACTION_LABELS` | 把变量标记为 secret 并保存，toast "X is moved to Secrets" | 部分 | B20：按 D37，"Mark as secret" 把值移入当前 .env 并把变量值改为 {{process.env.NAME}}；toast `"X" is moved to .env`（JS："X is moved to Secrets"） |
| EV-095 | 变量表 · 继承分组标题 "Inherited Variables (n)" / "Variables (n)" | EnvironmentVariablesTable `ROW_SECTION_HEADER` | 有继承变量时分两组，点标题折叠/展开 | 已有 | B4：Inherited Variables (n) / Variables (n)，可折叠 |
| EV-096 | 继承变量行（只读） | EnvironmentVariablesTable/InheritedVariableRow | 禁用的复选框、名称、值、类型、描述，灰色只读 | 已有 | B4：只读行含类型 |
| EV-097 | 继承变量行 · secret 遮罩 + 眼睛 | InheritedVariableRow `inherited-secret-reveal-toggle` | 遮罩 *，可切换显示 | 部分 | 固定显示 "••••••"，不能切换 |
| EV-098 | 继承变量行 · 来源按钮（↗） | InheritedVariableRow `inherited-source` | 悬停 "Inherited from X"，点击打开父环境 | 已有 | B4：↗ 按钮 Inherited from X，点击打开父环境（有草稿时 ConfirmSwitch） |
| EV-099 | 自有变量来源列 "Local" | （JS 无） | — | 已有 | B4：移除 Local 列，与 JS 一致 |
| EV-100 | 变量表 · "Save" 按钮 | EnvironmentVariablesTable `save-env` | 只保存当前 Tab 的行；无修改 toast "No changes to save"；校验失败 "Please fix validation errors before saving"；成功 "Changes saved successfully" | 已有 | B4：Save + JS toast 文案与名称校验 |
| EV-101 | 变量表 · "Reset" 按钮 | EnvironmentVariablesTable `reset-env` | 把当前 Tab 恢复为已保存内容 | 已有 | B4：Reset 恢复已保存内容 |
| EV-102 | 保存快捷键 Cmd/Ctrl+S（环境设置 Tab） | RequestTab `useKeybinding('save')` + 编辑器 onSave | 保存当前环境草稿或 .env 草稿 | 已有 | env_editor.rs consume_key(COMMAND, S) |
| EV-103 | 关闭环境设置 Tab 时未保存确认 | Environments/ConfirmCloseEnvironment | "Unsaved changes" / "Hold on..." / "You have unsaved changes in collection environment settings."；按钮 "Don't Save" / "Cancel" / "Save" | 部分 | Rust 无此 Tab；退出应用时 `has_drafts` 包含 env_editor/dotenv manager |
| EV-104 | 草稿跨导航保留 | collections slice `environmentsDraft` | 离开设置 Tab 再回来，未保存的变量修改仍在 | 部分 | Editor 在 `can_browse` 为假时保留草稿 |
| EV-105 | 模态 · Create Environment | EnvironmentSettings/CreateEnvironment | 标题 "Create Environment"，标签 "Environment Name"，按钮 "Create"；1–255 字符；toast "Environment created in collection" | 已有 | B4：Create Environment 模态，JS 校验，toast Environment created in collection |
| EV-106 | 模态 · Copy Environment | EnvironmentSettings/CopyEnvironment | 标题 "Copy Environment"，标签 "New Environment Name"，默认 "<name> - Copy"，按钮 "Copy"；≤50 字符 | 已有 | B4：Copy Environment 模态，默认 X - Copy，≤50，toast 与错误文案同 JS |
| EV-107 | 模态 · 删除环境 | Common/DeleteEnvironmentsModal | 标题 "Delete environment?" / "Delete N environments?"；说明 "This permanently deletes X and its file from disk. This cannot be undone."；按钮 "Delete"/"Delete (N)"；删除激活环境时警告条；成功 toast "N environment(s) deleted" | 已有 | B4：Delete environment? / Delete N environments? 模态、激活警告条、子先父后删除，toast N environment(s) deleted |
| EV-108 | 模态 · Export Environments | Common/ExportEnvironmentModal | 标题 "Export Environments"；环境勾选列表 + "Select All"/"Deselect All"；未选父环境时 "inherits X" 警告 | 已有 | B4：Export Environments 模态，Select All/Deselect All，inherits X 警告 |
| EV-109 | 导出 · "Export Format" 单选 | ExportEnvironmentModal | "Single JSON file"（单个对象或数组）/ "Separate files in folder"（单选一个时禁用） | 已有 | B4：Single JSON file / Separate files in folder（单选一个时禁用），说明文字改为悬停提示 |
| EV-110 | 导出 · "Location" 输入 | ExportEnvironmentModal | placeholder "Select a target location"，点击选目录 | 已有 | B4：Location 点击用系统目录选择器（rfd） |
| EV-111 | 导出 · "Cancel" / "Export N Environment(s)" | ExportEnvironmentModal | 执行导出，显示 "Exporting..."，成功/失败 toast | 已有 | B4：Cancel / Export N Environment(s)，成功/失败 toast；同步写入，无 Exporting... 中间态 |
| EV-112 | 模态 · 导入第一步（拖放区） | Common/ImportEnvironmentModal/UploadStep | 标题 "Import environments"/"Import global environments"；"Import your environments"，"Drag & drop JSON files or click to browse. Supports both Bruno and Postman formats."；拖入时 "Drop your environment files here"；Enter/空格可打开文件选择 | 已有 | B4：拖放区 + 点击选文件，两种标题，拖入时 Drop your environment files here |
| EV-113 | 导入第二步 · 头部 "N found" 与底部 "x/y selected" | ImportEnvironmentModal/ReviewStep | 显示解析数量和已选数量 | 已有 | B4：N found 与 x/y selected |
| EV-114 | 导入 · 警告块 | ReviewStep | "N already exist(s) with the same name"、"N could not be read and will be skipped" | 已有 | B4：重名与无法读取两条警告 |
| EV-115 | 导入 · 过滤框 "Filter by name" | ReviewStep | 按名称过滤；无匹配 "No environments match your filter" | 已有 | B4：Filter by name，无匹配 No environments match your filter |
| EV-116 | 导入 · 分组 "New" / "Already exists"（组复选框+折叠） | ImportEnvironmentModal/EnvironmentGroup | 组级全选、展开收起 | 已有 | B4：New / Already exists 组复选框（含半选）与折叠 |
| EV-117 | 导入 · 环境行复选框 | ImportEnvironmentModal/EnvironmentRow | 勾选要导入的环境 | 已有 | B4：行复选框，默认全选可导入项 |
| EV-118 | 导入 · 重名处理按钮 "New" / "Replace" | EnvironmentRow `RESOLUTION_OPTIONS` | "Import as a new environment" 或 "Replace existing" | 已有 | B4：New / Replace，默认 New；Replace 只覆盖同名第一个，被覆盖环境在编辑器里有未保存草稿时拒绝并计入失败；导入名按 JS 清理（"Prod: EU"→"Prod- EU"）并校验（含 Windows 保留名） |
| EV-119 | 导入 · 分组 "Could not be read" | ImportEnvironmentModal/InvalidEnvironmentGroup | 列出无法解析的文件名与错误 | 已有 | B4：Could not be read 组，文件名+错误 |
| EV-120 | 导入 · "Cancel" / "Import (N)" | ReviewStep | 执行导入 | 已有 | B4：Cancel / Import (N)；父环境先建、extends 跟随改名；Bruno JSON 与 Postman；secret 只写名字不写值；失败 toast 带第一条错误；导入不中断运行中的请求（secret 只写名字不写值，按 D10） |
| EV-121 | 设置页左栏 · 折叠区 ".env Files"（带数量徽标） | EnvironmentList `dotenv-files-section` | 默认收起，显示文件数 | 已有 | B4：设置页左栏 .ENV FILES 折叠区（默认收起）+ 数量徽标 |
| EV-122 | .env 区头部 · "Create .env file"（+） | EnvironmentList `create-dotenv-file` | 行内新建；有未保存修改时拦截 | 已有 | B4：+ 行内新建；有未保存修改时弹 Unsaved changes |
| EV-123 | .env 行内新建输入（预填 ".env"） | EnvironmentList `dotenv-name-input` | 不能删掉 ".env" 前缀；Enter 创建、Esc 取消；校验 "Name is required" / "File name must start with .env" / "Invalid file name" / "File already exists"；toast "<name> file created!" | 已有 | B4：预填 .env 且不能删前缀，Enter 创建、Esc/点别处取消，四种校验文案，toast X file created! |
| EV-124 | .env 行内新建 · Create(✓)/Cancel(✕) | EnvironmentList | 同上 | 已有 | B4：✓ / ✕ 图标按钮 |
| EV-125 | .env 文件项 | EnvironmentList `dotenv-file-item` | 点击在右侧打开该文件；当前打开项高亮 | 已有 | B4：点击在右侧打开，打开项高亮 |
| EV-126 | .env 文件项 · "In use" 标记 | components/DotEnvFileInUse | 当前使用的文件显示 "In use" | 已有 | B4：In use 绿色徽标 |
| EV-127 | .env 文件项 · "Use" 按钮 | DotEnvFileInUse `dotenv-file-use` | 悬停 "Use <file> for {{process.env.*}} in this collection"，点击切换；失败 toast | 已有 | B4：悬停显示 Use 按钮及 Use X for {{process.env.*}} in this collection 提示；全局页无 Use |
| EV-128 | ".env" 空列表 "No .env files" | EnvironmentList | 无文件时 | 已有 | B4：No .env files |
| EV-129 | .env 详情头部 · 文件名标题 | Environments/DotEnvFileDetails | 显示文件名 | 已有 | B4：粗体文件名 + 未保存圆点 |
| EV-130 | .env 详情 · 视图切换 "Table" / "Raw" | DotEnvFileDetails `view-toggle` | 表格与原文互转（切换时同步内容） | 已有 | B4：Table/Raw 切换，切换时同步；表格未改动时保留原文（含注释） |
| EV-131 | .env 详情 · 删除按钮 "Delete .env file" | DotEnvFileDetails | 打开删除确认 | 已有 | B4：删除图标按钮 |
| EV-132 | 模态 · 删除 .env | EnvironmentSettings/DeleteDotEnvFile | 标题 "Delete <file> File"，"Are you sure you want to delete <file> file?"，按钮 "Delete"；toast "<file> file deleted!" | 已有 | B4：Delete X File 模态，toast X file deleted! |
| EV-133 | .env 表格视图 · Name/Value 表头与行 | DotEnvFileEditor/DotEnvTableView | 名称输入、值（MultiLineEditor，支持 {{ 补全）、删除按钮；末尾空行 placeholder "Name"/"Value" 自动追加 | 部分 | B4：Name/Value 表格、删除按钮、末尾空行自动追加；值为单行输入，无 {{ 补全 |
| EV-134 | .env 表格视图 · 名称错误图标 | DotEnvFileEditor/DotEnvErrorMessage | "Name cannot be empty" 或非法变量名提示 | 已有 | B4：名称错误图标 + 悬停文案（Name cannot be empty / 非法变量名） |
| EV-135 | .env 表格视图 · "Save"/"Saving..." + "Reset" | DotEnvTableView `save-dotenv`/`reset-dotenv` | 保存（有校验错误 toast "Please fix validation errors before saving"）/恢复 | 已有 | B4：Save/Reset，校验失败 toast；同步保存，无 Saving... 中间态 |
| EV-136 | .env 原文视图 · 编辑器 | DotEnvFileEditor/DotEnvRawView | 纯文本 CodeMirror，不做变量高亮 | 已有 | B4：Raw 视图等宽多行编辑 |
| EV-137 | .env 原文视图 · "Save" / "Reset" | DotEnvRawView `save-dotenv-raw`/`reset-dotenv-raw` | 保存原文 / 恢复到已保存内容；toast "Changes saved successfully" | 已有 | B4：Raw 视图 Save/Reset，toast Changes saved successfully |
| EV-138 | .env 空状态 "No .env File" | DotEnvFileEditor/DotEnvEmptyState | "Add a variable below to create a .env file in this location." | 已有 | B4：No .env File + Add a variable below to create a .env file in this location. |
| EV-139 | .env 保存快捷键 Cmd/Ctrl+S | RequestTab → `dotenv-save` 事件 | 保存当前 .env 草稿 | 已有 | B4：Cmd/Ctrl+S 保存当前 .env |
| EV-140 | .env 未保存时关闭/切换确认 | ConfirmCloseEnvironment (`isDotEnv`) / ConfirmSwitchEnv | "You have unsaved changes in .env file." + Don't Save/Cancel/Save | 部分 | B4：切换环境/.env 时 Unsaved changes（Hold on..）；Rust 无可关闭的设置 Tab，退出时走全局未保存确认 |
| EV-141 | .env 管理模态外框（Rust 特有） | （JS 无，嵌在设置页） | — | 部分 | B4：Manage .env files 改为跳到设置页 .env 区；Manager 模态只剩 Edit workspace .env |
| EV-142 | 全局环境设置 Tab "Global Environments" | GlobalEnvironmentSettings → WorkspaceHome/WorkspaceEnvironments | 特殊 Tab（IconWorld）；结构与集合环境设置相同 | 已有 | B4：集合设置与 My Workspace 页的 Global Environments 分区，复用集合环境设置 |
| EV-143 | 全局环境列表（搜索/新建/导入/导出/激活/行菜单/右键/多选/快捷键/从搜索新建） | WorkspaceEnvironments/EnvironmentList | 与 EV-029~EV-058 相同，测试 id 前缀 workspace-env | 已有 | B4：复用集合环境列表（搜索/新建/导入/导出/激活/菜单/多选/快捷键） |
| EV-144 | 全局环境详情（颜色/继承/Save All/Rename/Copy/Delete/Variables·Secrets/搜索/变量表） | WorkspaceEnvironments/EnvironmentList/EnvironmentDetails | 与 EV-060~EV-101 相同 | 部分 | B4：复用详情（颜色/继承/Rename/Copy/Delete/变量表）；secret 值存储不在本批 |
| EV-145 | 模态 · Create Global Environment | WorkspaceHome/WorkspaceEnvironments/CreateEnvironment | 标题 "Create Global Environment"，"Environment Name"，"Create"；toast "Global environment created!" | 已有 | B4：Create Global Environment，toast Global environment created! |
| EV-146 | 模态 · 全局 Copy Environment | WorkspaceEnvironments/CopyEnvironment | "Copy Environment" / "Copy"；toast "Environment created!" | 已有 | B4：全局复制 toast Environment created! |
| EV-147 | 模态 · 删除全局环境 | DeleteGlobalEnvironments → DeleteEnvironmentsModal | "...from this workspace. This cannot be undone."，激活警告用 "workspace" | 已有 | B4：from this workspace 文案，激活警告用 workspace |
| EV-148 | 全局导入/导出模态 | ImportEnvironmentModal type=global / ExportEnvironmentModal type=global | 标题 "Import global environments"；导出分组 "Global Environments" | 已有 | B4：Import global environments；导出分组 Global Environments |
| EV-149 | 全局设置 · 工作区 ".env Files" 区 | WorkspaceEnvironments/EnvironmentList（createWorkspaceDotEnvFile 等） | 工作区级多个 .env 文件的新建/编辑/表格·原文/删除（无 Use/In use） | 部分 | B4：工作区（含 workspace.yml）的 .env 新建/表格·原文/删除，无 Use；默认工作区不显示 .env 区；B14：.env 区跟随当前工作区（不再按集合所在目录推断）；B14b 返修：运行请求与编辑器变量读取的工作区 .env、集合环境页的 "Edit workspace .env" 也跟随当前工作区（此前仍按集合所在目录推断） |
| EV-150 | 关闭全局环境 Tab 未保存确认 | ConfirmCloseEnvironment `isGlobal` | "...global environment settings." | 部分 | B4：同 EV-140，无可关闭 Tab；全局草稿计入退出确认 |
| EV-151 | 集合标题栏 · "Variables" 按钮 | RequestTabs/CollectionHeader `variables-sidebar-toggle` | 切换变量侧栏，打开时按钮高亮 | 已有 | B20：app/variables.rs 集合头 Variables 按钮（Glyph::Variable），打开时高亮 |
| EV-152 | 变量侧栏 · 头部 "Variables" + 关闭 X | VariablesSidebar `variables-sidebar-close` | "Close variables sidebar" | 已有 | B20：varpanel/ui.rs 头部 "Variables" + X "Close" |
| EV-153 | 变量侧栏 · 拖动调整宽度 | VariablesSidebar `variables-sidebar-resize-handle` | 340–720px，宽度存 localStorage | 部分 | B20：SidePanel 340–720 可拖动；宽度只在本次运行内保留（JS 存 localStorage） |
| EV-154 | 变量侧栏 · Tab "Used in request"（计数） | VariablesSidebar `viewTabs` | 仅当前请求用到的变量（仅请求 Tab 时出现） | 已有 | B20：仅请求页出现，计数同 JS |
| EV-155 | 变量侧栏 · Tab "All variables"（计数） | VariablesSidebar | 按作用域列出所有可解析变量 | 已有 | B20：同 JS 计数 |
| EV-156 | 变量侧栏 · 作用域分组 | VariablesSidebar/ScopeSection + constants `SCOPE_TITLES` | 分组 "Not defined"/"Runtime Variable"/"OAuth2"/"Request Variable"/"Folder Variable"/"Collection Environment"/"Collection Variable"/"Global Environment"/"Process Env (.env)"，带图标与数量，点头部折叠（按上下文持久化） | 部分 | B20：分组标题/顺序同 SCOPE_TITLES；无 "OAuth2" 组（Rust 令牌不作为变量暴露）；全局环境只对当前集合计算 |
| EV-157 | 变量侧栏 · 分组标题跳转 | ScopeSection `onTitleClick` | "Open <title>" 跳到定义处（请求/文件夹/环境/集合/全局设置） | 已有 | B20："Open <title>" 打开请求 Vars 页、文件夹/集合设置 Vars、环境或全局环境设置 |
| EV-158 | 变量侧栏 · 作用域药丸 | VariablesSidebar/ScopePill | 显示文件夹名或环境名（带环境颜色） | 已有 | B20：文件夹名或环境名药丸，环境带颜色点 |
| EV-159 | 变量侧栏 · Name/Value 表格（可调列宽） | VariablesSidebar/ScopeTable | 每分组一张只读名称表，列宽按分组持久化 | 部分 | B20：每组 Name/Value 表，列宽可拖；列宽与折叠状态只在本次运行内保留（JS 持久化） |
| EV-160 | 变量侧栏 · 点击值行内编辑 | VariablesSidebar/VariableCell + ValueEditor | 可编辑作用域点击进入编辑（含类型选择），Esc 取消、点外提交；失败 toast "Failed to save the variable" | 已有 | B20：点值行内编辑（多行+类型下拉），Esc 取消，点外/失焦/Cmd+S 提交，经原子写入写回作用域；失败 toast "Failed to save the variable" |
| EV-161 | 变量侧栏 · 行操作 "Expand" | VariablesSidebar/VariableValue | 对象/数组值打开 ObjectView | 已有 | B20：对象/数组值 "Expand" 打开 ObjectView |
| EV-162 | 变量侧栏 · 行操作 "Show value"/"Hide value" | VariableValue `variable-row-secret-toggle` | secret 显隐（切换环境后重置） | 已有 | B20："Show value"/"Hide value"，切换环境后重置 |
| EV-163 | 变量侧栏 · 行操作 "Copy value" | VariableValue `variable-row-copy` | 复制值，短暂显示勾 | 已有 | B20："Copy value"，短暂显示勾 |
| EV-164 | 变量侧栏 · 行操作 "Clear value" | VariableValue `variable-row-clear` | 清空可编辑变量的值 | 已有 | B20："Clear value" 清空可编辑变量 |
| EV-165 | 变量侧栏 · ObjectView | VariablesSidebar/ObjectView | "Back"、作用域标题+药丸、变量名、JSON 查看器、"Copy value" | 已有 | B20："Back"、标题+药丸、变量名、JSON 只读视图、"Copy value" |
| EV-166 | 变量侧栏 · 未定义变量的定义编辑器 | VariablesSidebar/DefineVariableEditor | 值输入 placeholder "Value" + 类型选择 + "Add to" 作用域菜单（"Add to <scope>"/"Choose where to add it"），Esc 清空 | 已有 | B20：占位 "Value" + 类型 + "Add to <label>"/"Choose where to add it" 菜单（顺序/文案同 SCOPE_CONFIG），Esc 清空 |
| EV-167 | 变量侧栏 · 空状态 | VariablesSidebar `variables-sidebar-empty` | "This request does not use any variables" / "No variables available" | 已有 | B20：两种空态文案同 JS |
| EV-168 | 运行期变量查看 | VariablesSidebar `SCOPES.RUNTIME` 分组 | 运行期（脚本设置）变量在侧栏 "Runtime Variable" 组中查看/编辑/清空 | 已有 | B20："Runtime Variable" 组可查看/编辑/清空（engine.set_runtime_var/remove_runtime_var） |
| EV-169 | process.env 查看 | VariablesSidebar `SCOPES.PROCESS_ENV` 分组 | "Process Env (.env)" 组列出 {{process.env.X}}（默认遮罩） | 已有 | B20："Process Env (.env)" 组，值默认遮罩 |
| EV-170 | 系统环境变量白名单（Rust 特有） | （JS 无：系统变量自动并入 process.env） | — | 部分 | environments.rs "System variables" + collection.rs `system_variables`（"Variable name" 输入 + "Add"），需决定是否保留 |
| EV-171 | 编辑器变量着色（有效/无效） | CodeEditor tokenStyles `.cm-variable-valid/.cm-variable-invalid`、brunovariables mode | {{var}} 已定义显示绿色，未定义显示红色 | 已有 | B7：codeedit 布局按能否解析着色（Bruno 浅色主题绿/红），用于请求各编辑器、GraphQL Variables、文件夹/集合设置（Headers/Vars/Script/Tests）；同 JS 覆盖层 `{{` 至下一个 `}}` 整段着色（`{{}}`、`{{a}b}}` 为红）；动态变量 $… 识别；`{{ name }}` 按 Rust 插值去空格；B7b：WebSocket/gRPC 的 URL、消息与脚本编辑器，WebSocket Headers 名/值与 Auth 非密文字段、gRPC Metadata 名/值与 Auth 非密文字段（codeedit::var_field 单行编辑器）同样着色/悬停/补全；密文字段仍为遮罩输入不着色（同 HTTP Auth） |
| EV-172 | 编辑器 {{ 自动补全 | utils/codemirror/autocomplete.js (`AUTOCOMPLETE_TRIGGER.DOUBLE_BRACE`) | 输入 {{ 弹出变量/动态变量候选及详情面板 | 部分 | B7：`{{` 弹出变量/动态变量候选（作用域排序与标签）；缺详情面板、OAuth2、分段提示（B7b） |
| EV-173 | 变量悬停提示 · 头部（名称+作用域徽标） | utils/codemirror/brunoVarInfo.js | 悬停变量显示名称与作用域徽标（Runtime/Environment/Global/Collection/Folder/Request/process.env/OAuth2/dynamic） | 部分 | B7：名称 + 文字作用域徽标（Global/Collection/Environment/Folder/Request/Runtime/Process Env/Dynamic，未定义为 Undefined）；无图标、无 OAuth2 |
| EV-174 | 悬停提示 · 名称跳转到定义 | brunoVarInfo `var-name-link` → goToVariableDefinition | 点击变量名打开定义所在设置并关闭提示 | 已有 | B20：codeedit/card_edit.rs 可编辑作用域的变量名为链接，点击打开定义处并关闭卡片 |
| EV-175 | 悬停提示 · 警告/只读说明 | brunoVarInfo | "Invalid variable name! ..."、"Unknown dynamic variable ..."、"Generates current timestamp/random value on each request"、"OAuth2 token not found..."、"read-only"/"Set by scripts (read-only)"/"No active environment"/"Inherited from X (read-only)" | 部分 | B7：有 "Invalid variable name! …"、"Unknown dynamic variable …"、"Generates current timestamp/random value on each request"、"read-only"、"Set by scripts (read-only)"、"No active environment"；缺 OAuth2 与 "Inherited from X (read-only)" |
| EV-176 | 悬停提示 · 行内编辑值 | brunoVarInfo `var-value-editor` | 点击值进入 CodeMirror 编辑，Enter 保存、Shift+Enter 换行、失焦保存，写回对应作用域 | 已有 | B20：点值进入编辑，Enter 保存、Shift+Enter 换行、Esc 取消、失焦保存，写回对应作用域 |
| EV-177 | 悬停提示 · secret 眼睛与复制按钮 | brunoVarInfo + copyButton.js | 显隐遮罩值；"Copy" 复制解析后的值 | 部分 | B7：Copy 按钮复制插值后的值（同 JS，短暂显示勾）；无 secret 眼睛：按 D10 环境 secret 值不在文件中，无可遮罩对象 |
| EV-178 | 悬停提示 · 未定义变量 "Add to" 作用域切换 | utils/codemirror/addToScopeSwitcher.js | 选择添加到的作用域，"Secret" 勾选，无环境时 "No X selected" + "Create One"/"Create"（行内新建环境） | 部分 | B20："Add to" 作用域切换 + "No X selected"/"Create One"/"Create" 行内新建环境同 JS；无 "Secret" 勾选（D10/D37） |
| EV-179 | VariableScopeList / VariableScopeIcon | components/VariableScopeList, VariableScopeIcon | 作用域选择列表（图标+标签，选中态）；禁用作用域行内 "Enter environment name" 新建环境 | 部分 | B20：作用域列表（图标+标签+选中态）与 "Enter environment name" 行内新建在悬停卡片与 secret 表单中实现；SetAsVariablePopover 未做 |
| EV-180 | 敏感警告 · "Save as a secret variable" 表单 | SensitiveWarningPopover/SecretVariableForm | 标签 "Name"/"Value"/"Save to"，保存后 toast `Secret "X" created` | 部分 | B20：secret_popover.rs 表单 "Name"/"Value"/"Save to"（环境/全局），保存后 toast `Secret "X" created`；按 D37 值写入 .env、变量值为 {{process.env.NAME}} |

## Notes

1. **全局环境整体缺失**（EV-003/005/006/142~150）：Rust 只有脚本运行期的 `global_env`，没有工作区级全局环境文件的读写。需要先在 `crates/files` 定义存储格式（与 JS 工作区一致），再做 UI。范围大，建议单独一批。
2. **Secrets 编辑**（EV-076/087/094）：Rust 把 secret 当只读名称列表；JS 有独立 Secrets Tab、遮罩值、"Mark as secret"。secret 值存储位置（JS 存本机加密存储）需要用户决定 Rust 如何存。
3. **CodeMirror 能力**（EV-086/171~178）：变量着色、{{ 补全、悬停提示与行内编辑在 egui 里要自己写 `layouter`（LayoutJob 着色）+ 悬停检测 + 弹层，工作量大，建议作为共享编辑器组件统一做，环境表、请求编辑器都复用。
4. **虚拟化表格 + 拖拽排序 + 列宽调整 + 排序循环**（EV-080~082）：egui `Grid` 不支持；需改用 `egui_extras::TableBuilder` 或自绘，拖拽行需自管指针状态。
5. **ColorPicker 色带滑块**（EV-065）：egui 没有渐变滑块，需自绘；且 Rust 文件解析当前忽略 `color:` 行，需先在 crate 支持读写颜色。
6. **数据类型**（EV-088）：`bruno_files::Field` 没有 dataType，需扩展格式与解析。
7. **页面形态差异**：JS 用特殊 Tab（"Environments"/"Global Environments"），Rust 用 Overview 页里的区块 + 独立 "Manage .env files" 模态（EV-027/141）。是否改成 Tab、是否保留 Rust 的独立模态，需要用户决定。
8. **Rust 特有元素**："Reload from disk"、"Deactivate environment"、"Local" 来源列、"System variables" 白名单、新建时选择扩展名 (.bru/.yml/.yaml)（EV-038/074/099/170/041）。复刻时保留还是删除需要决定。
9. **toast**：JS 大量操作有成功/失败 toast，Rust 只在出错时显示红字。需要一个全局 toast 组件。
10. **多选与键盘**（EV-052~057）：egui 能做，但 Cmd 与 Ctrl 的平台差异、"焦点在列表内才生效" 需要自己维护焦点范围。
11. **B4 返工（评审后）**：.env 解析按 dotenv 16 逐行语义重写（线性；跳过无法解析的行、多行引号值、`KEY:value` 须有空格；与 node 差分对拍一致）；集合环境按 localeCompare 近似排序（忽略大小写与拉丁重音、数字自然序），全局环境保持 readdir 字节序；无法解析的全局环境不列出，全局环境只在页面/下拉可见时或窗口重新获得焦点时扫描（另有慢速兜底间隔）；导出变量保持文件中顺序（secret 穿插原位）；重命名父环境时若子环境有未保存草稿则拒绝，子环境 extends 改写失败时仍完成重命名并提示。已接受差异：导入颜色只保留十六进制（不接受 CSS 颜色名、rgb()、hsl()）。
