# 08 · Misc 区域 UI 清单（JS → Rust Native 对照）

范围：AI、API Spec、OpenAPI 同步、Mock Server、导入/导出/分享、集合格式与迁移 YML、文档、集合 App、打开集合模态框，以及其余未分配给其他组的顶层组件。JS 来源相对 packages/bruno-app/src/components（ui/、providers/、utils/ 另注）；Rust 位置相对 native/src。区域列方括号内为功能分组。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| MS-001 | [打开集合模态框] Open collection 模态框 + 左侧菜单标题 "Open collection" | OpenCollectionModal/components/ModalShell, sidebar/ModalMenu | 统一入口：菜单分页面（Recents/Choose folder/Import file or URL/My computer/Git），Esc/背景点击关闭，记住上次页面 | 部分 | app.rs choose() 仅弹 rfd 原生选目录 "Open Bruno collection"；无模态框/分页；B14：见 SH-152：有 Open collection 弹窗（Recents / Choose folder / Import file or URL / Sources › Git，记住上次页面）；无 My computer；B15：加 My computer 与 Locations 页；Import / Git 仍为独立弹窗 |
| MS-002 | [打开集合模态框] 菜单项 "Recents" | sidebar/pages.js, RecentsPage | 列出最近在工作区添加/移除的集合，可勾选后打开 | 已有 | app/chrome.rs "My Workspace" 下拉列出 prefs.selections 中打开过的集合；B14：点击加入侧栏；无多选/时间；B14：见 SH-153：Recents 列表可勾选多个后 "Open" |
| MS-003 | [打开集合模态框] Recents 主按钮 "Open a collection folder…" | RecentsPage, ChooseFolderHint | 跳到 Choose folder 并直接弹系统选目录 | 已有 | 等价于 "Open collection…"（rfd pick_folder）；B14：Recents 与 Choose folder 页的主按钮 "Open a collection folder…" 直接弹系统选目录 |
| MS-004 | [打开集合模态框] Recents 空状态 "No Recent collections here.." + "Choose folder" + "Start with a sample collection" | RecentsPage | 无最近记录时提示，提供选目录/示例集合 | 已有 | B14：空状态 "No Recent collections here.."、"Start with a sample collection" 文字与 "Choose folder" 按钮 |
| MS-005 | [打开集合模态框] Recents 错误态 "Recents isn’t available" + "Try again" | RecentsPage | 读取失败时重试 | 缺失 | B24 复查：Recents 仍同步读自偏好文件，没有失败路径，"Recents isn’t available"/"Try again" 无从出现（D46②） |
| MS-006 | [打开集合模态框] 菜单项 "Choose folder" 页（拖放区 "Drop Bruno collection folders here"） | ChooseFolderPage, components/DropZone | 拖入或选择文件夹，扫描其中含 opencollection.yml / bruno.json 的集合 | 已有 | 仅 rfd 单选目录；无拖放、无子目录扫描；B15：同 SH-154 |
| MS-007 | [打开集合模态框] 链接 "choose folders" | ChooseFolderPage | 多选文件夹的系统对话框 | 已有 | rfd pick_folder 只能单选；B15：rfd pick_folders 多选后搜索 |
| MS-008 | [打开集合模态框] 空状态 "No collections found in this folder" | ChooseFolderPage, components/EmptyState | 所选目录无集合时提示 | 已有 | native 打开非集合目录时走扫描错误；B15：搜索结果为空列表时 "No collections found in this folder"；其他情况按 folder-results 的提示 |
| MS-009 | [打开集合模态框] 全局拖放覆盖层 "Drop to open" | components/DropOverlay | 模态框上拖入文件夹即打开 | 已有 | egui 需处理 dropped_files；B15：B15b 遮罩 "Drop to open"；放下的文件夹走搜索，文件交给 Import |
| MS-010 | [打开集合模态框] 菜单项 "Import file or URL"（标题 "Import"） | sidebar/pages.js, ImportPage | 导入外部格式集合的入口页 | 部分 | B12：Import 页为独立模态框（transfer/ui.rs ImportPage），入口为菜单/侧栏 "Import collection…" 与 Cmd/Ctrl+O，不在 Open collection 模态框分页内 |
| MS-011 | [打开集合模态框] 文本框 "Paste a URL or raw JSON/YAML" | ImportPage | 粘贴 URL 或原始 JSON/YAML，Enter 导入（Shift+Enter 换行），粘贴到空框自动导入 | 已有 | B12：transfer/ui.rs；Enter 导入、Shift+Enter 换行、粘贴到空框自动导入；URL 用 reqwest 拉取 |
| MS-012 | [打开集合模态框] 提示 "Enter to import" / 加载转圈 | ImportPage | 有内容时显示 Enter 提示，加载中只读 | 已有 | B12：transfer/ui.rs ImportPage::hint + spinner |
| MS-013 | [打开集合模态框] ZIP URL 警告 "Bruno collection (.zip) from a URL · not supported yet…" | ImportPage | URL 指向 zip 时提示先下载再拖入 | 已有 | B12：detect::is_zip_url |
| MS-014 | [打开集合模态框] 拖放区 "Drop anywhere to import"（Postman · Insomnia · OpenAPI · WSDL · OpenCollection · Bruno）+ 快捷键提示 | ImportPage, DropZone | 拖入导入文件 | 已有 | B12：模态框打开时接收拖放文件（egui dropped_files），文案与快捷键提示同 JS |
| MS-015 | [打开集合模态框] 链接按钮 "select files" | ImportPage | 多选文件 (.json/.yaml/.yml/.wsdl/.zip/xml) | 已有 | B12：rfd 多选 + 扩展名过滤；B15d：多个文件进入 Bulk Import（MS-059），ZIP 与其他文件混选、多个 ZIP 的报错同 JS |
| MS-016 | [打开集合模态框] 外链 "Migrating from other tools?" | ImportPage | 打开导入文档网页 | 已有 | B12：系统浏览器打开文档页 |
| MS-017 | [打开集合模态框] 菜单分组 "Sources" / 菜单项 "My computer" | sidebar/pages.js, MyComputerPage | 扫描默认目录和工作区目录下所有集合 | 已有 | B15：同 SH-157 |
| MS-018 | [打开集合模态框] My computer 副标题状态 + "Manage" 链接 | MyComputerPage/MyComputerSubtitle | 显示扫描状态/错误，跳到 Locations 子页 | 已有 | B15：副标题 "Searching N locations…" / "Collections found in N locations ·" + "Manage"（工作区算一个位置，同 countSearchLocations） |
| MS-019 | [打开集合模态框] 图标按钮 "Rescan locations" | MyComputerSubtitle | 重新扫描 | 已有 | B15：⟳ "Rescan locations"，扫描中禁用 |
| MS-020 | [打开集合模态框] 横幅 "Showing collections from default and workspace folders" + "Manage locations" + Dismiss | MyComputerPage/SearchLocationsBanner | 引导添加搜索目录，可关闭 | 已有 | B15：同 SH-157 |
| MS-021 | [打开集合模态框] My computer 主按钮 "Open a collection folder…" | MyComputerPage | 同 Recents | 已有 | 同 rfd 选目录；B15："Open a collection folder…"（悬停 "Select a Bruno collection folder manually (快捷键)"）进入 Choose folder 并弹多选 |
| MS-022 | [打开集合模态框] My computer 错误态 "Collection discovery isn’t available" + "Try again" | MyComputerPage | 扫描失败重试 | 已有 | B22："Collection discovery isn’t available" + "Open a collection folder…" + "Try again"（扫描线程失败且无结果时显示，Try again 重扫），同 JS |
| MS-023 | [打开集合模态框] My computer 空状态 "No collections found on this computer" + "Manage search locations" + "Import it" | MyComputerPage | 无结果时引导 | 已有 | B15："No collections found on this computer"、"Bruno searched N locations. …"、"Open a collection folder…"、"Manage search locations"、"Have a .yml, .zip or a Postman export? Import it" |
| MS-024 | [打开集合模态框] 子页 "Locations"：开关 "Search my whole computer" | LocationsPage | 尽力全盘搜索开关 | 已有 | B22：Locations 顶部卡片 "Search my whole computer" / "A best-effort search of your whole computer." + 开关，保存到偏好（search_whole_computer），开启后加入主目录与系统根目录（计为 1 个位置、不在列表中列出），重扫；测试中不扫全盘 |
| MS-025 | [打开集合模态框] "Search locations" 列表 + 帮助图标 "What Bruno skips" | LocationsPage | 列出搜索目录，tooltip 说明跳过的目录 | 已有 | B15：同 SH-158，ⓘ 悬停为 SKIPS_TEXT；B15c：所列跳过项（系统与隐藏目录、依赖缓存、网络盘、iCloud Drive/OneDrive/Dropbox）扫描时确实跳过，差异见 SH-157（扫描差异按 D25） |
| MS-026 | [打开集合模态框] 按钮 "Add folder" | LocationsPage | 添加搜索目录（系统对话框） | 已有 | B15："+ Add folder"：rfd 选目录，已存在的不重复，加入后已扫描过则重扫 |
| MS-027 | [打开集合模态框] 行删除按钮 "Stop looking in {path}" | LocationsPage/LocationRow | 移除搜索目录 | 已有 | B15：用户目录行 × "Stop looking in {path}" |
| MS-028 | [打开集合模态框] 目录状态标签 Scanning… / No access / Not found / Not scanned | utils/search-locations.js | 每个搜索目录的扫描状态 | 已有 | B15："Scanning…" / "No access" / "Not found" / "N found" / "Not scanned"，工作区行取最显著的状态并合计数量 |
| MS-029 | [打开集合模态框] 菜单项 "Git"（标题 "Clone from Git"，tab "From Git repo URL"） | GitPage, GitPageTabs | 在模态框内克隆 Git 仓库集合 | 已有 | B21：Git 页为内联克隆表单（标题 "Clone from Git"）；只有一个 tab，JS 此时也不显示 "From Git repo URL" 头；B22 复核 |
| MS-030 | [打开集合模态框] 集合列表搜索框 "Search collections" + "Clear search" | components/CollectionList | 过滤扫描到的集合 | 已有 | B15c：搜索框 "Search {n} collections" + ✕ "Clear search"，按名称/路径过滤；无匹配时 "No collection matches “q”"；B22 复核 |
| MS-031 | [打开集合模态框] 复选框 "Select all" + 每行复选框 "Select {name}" | CollectionList, CollectionListRow | 多选集合 | 已有 | B15c："Select all"（含半选）+ 每行复选框（B22：无障碍名 "Select {name}"）；B22：点击整行（含名称与路径）切换勾选，Shift+点击从上次点击行勾选一段（rangeAnchorKey）；↑/↓ 在行间移动焦点（滚到看不见的行），复选框上 Space 勾选、Enter 打开该行（同 CollectionListRow handleKeyDown） |
| MS-032 | [打开集合模态框] 行按钮 "Open"（aria "Open {name}"） | CollectionListRow | 直接打开单个集合 | 已有 | B15c：行按钮 "Open"（悬停 "Open {name}"），已打开的显示 "Opened"；B22 复核 |
| MS-033 | [打开集合模态框] 列表内 "Choose folder" 按钮 | CollectionList | 列表头/空态再选目录 | 已有 | B15c：列表头与无匹配空态的 "Choose folder"（rfd 选目录后重新搜索）；B22 复核 |
| MS-034 | [打开集合模态框] 底栏 "Cancel" / "Open {n} collection(s)" | CollectionList | 批量打开所选集合 | 已有 | B15c：底栏 "Cancel" / "Open {n} collection(s)"（未勾选时禁用），批量打开；B22 复核 |
| MS-035 | [打开集合模态框] 提示条 Note 动作 "Import it" / "Open workspace" / "Open as workspace" / "Add to search locations" + Dismiss | components/Note, ModalShell | 拖入的是导出文件/工作区/新目录时给出对应动作 | 部分 | B15：Open collection 弹窗提示条：拖入工作区文件夹时 "Open workspace"（打开并切换），其他文件夹提示不是集合，✕ Dismiss；无 "Import it"、"Open as workspace"、"Add to search locations"（Rust 无文件夹搜索与 My computer） |
| MS-036 | [打开集合模态框] 页头 "Back" / "Close" 图标按钮 | components/PageHeader | 子页返回、关闭模态框 | 已有 | B15：子页头 "←"（悬停 "Back"）与 ✕ "Close"；B22 复核 |
| MS-037 | [打开集合模态框] 忙碌遮罩 "Opening…" + "Cancel" | components/BusyOverlay | 打开中可取消 | 部分 | native 扫描中禁用 UI（file_pending/scan），无取消按钮 |
| MS-038 | [打开集合模态框] 快捷键 importCollection（Cmd/Ctrl+O 组合） | providers/Hotkeys/keyMappings.js, ModalShell | 直接打开 Import 页 | 已有 | B12：Cmd/Ctrl+O 打开 Import 页（openCollection 仍打开目录） |
| MS-039 | [导入集合] "Import Collection" 模态框 | Sidebar/ImportCollectionLocation | 单个导入源解析后选择保存位置 | 已有 | B12：transfer/ui.rs Location |
| MS-040 | [导入集合] 只读 "Name"（集合名） | ImportCollectionLocation | 显示从源文件解析出的集合名 | 已有 | B12：detect::collection_name |
| MS-041 | [导入集合] "Location" 输入框 + 帮助 tooltip + "Browse" | ImportCollectionLocation | 选择保存目录（只读输入，点击即浏览） | 已有 | B12：点击空输入框或 Browse 弹 rfd 选目录；默认取 Preferences 默认位置 |
| MS-042 | [导入集合] "Options" 菜单 → "Show file format" / "Hide file format" | Sidebar/ImportSettings/ImportOptionsMenu | 显示/隐藏文件格式选择 | 已有 | B12 |
| MS-043 | [导入集合] "File Format" 下拉：OpenCollection (YAML) / BRU Format (.bru) + 帮助 | ImportCollectionLocation | 选择导入后存储格式 | 已有 | B12：write.rs FileFormat（yml 默认） |
| MS-044 | [导入集合] "Folder arrangement" 下拉：Tags / Paths（OpenAPI） | ImportSettings/FolderArrangementOption | OpenAPI 导入按 tag 或路径分组 | 已有 | B12：openapi.rs group_by tags/path |
| MS-045 | [导入集合] 开关 "Check for Spec Updates"（Swagger2 禁用并提示） | ImportSettings/CheckForSpecUpdatesOption | 导入后建立 OpenAPI 同步 | 已有 | B12：开关与 Swagger2 禁用同 JS，开启时写 brunoConfig.openapi；B18：导入后本地规范路径改存为相对集合的路径，并按 JS 保存规范文件、lastSyncDate 与 specHash（openapi_sync::engine::after_import），导入的集合即进入 OpenAPI 同步 |
| MS-046 | [导入集合] 折叠区（Advanced）切换按钮 | ImportSettings/ImportAdvancedSection | 展开高级导入设置 | 已有 | B12 |
| MS-047 | [导入集合] "Naming requests" 下拉：Summary / OperationId / Description / Path | ImportSettings/RequestNameSourceOption | OpenAPI 请求命名来源 | 已有 | B12：Summary → OperationId → Description → Path 回退 |
| MS-048 | [导入集合] 开关 "Inherit authentication from collection folder" | ImportSettings/AuthPlacementOption | OpenAPI 认证放置方式 | 已有 | B12：auth_placement request/collection |
| MS-049 | [导入集合] 开关 "Preserve scripts"（"Import Postman scripts without translating them."） | ImportCollectionLocation | Postman 导入时不翻译脚本 | 已有 | B12 |
| MS-050 | [导入集合] 按钮 "Import" / "Cancel" | ImportCollectionLocation | 执行导入；失败 toast "Failed to import the collection…" | 已有 | B12：后台线程导入，成功后打开集合；有问题时 toast "Imported with issues" |
| MS-051 | [导入集合] 导入源：Bruno 导出 JSON | utils/importers (bruno), ImportHandoff | 转换 Bruno JSON 导出 | 部分 | B12：detect::bruno_collection + write.rs（经 bruno_files 校验写盘）；gRPC / WebSocket 请求不导入（列为 issue） |
| MS-052 | [导入集合] 导入源：Bruno 集合 ZIP | importCollectionFromZip | 解压 zip 集合 | 已有 | B12：自带 zip 读写（flate2/crc32fast 由 lock 提升为直接依赖），拒绝 ../绝对路径/符号链接/加密/超大条目 |
| MS-053 | [导入集合] 导入源：Postman Collection v2.x | utils/importers postman | 转换 Postman 集合（含脚本翻译） | 部分 | B12：postman.rs v2.0/v2.1 全量移植并跑 JS fixture；脚本 pm.*→bru.* 用正则表（JS AST 翻译未移植）；Postman v3 未支持 |
| MS-054 | [导入集合] 导入源：Insomnia | utils/importers insomnia | 转换 Insomnia 导出 | 已有 | B12：insomnia.rs v4/v5 + 环境 |
| MS-055 | [导入集合] 导入源：OpenAPI 3.x / Swagger 2.0（JSON/YAML/URL） | utils/importers openapi | 转换 OpenAPI 规范 | 部分 | B12：openapi.rs OpenAPI 3.x / Swagger 2.0，JSON/YAML/URL；高级 schema 组合（not/enum 交集/discriminator 深层）简化，71 个 JS fixture 差异列于 transfer/fixtures/js_golden_known.txt |
| MS-056 | [导入集合] 导入源：WSDL | utils/importers wsdl | 从 WSDL 生成 SOAP 请求 | 部分 | B12：识别 WSDL，提示 "WSDL import is not supported in Bruno Native yet" |
| MS-057 | [导入集合] 导入源：OpenCollection 单文件 YAML | utils/importers opencollection | 导入单文件 YAML 集合 | 已有 | B12：write_opencollection（yml 校验后原样写，bru 转换） |
| MS-058 | [导入集合] 导入源：工作区 ZIP | ImportHandoff → WorkspaceSidebar/ImportWorkspace | 识别为工作区包并转交工作区导入 | 已有 | B12：识别工作区文件并报错提示，无工作区导入；B15：选择或拖入的 ZIP 先判断是否工作区导出（wsops::workspace_in，同 isWorkspaceExport：≤20 MiB、workspace.yml ≤1 MiB 且有效），是则关闭导入页并打开 Import Workspace，文件已选好 |
| MS-059 | [导入集合] "Bulk Import" 模态框（多文件） | Sidebar/BulkImportCollectionLocation | 一次导入多个集合及环境 | 部分 | B15d：多个集合文件（拖放、选择、Open collection 模态框的 Import）打开 "Bulk Import" 模态框（transfer/bulk.rs + ui.rs bulk_dialog）；读不出/不认识的文件跳过并 toast "x isn’t a valid collection, so it was skipped."，全不认识时 "No valid collections found in the selected files"；逐个导入到同一位置，重名按 "{name} 1/2…" 改名（对已打开集合与本批，忽略大小写）。与 JS 不同：WSDL 文件被跳过（Rust 无 WSDL 导入）；转换失败的集合显示为失败行（D27） |
| MS-060 | [导入集合] Bulk：Collections 选择列表（搜索/全选/单选） | BulkImportCollectionLocation + SelectionList | 选择要导入的集合 | 部分 | B15d：Collections 标题 + 数量、"Search Collections"（fast-fuzzy 同 gRPC 方法搜索，按名称与文件名）、"Select all"（只作用于搜索结果，半选态）、行复选框 + 文件名、已选在前、"No collections found"/"No matching collections found"、"x of n selected"；取消最后一个 OpenAPI/可同步文件时重置 OpenAPI 设置/关闭 Check for Spec Updates。R3 复核：搜索用与 PR-081 相同的 fast-fuzzy 自行实现，未与 fast-fuzzy 对照 |
| MS-061 | [导入集合] Bulk：Environments 选择列表 | BulkImportCollectionLocation + SelectionList | 选择要导入的环境 | 已有 | B15d：此控件在 JS 中也从不显示：JS 只在 importData.type 为 'bulk' 时渲染 Environments 列表，而当前 JS 没有任何来源产生 'bulk'（readImportFiles 只产生 'multiple'）；Rust 同样不显示，行为一致（无可见控件） |
| MS-062 | [导入集合] Bulk："Environment Assignment" 单选 Global Environment / Duplicate Across Collections | BulkImportCollectionLocation | 环境导入为全局或复制到每个集合 | 已有 | B15d：此控件在 JS 中也从不显示：Environment Assignment 只在无来源的 'bulk' 类型下渲染（见 MS-061）；Rust 同样不显示，行为一致（无可见控件） |
| MS-063 | [导入集合] Bulk：Location 输入 "Select a location to save the collection" + "Browse" | BulkImportCollectionLocation | 保存目录 | 已有 | B15d：Location 标签、输入框 placeholder "Select a location to save the collection"、"Browse"；"Location is required"/"must be 500 characters or less"（点 Import 后显示）；同 JS 每次点击输入框都打开目录选择，取消选择时保留原值 |
| MS-064 | [导入集合] Bulk："File Format" 下拉 | BulkImportCollectionLocation | 同单个导入 | 已有 | B15d：左下 "Options ▾" → "Show file format"/"Hide file format"，File Format 下拉 OpenCollection (YAML) / BRU Format (.bru)（默认 yml）+ 说明提示 |
| MS-065 | [导入集合] Bulk：折叠区 "OpenAPI Import configuration" | BulkImportCollectionLocation | 批量 OpenAPI 设置（分组/同步/命名/认证） | 已有 | B15d：有 OpenAPI 文件时显示折叠区 "OpenAPI Import configuration"：Folder arrangement、Check for Spec Updates（Swagger 2.0 文案与 "Swagger 2.0 specs are not supported in OpenAPI sync." 注释）、Naming requests、Inherit authentication；未选 OpenAPI 文件时禁用；只对选中的 OpenAPI 3 文件写 openapi 同步配置 |
| MS-066 | [导入集合] Bulk：进度 "Importing Collections (n)" + 每行状态（加载/成功/失败）+ "(x/n failed)" | BulkImportCollectionLocation | 显示逐个导入结果 | 已有 | B15d：开始后显示 Location 只读框、"Importing Collections (n)" 与红色 "(x/n failed)"，每行 加载/✓/✕ + 改名后的名称；全部结束 toast "Import completed. x collections imported successfully, y failed." 并打开导入的集合（Rust 在全部结束后一次打开，JS 每个结束时打开）；有问题（跳过/警告）的集合在全部结束时汇总为一个 toast "Imported with issues: {n} item(s) skipped, {m} warning(s)" + "Open DevTools console to see which items failed and why."，并在 Dev Tools 控制台按集合记 "Import: {name} — skipped N item(s), M warning(s)" 与每条 "[path] message"（同 JS showImportIssuesToast + addLog；JS 在转换后、写盘前报告）（全部结束后一次打开，按 D27） |
| MS-067 | [导入集合] Bulk：行按钮 "See error" → "Error Details" 模态框 + "Copy" | BulkImportCollectionLocation | 查看/复制失败详情 | 已有 | B15d：失败行 "See error" → "Error Details" 模态框（红色错误 "Error …"）；成功但有问题的行显示 "{n} item(s) skipped" + "Copy"（复制 `[SEVERITY] path — message`，toast "Copied to clipboard"）；"Error Details" 只能用 Escape 或 ✕ 关闭，点外部不关闭（同 JS disableCloseOnOutsideClick） |
| MS-068 | [导入集合] Bulk：按钮 "Import" → "Close" | BulkImportCollectionLocation | 开始导入/完成关闭 | 已有 | B15d："Import"（未选集合时禁用）→ 开始后只剩 "Close"（隐藏 Cancel）；导入进行中 Close/✕ 不可用（同 Rust 单个导入，JS 可随时关闭，D27） |
| MS-069 | [导入集合] "Install packages" 模态框（Postman 依赖报告） | Sidebar/PostmanPackageReport | 导入后列出脚本用到的 npm 包 | 已有 | B12：包检测已移植（postman.rs package_report，跑 JS fixture），无 UI；B15：npminstall.rs + app/install_packages.rs：Postman 导入后按 packageReport（导入结果 Written.packages）有可处理项时弹 "Install packages"（同 hasActionable） |
| MS-070 | [导入集合] "Packages used in scripts" 列表 + "Or install manually" + 复制命令按钮 | PostmanPackageReport | 显示并复制 npm install 命令 | 部分 | B15："Packages used in scripts" + 数量 + 说明、包列表、"Or install manually" 与 `npm install --save …`（只含通过 isValidNpmPackageName 的名字，B15c 起同 JS 只认 ASCII）+ 复制按钮（1.5 秒显示 ✓）。缺：安装成功后的 Developer Mode 提示段与 "Switch to Developer Mode" 按钮（D26），复制失败时无 "Could not copy to clipboard" 提示 |
| MS-071 | [导入集合] 按钮 Install / "Installing…" / "Done" + "Skip" | PostmanPackageReport | 在集合目录执行 npm install | 部分 | B15："Install N packages" / "Installing…" / "Done" + "Skip"（显示条件同 JS）；只在用户点击后于后台线程运行，同 runNpmInstall：按 NVM_BIN/FNM_MULTISHELL_PATH/PATH 找 node 与 npm-cli.js（跳过相对 PATH 项），`node npm-cli.js install --save …`（不经 shell，Node 目录放在 PATH 前），工作目录为集合，5 分钟超时，输出保留最后 1 MiB；失败文案（NPM_NOT_FOUND/TIMEOUT/SPAWN_*、exit code）与日志末尾 1200 字同 JS；B15c：同 waitForShellEnv，非 Windows 上先读登录 shell 的 PATH（`$SHELL -l -c` 固定脚本，10 秒超时，只读一次）放在进程 PATH 前，从 Finder 启动也能找到 Homebrew/nvm 的 node；npm 在独立进程组中运行，超时、Cancel、关闭弹窗或退出应用都结束 npm 及其子进程（Windows 用 taskkill /T，未在 Windows 上验证）；运行中显示 Cancel、不显示 Skip（JS 可 Skip 让 npm 在后台继续，D26）；测试用脚本代替 npm，不运行 npm。R3 复核：运行中不能 Skip（D26 记录的差异，QA 测试 app/b15c_qa_tests.rs:335 仍忽略）；Windows 上结束 npm 子进程未在 Windows 上验证 |
| MS-072 | [导入集合] 按钮 "Switch to Developer Mode"（两处提示） | PostmanPackageReport | 切换脚本沙箱到开发者模式 | 部分 | B24：安装完成后同 JS：集合未开模块时显示 "External modules require Developer Mode"、Safe Mode 说明、信任提示与 "Switch to Developer Mode"（打开该集合的 "Collection modules" 开关，toast "Developer Mode enabled" / "Failed to switch sandbox mode"），已开时显示 "This collection runs in Developer Mode - …"；仅依赖 Node 内置库（fs 等）的那一处不显示按钮：Collection modules 只加载本地 CommonJS/JSON 与 node_modules，提供不了 Node 内置库（D52） |
| MS-073 | [导入集合] "Not supported in Bruno" 包列表 | PostmanPackageReport | 列出不支持的模块 | 已有 | B15："Not supported in Bruno" + 数量 + 说明与列表 |
| MS-074 | [导入集合] WelcomeModal 卡片 "Import Collection" | WelcomeModal/GetStartedStep | 首次启动入口 | 已有 | B15：WelcomeModal 最后一步 "Import Collection" 卡片打开 Import 页 |
| MS-075 | [导出 / 分享] "Share Collection" 模态框（入口：集合行菜单、集合 Overview、工作区集合列表） | ShareCollection | 选择导出格式 | 部分 | B12：transfer/ui.rs Share；入口仅集合行菜单 "Share"（无 Overview/工作区列表入口）；B14：工作区概览卡片 ⋯ 也有 "Share"；集合 Overview 仍无入口 |
| MS-076 | [导出 / 分享] OpenCollection 外链说明 | ShareCollection | 打开 opencollection.com | 已有 | B12 |
| MS-077 | [导出 / 分享] 格式卡片 "Bruno Collection (ZIP)" + "Recommended" 徽标 | ShareCollection | 导出为文件夹结构的 zip | 已有 | B12：zip 跳过 .git/node_modules；按 D14 不打包任何层级的 .env / .env.* 文件（JS 会打包） |
| MS-078 | [导出 / 分享] 格式卡片 "Single File (YAML)" | ShareCollection | 导出为单个 OpenCollection yml | 已有 | B12：export::opencollection 单文件 YAML |
| MS-079 | [导出 / 分享] 格式卡片 "Postman"（"Export for Postman"） | ShareCollection | 选择后进入 Export to Postman | 已有 | B12 |
| MS-080 | [导出 / 分享] 不可导出提示 "Note: {types} requests in this collection will not be exported" | ShareCollection | Postman 不支持的请求类型（gRPC/WS 等）提示 | 已有 | B12：gRPC/WebSocket 列入提示 |
| MS-081 | [导出 / 分享] 按钮 "Proceed" / "Exporting..." | ShareCollection | 执行导出，toast 成功/失败 | 已有 | B12 |
| MS-082 | [导出 / 分享] "Export to Postman" 模态框 | ExportCollection/ExportToPostman | Postman 导出参数 | 已有 | B12：postman_export.rs v2.1 |
| MS-083 | [导出 / 分享] Export to Postman："Name" 输入 | ExportToPostman | 导出文件名 | 已有 | B12：默认 sanitize(name)，后缀 .json |
| MS-084 | [导出 / 分享] Export to Postman："Location" 输入 + "Browse" | ExportToPostman | 导出目录 | 已有 | B12 |
| MS-085 | [导出 / 分享] Export to Postman：复选框 "Preserve scripts"（"Export Bruno scripts without translating them."） | ExportToPostman | 不翻译脚本 | 已有 | B12：未勾选时 bru.*→pm.* 反向正则表翻译 |
| MS-086 | [导出 / 分享] Export to Postman：Options 下拉 "Show Advanced Options" / "Hide Advanced Options" | ExportToPostman | 切换高级选项 | 已有 | B12 |
| MS-087 | [导出 / 分享] Export to Postman：确认 "Export" / 文件存在时 "Replace" | ExportToPostman | 写出文件或覆盖 | 已有 | B12：文件存在时按钮变红 "Replace"，确认后覆盖 |
| MS-088 | [导出 / 分享] "Generate Documentation" 模态框 | Sidebar/Collections/Collection/GenerateDocumentation | 生成集合 HTML 文档 | 已有 | B12：docs.rs，HTML 写盘后用系统浏览器打开（D3） |
| MS-089 | [导出 / 分享] 文档生成：折叠 "Advanced" | GenerateDocumentation/Advanced | 展开高级选项 | 已有 | B12 |
| MS-090 | [导出 / 分享] 文档生成："Requests to include" 单选 All requests / Filter by Tags + tooltip | GenerateDocumentation/Advanced | 按标签过滤请求 | 已有 | B12 |
| MS-091 | [导出 / 分享] 文档生成：Include Tags / Exclude Tags 输入 | IncludeExcludeTags（复用） | 标签过滤 | 已有 | B22：改用 Runner 的 IncludeExcludeTags（runner/tagpicker.rs）：两列 TagPicker、建议下拉、chip 删除与校验信息同 JS（RS-105..108） |
| MS-092 | [导出 / 分享] 文档生成："Include Git repo URL" 开关 "Show" | GenerateDocumentation/Advanced | 文档中加入仓库链接 | 已有 | B12：git remote 去凭据 |
| MS-093 | [导出 / 分享] 文档生成：环境选择列表 + "Select All" | GenerateDocumentation/EnvironmentSelectionList | 选择要包含的环境 | 已有 | B12：默认全不选，同 JS |
| MS-094 | [导出 / 分享] 文档生成：按钮 "Generate" / "Loading..." / "Cancel"；集合丢失时 "Close" | GenerateDocumentation | 生成 HTML，toast 结果 | 部分 | B12：Generate / Loading... / Cancel；集合丢失时的 "Close" 状态未做 |
| MS-095 | [集合文件格式 / 迁移到 YML] 读取 .yml（opencollection.yml）与 .bru 集合 | app.rs is_yaml_collection, workspace.rs | 两种格式都能打开、浏览、编辑 | 已有 | native/src/app.rs:902, workspace.rs |
| MS-096 | [集合文件格式 / 迁移到 YML] 新建请求按集合格式选择扩展名 | app.rs:622, grpc/mod.rs:213, env_editor.rs | 保存新请求/环境时 yml 或 bru 跟随集合 | 已有 |  |
| MS-097 | [集合文件格式 / 迁移到 YML] 新建集合 "File Format" 下拉（Options 内） | Sidebar/CreateCollection | 新建集合时选 yml / bru | 已有 | native 无新建集合；B15：同 SH-144：Options 内 File Format 下拉，默认 yml |
| MS-098 | [集合文件格式 / 迁移到 YML] 另存临时请求时新建集合的 "File Format" 下拉 | SaveTransientRequest | 同上 | 已有 | B24：Save Request 行内新建集合的 "File Format" 下拉（同 SH-191），默认 OpenCollection (YAML)，新集合按所选格式写请求文件 |
| MS-099 | [集合文件格式 / 迁移到 YML] 头部药丸按钮 "Migrate to YML" + Dismiss（入口） | RequestTabs/CollectionHeader | bru 集合显示迁移入口，可永久关闭 | 已有 | B22：bru 集合的集合栏显示药丸 "Migrate to YML" + ✕ Dismiss（按集合路径记入偏好 migrate_pill_dismissed，永久隐藏）；Overview 另有 "Migration" 区与 "Convert to YML" |
| MS-100 | [集合文件格式 / 迁移到 YML] "Migrate to YML format" 模态框 + "What will happen" 说明 | MigrateCollectionToYmlModal | 说明转换内容 | 部分 | B22：标题 "Migrate to YML format"、说明与 "What will happen:" 四条同 JS；转换由 Rust 的 yml 写入器完成，字节排版与 JS 不同、未知块拒绝迁移（D44） |
| MS-101 | [集合文件格式 / 迁移到 YML] 加载中提示 "Waiting for the collection to finish loading…" | MigrateCollectionToYmlModal | 集合未加载完禁止迁移 | 已有 | B22：集合扫描未完成时显示 "Waiting for the collection to finish loading before migration can start…" 并禁用 Migrate |
| MS-102 | [集合文件格式 / 迁移到 YML] "Backup" 区 + 按钮 "Export Collection" / "Exporting…" | MigrateCollectionToYmlModal | 迁移前导出 zip 备份 | 部分 | B22："Backup" 区 + "Export Collection" / "Exporting…"：选保存位置后后台打 ZIP（同 Share 的导出），toast "Collection backup exported" / "Failed to export backup: …"。差异：ZIP 不含 .env（D14，用户选择）也不含符号链接（D24），JS 的备份 ZIP 两者都含 |
| MS-103 | [集合文件格式 / 迁移到 YML] 按钮 "Migrate" / 运行中 "Cancel" / "Cancelling…" + 进度条 | MigrateCollectionToYmlModal | 执行/取消迁移（取消会回滚） | 部分 | B22：Migrate 后显示进度条与阶段（"Converting files"/"Writing yml files"/"Removing bru files"）、"Cancel"/"Cancelling…"；后台线程，原子写入，原 .bru 先复制到备份目录再删除，取消/失败/线程 panic 都回滚（恢复的文件保留原权限，恢复不了的原文件保留其 .yml 并报告）；结束 toast 同 JS 并重新加载为 yml 集合，打开的标签按 tabPathMap 换到 .yml 重新打开（取消/失败时原样），其他工作区里同一集合的副本一并重载。运行中关窗口会等迁移结束再关；有保存/移动等文件操作进行中时拒绝开始；写入前记下恢复标记，崩溃/断电后下次打开该集合时从备份还原。差异见 D44（字节排版、未知块拒绝、标签不关闭） |
| MS-104 | [集合文件格式 / 迁移到 YML] "Unsaved changes" 模态框（"Hold on.."） | MigrateCollectionToYmlModal | 迁移前存在未保存草稿时拦截 | 已有 | B22："Unsaved changes" / "Hold on.."，说明句与最多 5 条 "Request:/Folder:/Collection:/Environment: <名称>"（同 renderDraftLabel），其余 "...N additional item(s) not shown"；其他工作区里同一集合副本的草稿也列出（后缀 "(workspace …)"），一并保存或丢弃 |
| MS-105 | [集合文件格式 / 迁移到 YML] 未保存临时请求列表 + 行按钮 "Save" | MigrateCollectionToYmlModal | 临时请求需逐个保存 | 已有 | B22：未保存临时请求逐行列出，行按钮 "Save" 打开保存弹窗（B24 起为 Save Request 弹窗），全部保存前不能继续 |
| MS-106 | [集合文件格式 / 迁移到 YML] 按钮 "Discard All" / "Back" / "Save and Migrate" / "Save All and Migrate" / "Saving…" | MigrateCollectionToYmlModal | 处理草稿后继续迁移 | 部分 | B22："Discard All" / "Back" / "Save and Migrate"（多个时 "Save All and Migrate"），有临时请求时禁用并悬停 "Save transient requests individually first"，同 JS；Save All 前同 JS 检查环境草稿的变量名，有非法名时 toast "Cannot save environment \"…\": invalid variable name(s) — …" 并停在本页；保存在 UI 线程同步完成，没有 "Saving…" 状态；保存失败停在本页 |
| MS-107 | [文档] 集合文档预览（Markdown 渲染） | Documentation/DocsEditor, MarkDown, ui/RichTextEditor | tiptap 只读渲染 GFM（标题/列表/表格/代码块/任务列表/链接/HTML） | 部分 | P0 复核：markdown.rs 渲染 GFM 的标题、列表与任务列表、表格、代码块（Copy code、语言）、链接、引用、分隔线（同 ST-029）；不渲染原始 HTML 与图片（无网页内核，同 D3） |
| MS-108 | [文档] 请求级 Docs 标签页 | Documentation（RequestPane docs tab） | 每个请求的文档查看/编辑 | 部分 | B24 复查：editor.rs Docs 子标签（Markdown 编辑/预览、Edit/Preview 切换、双击预览编辑），B23 起带 Markdown 工具栏（D50）；与 JS 不同：没有富文本（所见即所得）编辑态，只有 Markdown 源码编辑（D50） |
| MS-109 | [文档] 文件夹 Docs | Documentation（FolderSettings） | 文件夹文档 | 部分 | B24 复查：folder.rs FolderTab::Docs（预览双击编辑、编辑态 Markdown 编辑器与工具栏、Save/Cancel）；与 JS 不同：没有富文本（所见即所得）编辑态，只有 Markdown 源码编辑（D50） |
| MS-110 | [文档] 按钮 "Edit" / "Preview" 切换 | Documentation/DocsAction | 进入/退出编辑 | 部分 | 集合 Overview 有 "Edit documentation" 链接与 "Preview" 链接（settings.rs） |
| MS-111 | [文档] 双击预览进入编辑 | DocsEditor handleDoubleClick, MarkDown onDoubleClick | 双击文档区域开始编辑 | 已有 | B24 复查：请求、文件夹、集合 Docs 预览双击进入编辑（editor::docs_editor、folder.rs、collection.rs） |
| MS-112 | [文档] 模式切换 "Rich Text" / "Markdown" | components/ModeSwitch | 富文本与源码切换 | 部分 | 只有 Markdown 源码编辑（editor::code "Markdown"） |
| MS-113 | [文档] Markdown 源码编辑器（gfm 模式 CodeMirror） | DocsEditor CodeEditor | 编辑 Markdown 源码 | 部分 | egui 多行 TextEdit，无语法高亮 |
| MS-114 | [文档] 保存 Ctrl/Cmd+S | DocsEditor editorProps | 编辑器内保存 | 已有 | settings.rs consume_key(COMMAND,S) |
| MS-115 | [文档] 工具栏 标题下拉 Normal / Heading 1–6 | ui/RichTextEditor/utils/editorToolbarConfig.js | 设置段落级别 | 部分 | B23：段落下拉，改写 Markdown 源码，见 RQ-131（D50） |
| MS-116 | [文档] 工具栏 "Bold" | editorToolbarConfig | 加粗 | 部分 | B23：Bold（**），改写 Markdown 源码，见 RQ-131（D50） |
| MS-117 | [文档] 工具栏 "Italic" | editorToolbarConfig | 斜体 | 部分 | B23：Italic（*），改写 Markdown 源码，见 RQ-131（D50） |
| MS-118 | [文档] 工具栏 "Strikethrough" | editorToolbarConfig | 删除线 | 部分 | B23：Strikethrough（~~），改写 Markdown 源码，见 RQ-131（D50） |
| MS-119 | [文档] 工具栏 "Link" | editorToolbarConfig | 插入/编辑链接 | 部分 | B23：Link 浮层，改写 Markdown 源码，见 RQ-131（D50） |
| MS-120 | [文档] 工具栏 "Bullet list" | editorToolbarConfig | 无序列表 | 部分 | B23：Bullet list（- ），改写 Markdown 源码，见 RQ-131（D50） |
| MS-121 | [文档] 工具栏 "Numbered list" | editorToolbarConfig | 有序列表 | 部分 | B23：Numbered list（1. 2. …），改写 Markdown 源码，见 RQ-131（D50） |
| MS-122 | [文档] 工具栏 "Task list" | editorToolbarConfig | 任务列表（预览中复选框可点） | 部分 | B23：Task list（- [ ] ；预览中复选框不可点），改写 Markdown 源码，见 RQ-131（D50） |
| MS-123 | [文档] 工具栏 "Table" | editorToolbarConfig | 插入 3x3 表格 | 部分 | B23：Table 插入 3×3，改写 Markdown 源码，见 RQ-131（D50） |
| MS-124 | [文档] 工具栏 "Inline code" | editorToolbarConfig | 行内代码 | 部分 | B23：Inline code（`），改写 Markdown 源码，见 RQ-131（D50） |
| MS-125 | [文档] 工具栏 "Code block" | editorToolbarConfig | 代码块 | 部分 | B23：Code block（```），改写 Markdown 源码，见 RQ-131（D50） |
| MS-126 | [文档] 工具栏 "Quote" | editorToolbarConfig | 引用 | 部分 | B23：Quote（> ），改写 Markdown 源码，见 RQ-131（D50） |
| MS-127 | [文档] 工具栏 "Undo" / "Redo" | editorToolbarConfig | 撤销/重做 | 部分 | B23：Undo / Redo 按钮（编辑器自身的撤销记录），改写 Markdown 源码，见 RQ-131（D50） |
| MS-128 | [文档] 工具栏溢出 "More formatting options" | EditorToolbar, useToolbarOverflow | 窄宽度时收纳按钮 | 部分 | B23："…" "More formatting options" 溢出菜单（按可用宽度估算），改写 Markdown 源码，见 RQ-131（D50） |
| MS-129 | [文档] 表格菜单 "Table options"：Delete table / Add row above / Add row below / Delete row / Add column left / Add column right / Delete column | ui/RichTextEditor/components/EditorTableMenu | 表格增删行列 | 部分 | B23："Table" 菜单（同 RQ-132），改写 Markdown 源码，见 RQ-131（D50） |
| MS-130 | [文档] 链接悬浮卡（打开 URL、编辑、取消链接、复制） | EditorLinkPopover | 悬停链接时的操作 | 部分 | B24：预览中悬停链接显示悬浮卡（链接地址，可点打开，仅 http(s) 同 isHttpUrl；"Copy link" 复制并 toast "Link copied to clipboard"；移到卡片上保持，离开 200 ms 后关闭），即 JS 只读预览的样子；"Edit link"/"Remove link" 只属于富文本编辑态，Rust 无所见即所得编辑器（D50），编辑链接用工具栏 Link 浮层 |
| MS-131 | [文档] 链接编辑弹窗 "Text"（"Text to display"）/ "URL"（"https://example.com"） | EditorLinkEditPopover | 编辑链接文本与地址 | 部分 | B23：链接浮层 Text / URL，改写 Markdown 源码，见 RQ-131（D50） |
| MS-132 | [文档] 代码块 "Copy code" 按钮 + 语言标签 | extensions/EditorCodeBlock | 复制代码块 | 部分 | B24：预览代码块右上角 "Copy code" 按钮（复制块内文本，2 秒内显示勾号），同 JS 只读预览；语言下拉只在富文本编辑态出现（JS isEditable），Rust 无富文本编辑器（D50），不做 |
| MS-133 | [文档] 空文档占位 | Documentation | 无文档时的空状态 | 部分 | native "No collection documentation yet." |
| MS-134 | [Changelog / Deprecation] Changelog 特殊标签页（升级后自动打开） | ChangelogTab, providers/App/useChangelogOnUpdate | 渲染内置 CHANGELOG.md，链接可跳到 Preferences | 缺失 | B24 复查：仍跳过：没有内置 CHANGELOG 内容与升级检测，做静态页无内容可显示 |
| MS-135 | [Changelog / Deprecation] DeprecationWarning 横幅（"… will be removed in v3.0.0" + "this post" + support 邮箱） | DeprecationWarning | 弃用功能提示 | 缺失 | B24 复查：仍跳过：JS 无引用，没有弃用功能可提示 |
| MS-136 | [文件模式 / 文件选择器 / 通用小组件] 文件视图模式按钮 "File view"（入口） | RequestTabs/CollectionHeader | 切换集合到原始文件编辑模式 | 部分 | B21（RQ-042）：入口在集合设置菜单 "Switch to File Mode"/"Switch to Code Mode"，不是集合头的视图模式按钮；B22 复核 |
| MS-137 | [文件模式 / 文件选择器 / 通用小组件] FileEditor 原始文件编辑器（js/json/text） | FileEditor, FileEditor/CodeEditor | 直接编辑集合中的非请求文件 | 部分 | B21（RQ-042）：File Mode 下请求标签显示 .bru/.yml 纯文本编辑；集合中的非请求文件（js/json/text）不能在此打开；B22 复核 |
| MS-138 | [文件模式 / 文件选择器 / 通用小组件] FileEditor 保存图标（软盘，有改动时高亮）+ Ctrl+S | FileEditor | 保存文件 | 已有 | B21（RQ-042）：FileEditor 保存图标（有改动时高亮）+ Ctrl/Cmd+S，文本读不成请求时拒绝保存；B22 复核 |
| MS-139 | [文件模式 / 文件选择器 / 通用小组件] FilePickerEditor 按钮 "Select File" / "Select Files"（label/icon/labelAndIcon） | FilePickerEditor | 选择单个/多个文件（相对集合路径） | 部分 | uploads/editor.rs "Choose…" + "File path" 输入；B22 复核：native 上传走授权模型（D 系列 uploads），不改 |
| MS-140 | [文件模式 / 文件选择器 / 通用小组件] 已选文件显示（文件名 / "{n} file(s) selected"）+ 点击重新选择 | FilePickerEditor | 显示已选文件 | 部分 | native 显示路径与 "Not authorized" |
| MS-141 | [文件模式 / 文件选择器 / 通用小组件] 清除按钮 "Remove file" | FilePickerEditor | 清空选择 | 部分 | native 行删除 "×"/"Revoke" |
| MS-142 | [文件模式 / 文件选择器 / 通用小组件] 缺失文件警告图标 + tooltip "The file above is not in the given directory, please upload it again." | FilePickerEditor | 文件不存在时警告 | 缺失 | B24 复查：仍跳过：native 的文件路径来自授权列表，不判断"文件不在给定目录"，无此警告 |
| MS-143 | [文件模式 / 文件选择器 / 通用小组件] TagPicker 标签输入（回车添加） | TagPicker | 输入标签 | 已有 | B6：Runner 的 TagPicker（runner/tagpicker.rs），Enter 添加；B22：文档生成也用它 |
| MS-144 | [文件模式 / 文件选择器 / 通用小组件] TagPicker 建议下拉（↑↓ 选择） | TagPicker | 已有标签自动补全 | 已有 | B6：建议下拉，上下键选择、Enter 添加；B22 复核 |
| MS-145 | [文件模式 / 文件选择器 / 通用小组件] TagPicker 标签 chip 删除 "Remove {tag}" | TagPicker | 移除标签 | 已有 | B6：chip 上 X，悬停 "Remove {tag}"；B22 复核 |
| MS-146 | [文件模式 / 文件选择器 / 通用小组件] SelectionList 搜索框 "Search {title}" | SelectionList | 过滤列表项 | 已有 | B15d：Bulk Import 的 SelectionList 搜索框 "Search Collections"，无匹配 "No matching collections found"；B22 复核 |
| MS-147 | [文件模式 / 文件选择器 / 通用小组件] SelectionList "Select all"（含半选）+ 项复选框 | SelectionList, SelectionFooter | 批量勾选 | 已有 | B15d："Select all"（含半选）+ 每项复选框；B22 复核 |
| MS-148 | [文件模式 / 文件选择器 / 通用小组件] TypeToConfirmDeleteModal：说明 + 名称/路径卡片 + 警告文字 | TypeToConfirmDeleteModal | 删除集合/工作区文件夹前确认 | 部分 | B15：type_to_confirm（app/workspace_files.rs）：标题、"Are you sure you want to delete "名称"? It goes to the trash."（JS 为 "permanently delete"，按 D22）、名称/路径卡片、警告文字、"Type delete to confirm"（大小写不限）、Delete（未输入时禁用，回车也可）/Cancel；用于 Delete Workspace 与 Delete Collection，两者都移到回收站、Windows 上禁用（D22）。R3 复核：确认按钮没有 JS 的 "Deleting..." 进行中状态（Rust 在界面线程里同步移动）；警告文字与 JS 不同（按 D22 改为回收站说法）；回收站：Linux 按 freedesktop 规范（~/.local/share/Trash，先建 .trashinfo 占名，DeletionDate 用本地时间（localtime_r）），macOS 移到 ~/.Trash（Finder 无法 "放回原处"），改名用 renameat2(RENAME_NOREPLACE) / renamex_np(RENAME_EXCL)，绝不覆盖回收站里已有的同名项（被占用时换下一个编号；只有"不存在"才算空名，读取出错即报错）；只在同一磁盘内移动，跨盘或 Windows（无回收站接口，不新增依赖）在关闭任何东西之前就拒绝，工作区留在列表、集合保持打开、文件夹保留；Windows 上 Delete 菜单项禁用并显示提示；绝不永久删除；额外拒绝根目录、包含主目录或默认工作区的文件夹、内含其他已打开工作区的文件夹；任一工作区（当前或已切走的）有未保存内容时拒绝，工作区文档编辑中也算；文件夹内的集合在所有工作区中关闭 |
| MS-149 | [文件模式 / 文件选择器 / 通用小组件] TypeToConfirmDeleteModal：输入框 "Type delete to confirm" | TypeToConfirmDeleteModal | 输入 delete 才能启用删除 | 已有 | B15："Type delete to confirm"，输入 delete（大小写不限）才启用 Delete，回车也可；B22 复核 |
| MS-150 | [文件模式 / 文件选择器 / 通用小组件] TypeToConfirmDeleteModal：按钮 "Delete" / "Deleting..." / "Cancel" | TypeToConfirmDeleteModal | 执行删除 | 部分 | B15："Delete"/"Cancel"；删除很快，没有 JS 的 "Deleting..." 进行中状态；B22 复核 |
| MS-151 | [文件模式 / 文件选择器 / 通用小组件] SkippedPathsWarning 文本 "{n} … were skipped because their config could not be read." | SkippedPathsWarning | 扫描/克隆时跳过损坏集合的警告 | 已有 | B22：克隆后扫描跳过损坏集合时显示 ⚠ "{n} collections were skipped because their config could not be read."，同 JS |
| MS-152 | [文件模式 / 文件选择器 / 通用小组件] SkippedPathsWarning 按钮 "View Details" / "Hide Details" + 路径列表 | SkippedPathsWarning | 展开跳过的路径 | 已有 | B22："View Details"/"Hide Details" 切换跳过的路径列表 |
| MS-153 | [集合 App] 视图切换按钮 "Request view" / "App view"（入口） | RequestTabs/CollectionHeader | 请求与 App 视图切换 | 缺失 | 入口在 CollectionHeader |
| MS-154 | [集合 App] "New App" 模态框："Name" 输入 + "Create" | Sidebar/NewApp | 新建 App 文件 | 缺失 |  |
| MS-155 | [集合 App] App 工具栏标题 "App - {name}" | CollectionApp | 显示当前 App | 缺失 |  |
| MS-156 | [集合 App] 切换按钮 "Code" / "Preview" | CollectionApp | 编辑 HTML/JS 与预览 | 缺失 |  |
| MS-157 | [集合 App] App 代码编辑器（htmlmixed）+ 保存 | CollectionApp CodeEditor | 编辑 App 源码 | 缺失 |  |
| MS-158 | [集合 App] App 预览 webview | AppWebviewPane | 在 webview 中渲染 App | 缺失 | 需要 webview |
| MS-159 | [集合 App] 加载/错误态 "Loading app…" / "App failed to load" | AppWebviewPane, EmptyAppState | 加载提示 | 缺失 |  |
| MS-160 | [集合 App] 空状态 "Add app code" / "Learn more" | EmptyAppState | 无代码时引导 | 缺失 |  |
| MS-161 | [集合 App] bru.ctx 桥（listRequests / runRequest / submitRequest / variables / response / tests 事件） | CollectionApp | App 内调用请求与变量 | 缺失 |  |
| MS-162 | [集合 App] 后台保活（切换标签不销毁 webview） | AppPreviewKeepAlive | 保持 App 状态 | 缺失 |  |
| MS-163 | [AI 助手] AIAssist 触发按钮（标题随类型：Generate Tests / Generate Pre-Request Script / Generate Post-Response Script / Generate Documentation / Generate App） | AIAssist | 打开生成弹窗；需 Preferences 开启 AI | 缺失 | cloud/AI |
| MS-164 | [AI 助手] AIAssist 输入框 "Describe what you want to generate..." | AIAssist | 输入提示词，Enter 生成、Shift+Enter 换行 | 缺失 | cloud/AI |
| MS-165 | [AI 助手] AIAssist 建议 chip（tests: Status 200/JSON body/Headers/Response time；pre-request: Auth header/Timestamp/Random ID；post-response: Save token/Save id/Log response；docs: Overview/Request/Examples/Errors；app: Send button/Form for body/Response viewer/Test results/Request list/Dashboard/Form runner/Variables panel） | AIAssist SUGGESTIONS | 一键用预设提示词生成 | 缺失 | cloud/AI |
| MS-166 | [AI 助手] AIAssist 按钮 "Generate" / "Generating..." / "Stop" | AIAssist | 流式生成与中止 | 缺失 | cloud/AI |
| MS-167 | [AI 助手] AIAssist 预览 "Preview · replaces current …" + "Back" + "Apply" | AIAssist | 预览后替换当前脚本/文档/App | 缺失 | cloud/AI |
| MS-168 | [AI 助手] AIAssist 关闭按钮 "Close" | AIAssist | 关闭弹窗 | 缺失 | cloud/AI |
| MS-169 | [AI 助手] SettingsAiAssist（集合/文件夹设置的 Script、Tests、Docs 标签中挂载） | SettingsAiAssist | 按当前标签决定生成类型并写回 | 缺失 | cloud/AI |
| MS-170 | [AI 助手] 头部按钮 "AI Assistant"（入口） | RequestTabs/CollectionHeader | 打开/关闭 AI 侧栏 | 缺失 | cloud/AI；入口在 CollectionHeader |
| MS-171 | [AI 助手] AI 侧栏拖拽宽度 "Resize AI sidebar" | AiChatSidebar | 调整宽度 | 缺失 | cloud/AI |
| MS-172 | [AI 助手] 侧栏头 "AI Assistant" + "Close" | AiChatSidebar | 关闭侧栏 | 缺失 | cloud/AI |
| MS-173 | [AI 助手] 会话切换下拉 "Switch chat"（"{method} · {name}"） | AiChatSidebar | 在各请求会话间切换 | 缺失 | cloud/AI |
| MS-174 | [AI 助手] 按钮 "New Session" | AiChatSidebar | 新建会话 | 缺失 | cloud/AI |
| MS-175 | [AI 助手] 按钮 "History" + 历史弹层（"No past conversations"、点击恢复、"Delete conversation"） | AiChatSidebar | 管理历史会话 | 缺失 | cloud/AI |
| MS-176 | [AI 助手] 按钮 "Open in new window" / "Dock to sidebar" + 弹出窗口 "AI Assistant" | AiChatSidebar, Popout, PopoutWindow | 侧栏弹出为独立窗口 | 缺失 | cloud/AI；egui 需多视口 |
| MS-177 | [AI 助手] 空状态 "Ask me to generate or modify code, tests, scripts, and docs." + "Try asking:" 建议 chip（按 App/Tests/Script/Docs 类型） | AiChatSidebar, constants.js | 点选预设提问 | 缺失 | cloud/AI |
| MS-178 | [AI 助手] 消息流（用户/助手、"Thinking…"、"Working…"、"Cancelled"、错误块） | AiChatSidebar | 展示对话与状态 | 缺失 | cloud/AI |
| MS-179 | [AI 助手] 处理阶段指示 Sending request / AI is thinking / Generating response / Preparing changes | AiChatSidebar constants | 显示进度阶段 | 缺失 | cloud/AI |
| MS-180 | [AI 助手] 助手代码块 "Copy" | AiChatSidebar/AssistantCodeBlock | 复制代码 | 缺失 | cloud/AI |
| MS-181 | [AI 助手] DiffView "Dismiss changes" / "Apply changes" | AiChatSidebar/DiffView | 拒绝/应用 AI 改动 | 缺失 | cloud/AI |
| MS-182 | [AI 助手] DiffView "Expand up" / "Expand down" + "Show (n)" / "Hide" | AiChatSidebar/DiffView | 展开上下文与折叠 diff | 缺失 | cloud/AI |
| MS-183 | [AI 助手] 无模型提示 "No AI models available. Configure a provider and enable models in Preferences > AI." | AiChatSidebar | 未配置时提示 | 缺失 | cloud/AI |
| MS-184 | [AI 助手] 输入框（占位随类型，如 "Describe the tests you want..." / "Ask to modify or add tests..."） | AiChatSidebar PLACEHOLDER_BY_TYPE | 输入提问 | 缺失 | cloud/AI |
| MS-185 | [AI 助手] 模型选择下拉（Default: Auto + 各 provider 分组，显示 Responses API/倍率） | AiChatSidebar modelMenuItems | 选择模型 | 缺失 | cloud/AI |
| MS-186 | [AI 助手] 按钮 "Send" / "Stop" | AiChatSidebar | 发送（Enter）或中止 | 缺失 | cloud/AI |
| MS-187 | [API Spec] 侧栏分区 "API Specs" + "+" 菜单 "Add new API Spec" | Sidebar/Sections/ApiSpecsSection | 分区入口 | 已有 | B22：侧栏分区 "API Specs"（Mock Servers 上方，可调高度）+ "+" 菜单（悬停 "Add new API Spec"）；规范列表存在工作区 workspace.yml 的 specs: |
| MS-188 | [API Spec] 菜单项 "Create API Spec" | ApiSpecsSection | 打开创建模态框 | 已有 | B22：菜单项 "Create API Spec" 打开创建模态框 |
| MS-189 | [API Spec] 菜单项 "Open API Spec" | ApiSpecsSection | 打开已有规范文件 | 已有 | B22："Open API Spec"：rfd 选 .yaml/.yml/.json，校验扩展名与 OpenAPI 内容后加入工作区，toast 同 JS |
| MS-190 | [API Spec] 空状态 "No API Specs found." + "Open" 链接 | Sidebar/ApiSpecs | 无规范时引导 | 已有 | B22："No API Specs found." + 链接 "Open" + " API Spec." |
| MS-191 | [API Spec] 规范行（点击打开 API Spec 标签） | Sidebar/ApiSpecs/ApiSpecItem | 打开规范；非法文件 toast | 部分 | B22：点击行在主区打开规范页（非请求标签，D45）；扩展名不对时 toast INVALID_EXTENSION 文案 |
| MS-192 | [API Spec] 行菜单 "Generate Collection" | ApiSpecItem/getApiSpecMenuItems | 从规范生成集合（走导入流程） | 已有 | B22："Generate Collection"：把规范交给现有 OpenAPI 导入流程（Import Collection 对话框） |
| MS-193 | [API Spec] 行菜单 "Create Mock Server" | getApiSpecMenuItems | 基于规范建 Mock | 已有 | B24：API Spec 行菜单 "Create Mock Server" 打开 Create Mock Server，来源为 API Spec 且选中该规范（defaultSourceType spec + defaultApiSpecUid） |
| MS-194 | [API Spec] 行菜单 "Clone" → "Clone API Spec" 模态框（Name、Clone） | CloneApiSpec | 复制规范 | 已有 | B22："Clone API Spec"（Name、Clone），同目录写新文件并加入工作区，toast "API Spec cloned" |
| MS-195 | [API Spec] 行菜单 "Rename" → "Rename API Spec" 模态框（Name、Rename） | RenameApiSpec | 重命名 | 已有 | B22："Rename API Spec"（Name、Rename），只改 workspace.yml 条目的名称，文件名不变（同 JS renameApiSpecInWorkspace），toast "API Spec renamed" |
| MS-196 | [API Spec] 行菜单 "Reveal in Finder / Show in Folder" | getRevealInFolderLabel | 在文件管理器中显示 | 已有 | B22：按平台 "Reveal in Finder"/"Reveal in File Explorer"/"Reveal in File Manager"（同其他行菜单的 reveal_label） |
| MS-197 | [API Spec] 行菜单 "Remove" → "Remove API Spec" 确认 | RemoveApiSpec | 从工作区移除 | 已有 | B22："Remove API Spec" 确认（信息卡、说明），只从工作区移除，toast "API Spec removed from workspace" |
| MS-198 | [API Spec] 行菜单 "Delete" → "Delete API Spec" 确认 | DeleteApiSpec | 删除文件 | 部分 | B22："Delete API Spec" 确认后删除文件；按 D22 移到回收站（Windows 上禁用），JS 为永久删除；同 assertKnownApiSpec 只删工作区列出的规范；条目指向文件夹、链接或设备时拒绝（D45⑧），文件已不在时只移出列表（同 JS rm force） |
| MS-199 | [API Spec] "Create API Spec" 模态框："Source" 单选 Blank Spec / Bruno Collection / Spec URL | Sidebar/ApiSpecs/CreateApiSpec | 选择规范来源 | 部分 | B22：Source 单选 Blank Spec / Spec URL；"Bruno Collection" 不显示（需 OpenAPI 导出器，D45④） |
| MS-200 | [API Spec] Create：集合来源分段 From workspace / From filesystem | CreateApiSpec/CollectionSourceFields | 选择集合来源 | 缺失 | B22：跳过：集合来源需要把集合导出为 OpenAPI，native 未移植导出器（D45） |
| MS-201 | [API Spec] Create：下拉 "Choose a collection" | CollectionSourceFields | 选工作区集合 | 缺失 | B22：同 MS-200（D45） |
| MS-202 | [API Spec] Create：输入 "Select collection folder" + "Browse" | CollectionSourceFields | 选磁盘集合目录 | 缺失 | B22：同 MS-200（D45） |
| MS-203 | [API Spec] Create："Environment" 下拉 | CollectionSourceFields | 生成时使用的环境 | 缺失 | B22：同 MS-200（D45） |
| MS-204 | [API Spec] Create：URL 输入 "https://api.example.com/openapi.json" | CreateApiSpec/UrlSourceField | 从 URL 拉取规范 | 已有 | B22：URL 输入（占位同 JS），按 Preferences 的网络设置后台拉取，"Fetching specification…"，错误显示在表单 |
| MS-205 | [API Spec] Create："Name" 输入 + "Location" + "Browse" | CreateApiSpec, SpecLocationField | 规范名与存放目录 | 已有 | B22："Name" + 扩展名、"Location" + "Browse"（默认工作区下 apispec 目录），名称/目录校验 |
| MS-206 | [API Spec] Create：警告横幅 + 按钮 "Create" | ApiSpecWarnings, CreateApiSpec | 创建；跳过文件提示 | 部分 | B22："Create" 写入并打开规范，toast "ApiSpec created"；警告横幅只用于集合来源（未做），不显示 |
| MS-207 | [API Spec] API Spec 标签页：YAML 代码编辑器 | ApiSpecTab, ApiSpecPanel/SpecViewer | 编辑规范源码 | 部分 | B22：左侧代码编辑器编辑规范源码，脏标记、关闭时 "Unsaved changes" 确认（Don't Save/Cancel/Save）；外部改动在窗口获得焦点时、页面显示时每 3 秒、否则每 30 秒读入（代替 apiSpecsWatcher，D45⑦），未保存草稿保留；无 YAML 语法着色 |
| MS-208 | [API Spec] API Spec 标签页：保存图标（软盘） | SpecViewer | 保存规范 | 部分 | B22：保存图标（软盘，有改动时高亮）+ Ctrl/Cmd+S，原子写入，toast "Saved API spec successfully!" / "Error saving file"；只在文件仍是草稿开始时的内容时替换，否则提示已在磁盘上改动、不写，再存一次才覆盖（JS 直接覆盖，D45⑦）；链接写穿到目标文件，链接保留 |
| MS-209 | [API Spec] API Spec 标签页：可拖拽分隔条 | SpecViewer dragbar | 调整左右宽度（按标签记忆） | 已有 | B22：可拖拽分隔条（左右最小 300/450），双击恢复对半，宽度按规范记忆 |
| MS-210 | [API Spec] API Spec 标签页：Swagger UI 预览（含 "Generating preview…"、解析错误、超时） | ApiSpecPanel/Renderers/Swagger | 右侧渲染交互文档 | 部分 | B22：没有网页引擎（D3），右侧改为只读大纲（info 标题与版本、servers 的 URL 与说明、按路径列出 method 与 summary），解析错误显示 JS 的 SPEC_PREVIEW_ERRORS 文案；按文件版本缓存，超过 64 KB 的规范在后台解析，期间显示 "Generating preview…"（D45） |
| MS-211 | [API Spec] Swagger 预览 "Try it out" 请求体序列化（File upload / Multipart form data 等） | Renderers/Swagger/serializeBody.js | 预览中发请求 | 缺失 | B22：跳过：依赖 Swagger UI 的 "Try it out"（D3） |
| MS-212 | [API Spec] 加载态 "Loading API spec..." | ApiSpecTab | 加载中 | 部分 | B22：读取在后台，读取中显示 "Loading API spec..."；读取失败显示错误；只读普通文件（跟随链接），超过 32 MB、文件夹、设备拒绝（D45⑨，JS 无上限） |
| MS-213 | [API Spec] OpenAPI 规范只读标签页（"Loading spec..."、"No spec file found. Sync your collection first."、"Showing spec file from {url}."） | OpenAPISpecTab | 查看同步集合的规范文件，本地缺失时远程获取 | 部分 | B18：openapi_sync/ui.rs SpecTab，三句文案同 JS；先读已存规范，缺失时按 sourceUrl 远程获取并显示 "Showing spec file from {url}."；JSON 缩进美化、YAML 原样。内容为只读代码文本，没有 JS SpecViewer 的左侧大纲/可调宽度（D30） |
| MS-214 | [OpenAPI 同步] 入口：头部 "OpenAPI" 图标 / 设置菜单项 "OpenAPI" | RequestTabs/CollectionHeader | 打开同步标签 | 已有 | B18：配置后集合栏出现 OpenAPI 图标（绘制 JS 的 OpenAPISync 图形），提示 "OpenAPI" / "OpenAPI Updates Available" / "OpenAPI Error" 并带警告/错误色小圆点；未配置时集合菜单有 "OpenAPI" 项（同 JS 仅未配置时显示） |
| MS-215 | [OpenAPI 同步] 连接页 "Connect to OpenAPI Spec" + 说明 | OpenAPISyncTab/ConnectSpecForm | 未配置时显示 | 已有 | B18：ConnectSpecForm 标题、两行说明、四条功能列表与 JS 相同 |
| MS-216 | [OpenAPI 同步] 来源标签 Workspace / URL / File | OpenAPISyncTab/SpecSourcePicker | 选择规范来源方式 | 已有 | B18：Workspace / URL / File 三个来源标签，切换清空输入与错误，提示文案同 JS |
| MS-217 | [OpenAPI 同步] URL 输入 "https://api.example.com/openapi.json" | SpecSourcePicker | 规范 URL | 已有 | B18：占位符同 JS；只有 http/https 可连接（isSpecSourceReady） |
| MS-218 | [OpenAPI 同步] 文件选择按钮 | SpecSourcePicker/SpecFilePicker | 选本地规范文件 | 已有 | B18：系统文件对话框（json/yaml/yml），选中后按 JS 校验（解析失败 "Failed to parse the file – ensure it is valid JSON or YAML"、非 3.x、Swagger 2.0 提示） |
| MS-219 | [OpenAPI 同步] 工作区规范下拉 | SpecSourcePicker/WorkspaceSpecSelect | 选工作区 API Spec | 已有 | B18：读取工作区 workspace.yml 的 specs 列表，无规范时禁用显示 "No API specs in this workspace"；不合规的规范选中时报错 |
| MS-220 | [OpenAPI 同步] 按钮 "Connect" | ConnectSpecForm | 建立同步，toast "OpenAPI sync connected" | 已有 | B18：URL 先校验是有效 3.x（"The URL does not point to a valid OpenAPI 3.x specification"），写入配置（groupBy tags 等默认值），集合已与规范一致时立即保存规范；toast "OpenAPI sync connected" |
| MS-221 | [OpenAPI 同步] 同步页标签 "Overview" / "Collection Changes"(计数) / "Spec Updates"(计数) | OpenAPISyncTab | 切换视图 | 已有 | B18：三个视图标签，后两个带计数 |
| MS-222 | [OpenAPI 同步] 头部：来源 URL/路径 + 复制按钮 "Copy URL"/"Copy path" + "Reveal in file manager" | OpenAPISyncHeader | 查看/复制来源 | 已有 | B18："Source URL:"/"Source File:"，URL 为链接、文件为在文件管理器中显示；复制按钮与 toast 同 JS |
| MS-223 | [OpenAPI 同步] 头部：按钮 "Check for updates" | OpenAPISyncHeader | 立即检查远端规范 | 部分 | B18：后台线程拉取（URL 带 cache-bust 参数与 no-cache 头，30 秒超时），检查中显示 "Checking…"；集合自带的来源在本机确认前不获取（先显示 "Allow and check"），集合外的本地文件除非在本应用选过否则拒绝，重定向最多 5 次（D31） |
| MS-224 | [OpenAPI 同步] 头部：按钮 "View spec" | OpenAPISyncHeader | 打开只读规范标签 | 已有 | B18：打开 "API Spec" 标签（每集合一个） |
| MS-225 | [OpenAPI 同步] 头部：更多菜单 "Edit connection settings" / "Disconnect Sync" | OpenAPISyncHeader | 设置或断开 | 已有 | B18：⋯ 菜单两项同 JS |
| MS-226 | [OpenAPI 同步] 头部状态 "Collection is up to date with the spec" / "…is not up to date…" + "Linked Collection:" | OpenAPISyncHeader | 同步状态 | 已有 | B18：状态图标与两句提示、"Linked Collection:" 同 JS 的 syncStatus 判定 |
| MS-227 | [OpenAPI 同步] Overview 摘要卡片 Total in Collection / In Sync with Spec / Changed in Collection / Spec Updates Pending（可点击跳转 + Help） | OverviewSection | 端点统计 | 已有 | B18：四张卡片、冲突计数、提示文案同 JS，数量非零的两张可点击跳转 |
| MS-228 | [OpenAPI 同步] Overview 按钮 "View Collection Changes" / "Review and Sync Collection" / "Go to Spec Updates" / "Update connection settings" | OverviewSection | 按状态引导下一步 | 部分 | B18：错误、首次同步、规范更新（含版本 vX → vY）、规范文件缺失、仅本地变更五种横幅与按钮同 JS 的判定顺序；另有 JS 没有的来源确认横幅 "Fetch this collection's OpenAPI spec on this computer?"（D31） |
| MS-229 | [OpenAPI 同步] Overview "Last Synced Spec Details"（Spec Version、Endpoints in Spec、Last Synced At、Folder Grouping、Request Naming、Auth Placement） | OverviewSection | 上次同步信息 | 已有 | B18：六项与 Auto-check 徽标、提示文案同 JS；时间用 moment fromNow 阈值，悬停显示 "MMMM D, YYYY at h:mm A" |
| MS-230 | [OpenAPI 同步] Collection Changes：分区 Modified / Deleted / Added in Collection（可展开端点行 + 可视化 diff） | CollectionStatusSection, EndpointChangeSection | 本地相对规范的变更 | 部分 | B18：三个分区与 "What's tracked" 说明同 JS，行可展开并在后台读取 diff；可视化 diff 为按区（Name/URL/Parameters/Headers/Authentication/Body/Docs，只显示有变化的区）左右两栏逐行标色，比 JS EndpointVisualDiff 的表格简化（D30） |
| MS-231 | [OpenAPI 同步] Collection Changes：行按钮 "Open" / "Reset" / "Restore" / "Delete" | CollectionStatusSection | 逐端点处理 | 部分 | B18：Open 在请求标签中打开文件；Reset/Restore/Delete 先确认再执行，toast 同 JS；集合有未保存的请求时 Reset/Restore/Delete 暂不执行并提示（D33） |
| MS-232 | [OpenAPI 同步] Collection Changes：批量 "Reset All" / "Restore All" / "Delete All" / "Revert All to Spec" | CollectionStatusSection | 批量处理 | 部分 | B18：三个批量按钮与 "Revert All to Spec"（重置+恢复+删除，值不保留）同 JS；集合有未保存的请求时批量操作暂不执行并提示（D33） |
| MS-233 | [OpenAPI 同步] Collection Changes：确认模态框 "Cancel" / "Confirm" + 空态/检查中态 | CollectionStatusSection | 确认破坏性操作 | 已有 | B18：确认框标题与消息同 useEndpointActions；空态 "No changes in collection"、"Waiting for initial sync"、"Cannot track collection changes"、检查中态同 JS |
| MS-234 | [OpenAPI 同步] Spec Updates："Review Changes" + 开关 "Preserve values" | SyncReviewPage | 同步时保留本地值 | 已有 | B18：开关默认开；切换时已展开行的 diff 重新读取 |
| MS-235 | [OpenAPI 同步] Spec Updates：按钮 "View Spec Diff" | SyncReviewPage | 打开 Spec Diff 模态框 | 已有 | B18：有文本 diff 时显示 |
| MS-236 | [OpenAPI 同步] Spec Updates：批量 "Skip All" / "Accept All" | SyncReviewPage | 批量决策 | 已有 | B18：对所有可决策端点（更新/新增/删除）设置决策，全选时高亮 |
| MS-237 | [OpenAPI 同步] Spec Updates：分区 Updated in Spec / New in Spec / Removed from Spec + "Conflict" 标记 | SyncReviewPage, ExpandableEndpointRow | 远端变更列表 | 已有 | B18：三个分区默认展开，折叠时显示冲突数；Conflict 标记与提示同 JS；分类按 categorizeEndpoints |
| MS-238 | [OpenAPI 同步] Spec Updates：行决策 "Keep Mine" / "Accept Spec" | ExpandableEndpointRow | 逐端点决策 | 已有 | B18：每分区按 JS 的文字（Keep Current/Update、Skip/Add、Keep/Delete）；冲突默认未决，其余默认接受 |
| MS-239 | [OpenAPI 同步] Spec Updates：应用按钮 "Sync Collection" / "Resolve n conflicts and sync" / "Restore Spec File" | SyncReviewPage | 执行同步 | 部分 | B18：未解决冲突时禁用并显示 "Resolve n conflict(s) and sync"；无端点变更时直接同步（更新规范文件）；toast "Collection synced successfully"；集合有未保存的请求时不同步并提示，写不出的项以 toast 提示（JS 只记日志）（D33） |
| MS-240 | [OpenAPI 同步] SpecStatusSection 错误/无更新态 + "Restore Spec File" + "Update connection settings" | SpecStatusSection | 异常与无更新处理 | 部分 | B18：文件不存在、获取/解析错误、规范无效、无更新、规范文件缺失时的 "Restore Spec File" 同 JS；Restore Spec File 同样在有未保存请求时等待（D33） |
| MS-241 | [OpenAPI 同步] "Confirm Sync" 模态框（分组可折叠 New endpoints to add / Endpoints to update / Endpoints to delete） | ConfirmSyncModal | 同步前确认 | 已有 | B18：七个分组（新增/更新/删除/保留本地/保留已删除/跳过新增/跳过更新）可折叠，同 ConfirmSyncModal |
| MS-242 | [OpenAPI 同步] Confirm Sync 按钮 "Cancel" / "Confirm & Sync Collection" / "Restore Spec File" | ConfirmSyncModal | 确认执行 | 部分 | B18：已同步时文案与按钮 "Restore Spec File" 同 JS；有未保存请求时 Confirm 不执行并提示（D33） |
| MS-243 | [OpenAPI 同步] "Spec Diff" 模态框（"Endpoint Changes:"、"Previous change"/"Next change"、左右栏 "Updated Spec"） | SpecDiffModal | 文本 diff 浏览 | 部分 | B18：Myers 行级 diff（上限 2000 处编辑，超出整体视为变更），并排显示、@@ 块头、"n of m changes" 与 Previous/Next 循环跳转并滚动到块；规范文件缺失时左栏为空并显示 JS 的说明；比 JS 的 diff 简化（D30⑤） |
| MS-244 | [OpenAPI 同步] "Connection Settings" 模态框："Spec Source" | ConnectionSettingsModal | 修改来源 | 已有 | B18：打开时按当前来源选中 URL / Workspace / File 标签；URL 变更时先校验 |
| MS-245 | [OpenAPI 同步] Connection Settings：开关 "Auto-check for updates" | ConnectionSettingsModal | 定时检查 | 部分 | B18：开启后按集合的间隔由轮询检查（JS useOpenAPISyncPolling：启动 10 秒后首查，之后每 5 分钟检查到期的集合），发现 specHash 变化即在集合栏图标显示更新点；集合自带的来源在本机确认一次前不轮询（D31） |
| MS-246 | [OpenAPI 同步] Connection Settings："Check interval" 5 / 15 / 30 / 60 min | ConnectionSettingsModal | 检查间隔 | 已有 | B18：四个间隔 |
| MS-247 | [OpenAPI 同步] Connection Settings：链接 "Disconnect sync" + "Cancel" / "Save" | ConnectionSettingsModal | 保存或断开 | 已有 | B18：保存写 bruno.json/opencollection.yml（只收允许的键并校验取值，错误文案同 JS），toast "Settings saved"/"Failed to save settings" |
| MS-248 | [OpenAPI 同步] "Disconnect Sync" 模态框 "Cancel" / "Disconnect" | DisconnectSyncModal | 确认断开 | 已有 | B18：两句说明同 JS；断开只删配置与已存规范，请求文件保留，同时关闭 API Spec 标签；toast "OpenAPI sync disconnected" |
| MS-249 | [Mock Server] 侧栏分区 "Mock Servers" + "Create mock server" | Sidebar/Sections/MockServersSection | 分区入口 | 已有 | B17：侧栏底部 "Mock Servers" 分区（标题可折叠）+ "+"（提示 "Create mock server"）打开 Create Mock Server；列出当前工作区 mocks/*.yml 的服务器，文件在磁盘上增删改约 1 秒内重读（替代 chokidar），运行中的服务器随文件更新路由，文件被删时停止 |
| MS-250 | [Mock Server] 空状态 "No mock servers yet." / "Use the + button to create one." | MockServer/Sidebar/MockServers | 无服务器时提示 | 已有 | B17：两行空状态文案同 JS |
| MS-251 | [Mock Server] 服务器行（点击开仪表盘）+ "Toggle mock responses" 展开 | MockServer/Sidebar/MockServers | 列出 Mock 响应 | 已有 | B17：行点击展开并打开仪表盘；chevron（"Toggle mock responses"）只展开；运行中绿点、响应数上标 |
| MS-252 | [Mock Server] 服务器行菜单 "Start Server"/"Starting..." / "Stop Server"/"Stopping..." | MockServers | 启停 | 部分 | B17："Start Server" / "Stop Server" / "Stopping..."；端口检查、集合须已打开、toast 文案同 JS；Rust 同步启动，没有 "Starting..." 状态 |
| MS-253 | [Mock Server] 服务器行菜单 "Rename" / "Clone" / "Settings" / "Delete" | MockServers | 管理服务器 | 已有 | B17：Rename / Clone / Settings / Delete（红色） |
| MS-254 | [Mock Server] 展开后空态 "No mock responses yet" | MockServers | 无响应 | 已有 | B17 |
| MS-255 | [Mock Server] Mock 响应行（点击开标签）+ 菜单 "Rename" / "Clone"/"Cloning..." / "Delete" | MockResponseSidebarItem | 管理响应；不支持的显示提示 | 部分 | B17：点击打开 Mock 响应页；菜单 Rename / Clone / Delete，不支持的路由只有 Delete、行不可点、悬停显示 "… · not supported in this version"；Clone 同步完成，无 "Cloning..." |
| MS-256 | [Mock Server] "Create Mock Server" / "Mock Server Settings" 模态框："Name" | CreateMockServerModal | 新建/编辑 | 已有 | B17：标题 "Create Mock Server" / "Mock Server Settings"；Name 必填、≤255、工作区内不分大小写重名报 "A mock server with this name already exists"；文件名按 sanitizeName，冲突加 " 2" |
| MS-257 | [Mock Server] Create Mock：Source 单选 Collection / API Spec / Standalone | CreateMockServerModal | 来源类型 | 已有 | B17：Collection（无打开集合时禁用）/ API Spec / Standalone；B24：API Spec 来源可用（MS-259），无集合有规范时默认选 API Spec（同 initialSourceType） |
| MS-258 | [Mock Server] Create Mock：Collection 下拉 "Select a collection"（"Loading collection…"） | CreateMockServerModal | 关联集合 | 已有 | B17：工作区已打开集合按名称排序；未打开集合时提示 "Open a collection in this workspace to link it here."；Rust 集合已在内存，无 "Loading collection…" 状态 |
| MS-259 | [Mock Server] Create Mock："API Spec" 下拉 "Select an API spec" + "Browse" / "Choose an API spec file…" | CreateMockServerModal/SpecSourceField | 关联规范 | 已有 | B24：Create Mock 的 "API Spec"：有规范时下拉 "Select an API spec" + 工作区规范（按名称排序，选中的外部文件按文件名列出）+ "Browse"（提示 "OpenAPI or Swagger file (.yaml, .yml, .json)."，系统对话框在后台线程，按 validateApiSpec 检查扩展名）；没有规范时 "Choose an API spec file…" + 提示；Create 前在后台读取并按 parseAndValidateApiSpec 校验，错误显示在字段下；勾选 "Sync mock responses with API spec" 时按 buildMockResponsesFromSpec（schema 生成正文）写入 mock 响应；spec 服务器可启动（D52）；B24 返工：规范的读取、校验与 mock 响应生成都在后台线程，$ref 链与 allOf 嵌套按迭代展开（不会栈溢出），过深时同 Bruno 的 RangeError 提示 "Maximum call stack size exceeded"，无限扇出的规范按步数与输出上限报错（D52），服务器照常创建、错误以 toast 显示；重复路由保留第一条（appendMockResponses） |
| MS-260 | [Mock Server] Create Mock：Standalone 说明 | CreateMockServerModal | 手动模式提示 | 已有 | B17 |
| MS-261 | [Mock Server] Create Mock：复选框 "Sync mock responses with collection examples" / "…with API spec" | CreateMockServerModal | 创建时同步响应 | 部分 | B17：集合来源创建时按 collectCollectionExamples 把示例复制为 Mock 响应（origin 记请求路径与示例名）；B24：API Spec 来源按 buildMockResponsesFromSpec 生成（MS-259）；示例按文件名顺序遍历，JS 按集合排序 |
| MS-262 | [Mock Server] Create Mock："Advanced settings" 折叠 → "Port" / "Response delay (ms)" + 自动端口提示 | CreateMockServerModal | 端口与延迟 | 已有 | B17：折叠时提示 "Bruno will pick the next available port automatically." 并在创建时自动选端口（suggestPort 连接探测）；展开后 Port 失焦检查范围与占用、Response delay 只收数字 |
| MS-263 | [Mock Server] Create Mock：按钮 "Create" / "Save" / 编辑时 "Delete" | CreateMockServerModal | 提交 | 已有 | B17：Create / Save，编辑时左下 "Delete" 转删除确认 |
| MS-264 | [Mock Server] "Clone Mock Server" 模态框（Name、Port、"Clone"） | CloneMockServerModal | 复制服务器 | 已有 | B17：Name 默认 "{name} copy"、Port 预填可用端口、重名与端口占用校验、"Clones mock responses and server settings."；复制设置与全部响应（新 uid）后打开新仪表盘 |
| MS-265 | [Mock Server] "Rename Mock Server" 模态框（Name、"Rename"） | RenameMockServerModal | 重命名 | 已有 | B17 |
| MS-266 | [Mock Server] "Delete Mock Server" 确认 | DeleteMockServerModal, MockConfirmModal | 删除 | 已有 | B17：先停服务器再删文件与 .backup 中的 v1 备份；API Spec 来源附注一句 |
| MS-267 | [Mock Server] 仪表盘：名称内联输入 "Mock server name" + 来源标签 | MockServerDashboard | 改名、查看来源 | 已有 | B17：名称内联输入失焦/回车保存（空或未变还原、重名 toast）；"Source: …" 与 "Path: …" |
| MS-268 | [Mock Server] 仪表盘：图标 "Mock server settings" | MockServerDashboard | 打开设置模态框 | 已有 | B17 |
| MS-269 | [Mock Server] 仪表盘：URL + "Copy mock server URL" | MockServerDashboard | 复制基址 | 部分 | B17：运行时显示 http://localhost:{port}，点击复制（无 1.5 秒对勾）；"N routes" / "M responses" |
| MS-270 | [Mock Server] 仪表盘："Delay (ms)" 输入 | MockServerDashboard | 全局延迟 | 已有 | B17：只收数字，失焦写入文件；运行中禁用 |
| MS-271 | [Mock Server] 仪表盘：按钮 "Start Server" / "Stop Server" + "Refresh routes" | MockServerDashboard | 启停与刷新路由 | 已有 | B17：Start 前检查端口（端口错误时禁用）、"Running on port N" / "Stopped" / "Stopping..." / "Error"（启动失败的消息显示在栏下）；Refresh routes 重读文件并 toast "Routes refreshed: …"；配置端口与运行端口不同时提示 |
| MS-272 | [Mock Server] 仪表盘标签 "Responses" / "Routes" / "Request Log"(计数) | MockServerDashboard | 切换视图 | 已有 | B17：Responses / Routes(路由数) / Request Log(日志数) |
| MS-273 | [Mock Server] Responses：按钮 "New Mock Response" | MockResponsesList | 新建响应 | 已有 | B17 |
| MS-274 | [Mock Server] Responses：按钮 "Sync with Examples" → 确认 "Sync with Collection Examples" | MockResponsesList | 从集合示例同步 | 已有 | B17：仅集合来源；确认框文案同 JS；按 origin 的请求+示例名或 METHOD path::status 合并，保留 uid 与规则，新的追加 |
| MS-275 | [Mock Server] Responses：按钮 "Sync with Spec" → 确认 "Sync with API Spec" | MockResponsesList | 从规范同步 | 已有 | B24：spec 服务器的 "Sync with Spec" → 确认框 "Sync with API Spec"（JS 两段文案、Sync/Syncing...），后台重读规范后按 syncMockResponsesFromSpec 合并（匹配的保留名称与规则、更新数据，新端点追加，自定义的保留），toast "Synced N mock response(s) with spec"；真实帧测试 smoke_create_a_mock_server_from_an_api_spec_and_sync_with_it（D52）；B24 返工：同步用的响应在后台线程生成，过深或过大的规范以 toast 报错、不改响应（D52） |
| MS-276 | [Mock Server] Responses：搜索 "Search by name, method, or endpoint" | MockResponsesList, MockSearchInput | 过滤 | 已有 | B17：按名称、方法、URL 过滤；无响应时不显示 |
| MS-277 | [Mock Server] Responses：行 "Copy mock URL" / "Delete mock response" / 点击打开 / "Kept in the file, not served" | MockResponsesList | 逐条操作 | 已有 | B17：名称、"METHOD url"、规则摘要（"No rules (default match)" / "n rule(s), AND"）；"Copy mock URL"（含启用的 query 参数）、"Delete mock response"；不支持的路由显示说明与 "Kept in the file, not served"；两种空状态文案同 JS |
| MS-278 | [Mock Server] "Create Mock Response" 模态框：Name / Description / Status Code / Body Type(JSON/Text/XML/HTML) / 路径 / "Copy from a collection example" | CreateMockResponseModal | 新建响应 | 已有 | B17：Name（validateName、重名）、Description（≤1000）、Status Code（全部已知码）、Body Type、"Copy from a collection example"（选中后状态与类型取自示例并禁用，未选报 "Select a collection example"） |
| MS-279 | [Mock Server] Routes：搜索 "Search routes" + 方法过滤 | RouteTable | 过滤路由 | 已有 | B17：搜索路径 + Method 过滤（All Methods） |
| MS-280 | [Mock Server] Routes：表格列 Method / Path（"Copy route URL"）/ Responses / Default / Source / Hits | RouteTable | 路由清单 | 部分 | B17：Method / Path（运行时 "Copy route URL"）/ Responses / Default（第一个无规则的）/ Source / Hits（日志中命中数）；按 localeCompare 近似排序；列宽不可拖动 |
| MS-281 | [Mock Server] Request Log：过滤 "Match"（Matched/Unmatched）/ "Status"（2xx–5xx）+ "Clear" | RequestLog | 日志过滤与清空 | 已有 | B17：Match（All Requests / Matched / Unmatched）、Status（2xx–5xx）、"{n} requests"、Clear |
| MS-282 | [Mock Server] Request Log：表格 Time / Method / Path / Mock Response("No Match") / Status / Delay / Duration | RequestLog | 请求日志 | 已有 | B17：最新在上；本地时间 HH:MM:SS.mmm；未匹配显示红色 "No Match"；Delay 为 0 显示 "-"；服务器只保留最近 500 条，停止后清空（同 JS getLog） |
| MS-283 | [Mock Server] Request Log：行展开匹配追踪（Available routes、Responses considered、fallback/selected/matched, not selected、条件 got 值） | RequestLog | 调试匹配 | 已有 | B17：点击行展开/收起，最新带追踪的行默认展开；路由键、Matched/失败原因、Available routes（最多 50）、Responses considered（fallback / selected / matched, not selected）、pass/fail 条件与 "got …"（敏感名脱敏为 <redacted>）、Rule group |
| MS-284 | [Mock Server] Mock 响应标签页：名称/描述编辑 "Mock response name"/"Description" + "Edit" / "Delete" / "Save" / "Cancel" | MockResponseTopBar | 编辑元信息 | 已有 | B17：查看时标题、描述、"Copied from example: …"、Edit / Delete；编辑时 "Mock response name" / "Description" + 错误提示、Cancel / Save（有错时禁用，Ctrl/Cmd+S） |
| MS-285 | [Mock Server] Mock 响应：请求面板标签 "Rules"(计数) / "Demo Request" | MockResponseRequestPane | 规则与示例请求 | 已有 | B17：编辑时只显示 Rules |
| MS-286 | [Mock Server] Mock 响应：规则表 Target(Header/Query/Body/Path) / Key / Operator / Value | MockResponseRules | 匹配规则编辑 | 已有 | B17：Target 下拉、Key（Path 目标为路径参数下拉 "Select path param" / "No path params in URL"，URL 中没有时警告）、Operator（断言运算符 + isNotNull，equals/not_equals/regex 别名映射）、Value（一元运算符禁用）；编辑时可删行与 "+ Add Rule" |
| MS-287 | [Mock Server] Mock 响应："Match" All rules (AND) / Any rule (OR) + "Add Rule" + "Learn more" + 空态 "No rules yet" | MockResponseRules | 规则组合 | 已有 | B17：All rules (AND) / Any rule (OR)；空状态 "No rules yet" + 说明 + Add Rule（进入编辑）+ Learn more（浏览器打开 Bruno 文档） |
| MS-288 | [Mock Server] Mock 响应：Demo Request（Headers / Query Params / URL / Path Params / Body） | MockResponseRequestPane | 按规则生成的示例请求 | 已有 | B17：按 buildDemoRequestFromRules 生成（与 JS 输出逐条对照测试）；无规则时的提示文案同 JS |
| MS-289 | [Mock Server] Mock 响应：按钮 "Try"/"Trying..." / "Start Server" + "More try options" → "Open as New Request" | MockResponseRequestPane | 试发请求或开为新请求 | 部分 | B17：运行中 "Try" / "Trying..."，否则 "Start Server"；"More try options" → "Open as New Request"（需工作区有打开的集合，在当前集合开新的未保存标签，JS 建临时请求文件）；Try 结果 toast "Mock returned …" 并切到 Try Result；无 "Starting..." |
| MS-290 | [Mock Server] Mock 响应：响应编辑面板（状态、头、正文） | MockResponse → ResponseExampleResponsePane | 编辑返回内容 | 已有 | B17：Expected / Headers(计数) / Try Result 页签；状态（编辑时下拉）、响应头表格 + Bulk Edit、正文编辑器（json/xml/html/text）；Try Result 只读，按 content-type 着色 |
| MS-291 | [Mock Server] Mock 响应标签：未保存关闭按钮 | MockServer/RequestTabs/MockResponseTab | 关闭时保存提示 | 部分 | B17：Rust 没有标签栏（D29），Mock 响应页右上 "×" 关闭；有未保存改动时弹 "Hold on.." / Save / Don't Save / Cancel，切换到其他 Mock 页同样提示，退出应用时计入未保存提示；切换工作区时丢弃未保存的 Mock 响应改动 |
| MS-292 | [Mock Server] Rename / Delete Mock Response 模态框 | RenameMockResponseModal, DeleteMockResponseModal | 改名/删除 | 已有 | B17：Rename（validateName、重名，改名保留 uid）/ Delete 确认 |
| MS-293 | [响应示例] "Create Example" 模态框（Name、Description） | ResponseExample/CreateExampleModal | 从响应保存示例 | 已有 | B16：见 SH-134 / RQ-162 |
| MS-294 | [响应示例] 示例顶栏：名称/描述输入 + "Edit Example" / "Save" / "Cancel" | ResponseExampleTopBar | 编辑示例 | 已有 | B16：见 RQ-159 |
| MS-295 | [响应示例] 示例顶栏："Generate Code" / "Try" | ResponseExampleTopBar | 生成代码、作为新请求发送 | 已有 | B16：见 RS-196 / RS-201 |
| MS-296 | [响应示例] 示例请求面板：URL 栏 | ResponseExampleUrlBar | 方法与 URL | 已有 | B16：见 RQ-160 |
| MS-297 | [响应示例] 示例请求面板：Query parameters / Path parameters 表 | ResponseExampleParams | 参数编辑 | 已有 | B16：见 RQ-160 |
| MS-298 | [响应示例] 示例请求面板：Headers 表 | ResponseExampleHeaders | 头编辑 | 已有 | B16：见 RQ-160 |
| MS-299 | [响应示例] 示例请求面板：Body 模式 + 正文（raw/form-urlencoded/multipart/file） | ResponseExampleBodyMode/Body/FormUrlEncodedParams/MultipartFormParams/FileBody | 正文编辑 | 已有 | B16：见 RS-207 |
| MS-300 | [响应示例] 示例请求面板：描述 "Enter example description..." | ResponseExampleDescription | 示例说明 | 已有 | B16：见 RS-208 |
| MS-301 | [响应示例] 示例响应面板：状态下拉 "Select status" + 标签（预期响应 / Headers / Try Result） | ResponseExampleResponsePane, StatusInput | 响应状态/头/内容 | 部分 | B16：见 RQ-161（binary 预览缺；Try Result 属 Mock Server，B17 已在 Mock 响应页实现） |
| MS-302 | [全局搜索 / 通知 / 支持 / 欢迎] "Global Search" 模态框输入 "Search collections, requests, or documentation..." + 清除 | GlobalSearchModal | 跨集合搜索集合/文件夹/请求/URL/文档 | 已有 | B23：同 SH-193（✕ 后焦点同 JS 离开输入框） |
| MS-303 | [全局搜索 / 通知 / 支持 / 欢迎] 全局搜索结果列表（类型、方法徽标）+ "Bruno Documentation" 条目 | GlobalSearchModal | 回车打开/挂载集合 | 部分 | B23：同 SH-194（D48） |
| MS-304 | [全局搜索 / 通知 / 支持 / 欢迎] 全局搜索空态与键盘提示（to navigate / to select / esc to close） | GlobalSearchModal | 提示 | 已有 | B23：同 SH-194：无结果与无集合空态文案、底部键盘提示（↑ ↓ / ↵ / esc，↵ 自绘） |
| MS-305 | [全局搜索 / 通知 / 支持 / 欢迎] 通知铃铛 "Check all Notifications"（状态栏） | Notifications | 打开通知 | 缺失 | B23 跳过：同 SH-034 |
| MS-306 | [全局搜索 / 通知 / 支持 / 欢迎] "Notifications" 模态框：All / Unread 标签 | Notifications/NotificationsModal/NotificationTabs | 筛选 | 缺失 | B23 跳过：同 SH-034 |
| MS-307 | [全局搜索 / 通知 / 支持 / 欢迎] 通知菜单 "Mark all as read" / "Clear all" | NotificationTabs | 批量处理 | 缺失 | B23 跳过：同 SH-034 |
| MS-308 | [全局搜索 / 通知 / 支持 / 欢迎] 通知列表 + 详情（"Select a notification to read more."、"You are all caught up!"）+ 拖拽宽度 + "Close" | NotificationsModal | 阅读通知 | 缺失 | B23 跳过：同 SH-034 |
| MS-309 | [全局搜索 / 通知 / 支持 / 欢迎] "Support" 模态框：Documentation / Report Issues / Discord / GitHub / Twitter | BrunoSupport | 外链 | 已有 | B23 复查：同 SH-200（JS 死代码；链接在 Preferences › Support） |
| MS-310 | [全局搜索 / 通知 / 支持 / 欢迎] WelcomeModal 步骤 1 欢迎（Filesystem only / Git-friendly / Privacy-focused / Fast and lightweight） | WelcomeModal/WelcomeStep | 首次启动介绍 | 已有 | B15：同 SH-170 |
| MS-311 | [全局搜索 / 通知 / 支持 / 欢迎] WelcomeModal 主题步骤 Light / Dark / System + 浅/深色变体 | WelcomeModal/ThemeStep | 选择主题 | 已有 | B15：同 SH-171（浅/深色主题卡片） |
| MS-312 | [全局搜索 / 通知 / 支持 / 欢迎] WelcomeModal 存储步骤 "Click to choose a folder..." + "Browse" | WelcomeModal/StorageStep | 默认集合目录 | 已有 | B15：同 SH-172 |
| MS-313 | [全局搜索 / 通知 / 支持 / 欢迎] WelcomeModal 开始步骤 "Create Collection" / "Open existing collection" / "Get started with a request" | WelcomeModal/GetStartedStep | 首个动作 | 已有 | native 空工作区有 "Open collection…" 与 "New request"；B15c：同 SH-173，Create Collection 卡片可用，打开 Create Collection 弹窗 |
| MS-314 | [全局搜索 / 通知 / 支持 / 欢迎] WelcomeModal 导航 "Skip" / "Back" / "Get Started" / "Next" / "I'll explore on my own" + 步骤圆点 | WelcomeModal | 翻页与跳过 | 已有 | B15：同 SH-174，圆点可点击跳到任一步 |
| MS-315 | [临时请求 / 新建请求] 图标 "New Transient Request" + 下拉 HTTP / GraphQL / gRPC / WebSocket | CreateTransientRequest | 新建不落盘请求 | 部分 | B23：同 SH-187 |
| MS-316 | [临时请求 / 新建请求] CreateUntitledRequest 菜单 HTTP / GraphQL / WebSocket / gRPC | CreateUntitledRequest | 在集合中新建未命名请求 | 已有 | B23 复查：同 SH-188（JS 死代码） |
| MS-317 | [临时请求 / 新建请求] "Save Request" 模态框："Request name" | SaveTransientRequest | 保存临时请求 | 已有 | B24：Save Request 弹窗 "Request name"（打开时选中全部；空名 toast "Request name is required"、非法字符按 validateNameError） |
| MS-318 | [临时请求 / 新建请求] Save Request：集合列表 / 面包屑 "Collections" / 搜索 "Search for folder" | SaveTransientRequest, CollectionListItem, FolderBreadcrumbs | 选择目标集合与文件夹 | 已有 | B24：Save Request 弹窗的集合/文件夹列表与面包屑（MS-319）代替 rfd 目录选择；B24 返工：搜索保留空格（只在判断是否为空时 trim）；没有打开的集合时存进已打开的集合 X：同 JS 关闭临时标签、在 X 中打开保存的请求并重扫 X（D52） |
| MS-319 | [临时请求 / 新建请求] Save Request："New Folder"（"Untitled new folder"、"Show/Hide filesystem name"、"Create folder"/"Cancel"） | SaveTransientRequest | 保存时新建文件夹 | 已有 | B24：Save Request 弹窗："Request name"（打开时全选）、"Save to Collections"、面包屑（集合名 › … 折叠菜单 › 当前文件夹，可点回）、"Search for folder" 过滤、文件夹列表（侧栏顺序，点击进入）、空态 "No folders available" / "No folders found" + "New Folder"、底部 "New Folder"（有文件夹且未搜索时）；行内新建："New Folder name" /"New Folder name (in bruno)"、"Untitled new folder"、✕ Cancel / ✓ "Create folder"、Enter/Escape、"Show filesystem name"/"Hide filesystem name"、"Folder Name (on filesystem)" 编辑/跟随，JS 校验文案，toast "New folder created!"，建好后进入该文件夹；文件夹在后台创建；Save 写入当前文件夹（名称经 sanitize，重名编号同 writeFileUnique），toast "Request saved successfully"；Cancel 不写任何东西（D52） |
| MS-320 | [临时请求 / 新建请求] Save Request："New collection"（Collection name、Location+Browse、File Format、Create/Cancel）+ 空态 "No Collections Yet" | SaveTransientRequest | 保存时新建集合 | 已有 | B24：同 SH-191：Save Request 的 "New collection" 行内表单、空态 "No Collections Yet"，并可把临时请求保存进刚建的集合（测试 smoke_save_a_transient_request_into_a_collection_created_in_save_request）；B24 返工：新集合首扫失败时保留持有临时请求的状态，不再接管（D52） |
| MS-321 | [临时请求 / 新建请求] Save Request：按钮 "Save" / "Cancel" | SaveTransientRequest | 提交 | 已有 | 保存按钮/Ctrl+S（editor.rs "Save request"） |
| MS-322 | [临时请求 / 新建请求] "Unsaved Transient Requests" 模态框：列表 + "Save" + "Discard All" | SaveTransientRequest/Container | 关闭前处理未保存临时请求 | 部分 | B23：关闭两个及以上从未保存的标签时显示 "Unsaved Transient Requests" 列表（逐行 Save、Discard All、✕）；差异按 D51①：全部处理完才关闭这次的标签 |
| MS-323 | [错误 / 通用交互组件] "Error" 模态框（IPC 错误） | Errors/IpcErrorModal | 显示后端错误 | 部分 | app.rs 底部错误条 + "Dismiss" |
| MS-324 | [错误 / 通用交互组件] "Save File Error" 模态框 | Errors/SaveFileErrorModal | 保存失败 | 部分 | 同上 / settings.rs "Save failed — …" |
| MS-325 | [错误 / 通用交互组件] CodeMirror 搜索栏 "Search..." + 正则 / 大小写 / 全词 切换 | CodeMirrorSearch | 编辑器内查找 | 已有 | B15：见 RQ-145（正则 / 大小写 / 全词；按 CodeMirror 逐行查找、空匹配扩一个字符、无效正则显示 "Invalid regex"，D17） |
| MS-326 | [错误 / 通用交互组件] CodeMirror 搜索栏 "Previous (Shift+Enter)" / "Next (Enter)" / "Close" | CodeMirrorSearch | 跳转匹配 | 已有 | B15：见 RQ-145 |
| MS-327 | [错误 / 通用交互组件] CodeMirror 替换 "Show replace"/"Hide replace" + "Replace..." + "Replace" / "Replace all" | CodeMirrorSearch | 替换 | 已有 | B24 复查：同 RQ-146（codeedit Find）："Show replace"/"Hide replace"、"Replace..."、Replace、Replace all（不受标记上限，正则按模式匹配、替换文本按字面），B24 起一次替换是编辑器撤销中的一步（Ctrl/Cmd+Z 撤回，同 CodeMirror）；真实帧测试 smoke_find_bar_replace_all_in_a_code_editor_and_undo_it |
| MS-328 | [错误 / 通用交互组件] BulkEditor 切换 "Key/Value Edit"（与表格 "Bulk Edit" 互切） | BulkEditor | 文本批量编辑键值 | 已有 | B15：请求 Params/Headers、集合/文件夹 Headers 均为原位 `Bulk Edit` ↔ `Key/Value Edit`（见 RQ-062）；文本模式下行在别处被改时文本随之更新 |
| MS-329 | [错误 / 通用交互组件] BodyModeSelector 分组菜单 Form(Multipart Form / Form URL Encoded) / Raw(JSON / XML / TEXT / SPARQL) / Other(File / Binary / No Body) | BodyModeSelector | 选择正文模式 | 已有 | B15：分组下拉 Form / Raw / Other 与 JS 文案（editor/body.rs BODY_MODE_GROUPS）；P0：HTTP 请求的 Raw 组去掉了 Rust 独有的 GraphQL 项，GraphQL 请求不显示正文模式菜单（同 JS GraphQLRequestPane） |
| MS-330 | [错误 / 通用交互组件] DataTypeSelector 变量类型下拉 + 错误 tooltip | DataTypeSelector | 变量数据类型 | 已有 | B24 复查：同 RQ-120 / EV-088（vartype.rs 类型菜单与警告 tooltip） |
| MS-331 | [错误 / 通用交互组件] MultipartFileChipsCell 文件 chip + 溢出下拉 + "Add files" | MultipartFileChipsCell | multipart 多文件展示 | 部分 | uploads/editor.rs Files 行 + pick_files |
| MS-332 | [错误 / 通用交互组件] SetAsVariableMenu 右键 "Set as variable" | SetAsVariableMenu | 选中文本设为变量 | 已有 | B24 复查：同 RQ-153（codeedit/set_var.rs 右键 "Set as variable"） |
| MS-333 | [错误 / 通用交互组件] SetAsVariablePopover：值预览、"Variable name"、"Copy name"、"Add to" 作用域列表、"Secret" 复选、"Cancel"/保存 | SetAsVariablePopover | 创建变量 | 部分 | B24 复查：同 RQ-154（浮层已做，差异见 D39⑤） |
| MS-334 | [错误 / 通用交互组件] SensitiveFieldWarning 警告图标 + tooltip 动作 | SensitiveFieldWarning | 明文敏感值提示 | 部分 | B15/B20：警告图标 + 悬停文案（RQ-116）与浮层动作（Mark as secret，B20）；差异按 D37①（值移入 .env） |
| MS-335 | [错误 / 通用交互组件] "Save as a secret variable" 表单（Name、Value、"Save to"、Close） | SensitiveWarningPopover/SecretVariableForm | 转存为秘密变量 | 部分 | B24 复查：同 RQ-118 / EV-180（secret_popover.rs；按 D37 值写入 .env） |
| MS-336 | [错误 / 通用交互组件] ColorPicker "Change color" / "No color" / 预设色 / "Custom color" | ColorPicker | 选择颜色 | 已有 | B24 复查：同 EV-062–065（env_editor color_picker：Change color、No color、6 个预设色、Custom color 色带），集合环境与全局环境共用；JS 也只在环境详情使用 ColorPicker |
| MS-337 | [错误 / 通用交互组件] IncludeExcludeTags "Include Tags" / "Exclude Tags"（"e.g. Production ready"/"e.g. Work in progress"） | IncludeExcludeTags | 标签过滤（Runner、文档生成） | 已有 | B6：Runner（RS-105..108）；B22：文档生成也用 runner/tagpicker.rs，占位符同 JS |
| MS-338 | [错误 / 通用交互组件] TagList 标签输入 "e.g. Production ready" + "Remove tag" + 继承标签展开 | TagList | 请求标签 | 已有 | B24 复查：同 RQ-136 / ST-163（editor tag_list） |
| MS-339 | [错误 / 通用交互组件] InheritableSettingsInput "Override" / "Inherit" + 来源链接 tooltip | InheritableSettingsInput | 继承式设置 | 已有 | B24 复查：同 RQ-142 / ST-248（Timeout 继承占位、Override/Inherit、来源提示） |
| MS-340 | [错误 / 通用交互组件] Help / InfoTip / ToolHint 提示气泡 | Help, InfoTip, ToolHint | 悬停说明 | 部分 | egui on_hover_text |

合计 340 行：已有 4，部分 30，缺失 306。

## Notes

- 需要用户决定：AI 功能（AIAssist、AiChatSidebar、SettingsAiAssist，MS 中标 cloud/AI）依赖 AI provider 与流式接口；native 是否要接入 AI 后端、用哪个 provider、密钥存哪里，需要先定。若不做，可整块标为“不移植”。
- 需要用户决定：通知（Notifications）依赖远端通知源，属 cloud 功能，是否移植待定。
- 需要 webview：集合 App（AppWebviewPane、AppPreviewKeepAlive、bru.ctx 桥）和 API Spec 的 Swagger UI 预览都是 HTML 渲染。egui 无内置 webview，需 wry 之类的嵌入方案或改为外部浏览器打开；这块决定了约 15 行能否复刻。
- 富文本文档编辑（tiptap：工具栏、表格菜单、链接弹窗、任务列表）在 egui 中没有现成组件。建议先做完整 Markdown 渲染（egui_commonmark 一类）+ 源码编辑，“Rich Text” 模式是否做需确认。
- 导入/导出转换器（Postman、Insomnia、OpenAPI、WSDL、OpenCollection、Bruno zip、Postman 导出、HTML 文档生成）是 JS 逻辑（packages/bruno-converters 等），Rust 需重写或通过 Node 子进程复用；这是工作量最大的非 UI 依赖。
- Mock Server 与 OpenAPI 同步都需要后台服务/定时任务（本地 HTTP 监听、规则匹配、自动检查间隔），UI 之外还有状态机，需要单独设计。
- 拖放打开/导入（DropOverlay、DropZone）：egui 能拿到 dropped_files，但只给路径，无 DataTransfer 类型；“多选文件夹”rfd 支持 pick_folders，现 native 只用了 pick_folder。
- 代码编辑器查找/替换（CodeMirrorSearch）、语法高亮：egui TextEdit 不带，需自研或引入 egui_code_editor 等。
- AiChatSidebar 的“Open in new window”需要 egui 多视口（ViewportBuilder），可做但要额外处理状态共享。
- DeprecationWarning 在当前 JS 中没有被引用，可列为低优先级或不移植。
- 入口按钮（AI Assistant、Migrate to YML、OpenAPI、App/File 视图切换）物理上在 CollectionHeader（RequestTabs 组），本表只记入口行以便追踪，实现时需与该组协调。
