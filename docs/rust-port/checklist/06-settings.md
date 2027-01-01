# 06 · Settings 清单（CollectionSettings / FolderSettings / Preferences / SecuritySettings）

JS 根目录：`packages/bruno-app/src/components/`；Rust 根目录：`native/src/`。
Rust 侧对应：集合设置页 = `app/collection.rs` + `app/collection/settings.rs` + `app/auth_editor.rs`；网络设置弹窗 = `network/editor.rs`（"Network" 弹窗，Collection / App defaults 两个页签）；快捷键 = `app.rs::shortcuts`；脚本权限 = `app/chrome.rs` 盾牌按钮。Rust 没有 Preferences 页面、没有 FolderSettings、没有主题切换。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| ST-001 | 集合设置 / 入口 "Collection Settings" 标签页 | RequestTabs/CollectionHeader:330, RequestTabPanel:530 | 从集合头菜单 "Collection Settings" 或侧栏 InvalidFilesBadge 打开 `collection-settings` 类型标签页 | 部分 | B5：集合头菜单打开固定 Collection 标签；无 InvalidFilesBadge 入口（无无效文件统计） |
| ST-002 | 集合设置 / 页签 "Overview" | CollectionSettings/index.js | 切到概览（信息 + 文档） | 已有 | app/collection.rs Section::Overview |
| ST-003 | 集合设置 / 页签 "Headers" + 上标启用数 | CollectionSettings/index.js | 显示启用 header 数（`<sup>`） | 已有 | collection.rs 以 "Headers  n" 文字形式显示计数 |
| ST-004 | 集合设置 / 页签 "Vars" + 上标启用数 | CollectionSettings/index.js | 计数 = 启用的 req + res 变量 | 已有 | collection.rs 计数逻辑一致 |
| ST-005 | 集合设置 / 页签 "Auth" + StatusDot | CollectionSettings/index.js | mode≠none 时显示圆点 | 已有 | B5：mode≠none 圆点 |
| ST-006 | 集合设置 / 页签 "Script" + StatusDot | CollectionSettings/index.js | 有 pre/post 脚本时显示圆点 | 已有 | B5：pre/post 有内容时圆点 |
| ST-007 | 集合设置 / 页签 "Tests" + StatusDot | CollectionSettings/index.js | 有测试脚本时显示圆点 | 已有 | B5：有测试时圆点 |
| ST-008 | 集合设置 / 页签 "Protobuf" + StatusDot | CollectionSettings/index.js | 有 protoFiles 时显示圆点 | 已有 | B5：app/collection.rs Section::Protobuf，有 proto 文件时圆点 |
| ST-009 | 集合设置 / 页签 "Settings" + StatusDot | CollectionSettings/index.js | 有 presets/proxy/证书/HTTP 版本覆盖时显示圆点 | 已有 | B5：presets/proxy/证书/HTTP/GraphQL 版本任一覆盖时圆点（同 JS 规则） |
| ST-010 | 集合设置 / 选中页签按集合持久化 | slices/collections updateSettingsSelectedTab | 每个集合记住上次页签与 Settings 子分区 | 已有 | B5：页签与 Settings 子分区随集合快照持久化 |
| ST-011 | 集合设置 / 页签栏右侧 "Edit"/"Preview" 按钮（DocsAction） | Documentation/DocsAction | Overview 页签切换文档编辑/预览 | 已有 | B5：Overview 右侧 Edit 按钮；编辑态内用 Cancel/Save 退出 |
| ST-012 | 集合设置 / AI 助手按钮（SettingsAiAssist） | SettingsAiAssist | Overview/Script/Tests 页签上的 AI 生成脚本/文档 | 缺失 | B5：按决策 D2 不做 AI 助手 |
| ST-013 | Overview / 集合名标题（IconBox） | Overview/index.js | 显示集合名，超长省略 | 已有 | collection.rs heading(Icon::Box) |
| ST-014 | Overview / "Location" 行 | Overview/Info | 显示集合路径 | 已有 | info(Icon::Folder,"Location") |
| ST-015 | Overview / "Version" 行 + "Not Set" + "change" 链接 | Overview/Info | 点击整行打开 ChangeCollectionVersion 弹窗 | 已有 | B5：整行可点，Not Set/版本值 + change，弹窗 Change Collection Version 写 collectionVersion / info.version |
| ST-016 | Overview / Version 值超长 tooltip | Overview/Info (ToolHint) | 溢出时悬停显示完整版本 | 已有 | B5：截断并悬停显示完整版本 |
| ST-017 | Overview / "N collection environment(s)" 链接 | Overview/Info | 打开 environment-settings 标签页；单复数 | 已有 | B5：单复数 + 打开环境设置 |
| ST-018 | Overview / "N global environment(s)" 链接 | Overview/Info | 打开全局环境设置标签页 | 已有 | B5：打开全局环境设置 |
| ST-019 | Overview / "Requests" 行 "N request(s) in collection" | Overview/Info | 统计请求数 | 已有 | collection.rs（含单复数） |
| ST-020 | Overview / 加载中 "X out of Y requests in the collection loaded" | Overview/Info | 异步加载进度 | 部分 | B24：集合首次打开后的请求检查（D47 后台任务）运行时，Overview 的 Requests 行显示 "X out of Y requests in the collection loaded"（逐个文件计数），完成后回到 "N requests in collection"；之后的重扫不再显示；扫描本身仍一次完成（D52） |
| ST-021 | Overview / "· N invalid" 无效文件数 | Overview/Info | 显示解析失败文件数 | 部分 | B23：Requests 行 "N requests in collection · M invalid"（M 为解析失败的请求文件数，0 时不显示）；差异同 D47③ |
| ST-022 | Overview / "Share" 行 "Share Collection" | Overview/Info → ShareCollection | 打开分享弹窗 | 已有 | B20：Overview "Share" 行 "Share Collection" 打开分享弹窗 |
| ST-023 | Overview / "Documentation" 行 "Generate Docs" | Overview/Info → GenerateDocumentation | 打开生成 HTML 文档弹窗 | 已有 | B20：Overview "Documentation" 行 "Generate Docs" 打开文档弹窗 |
| ST-024 | Overview / "Migration" 区块（仅 bru 格式）文案 + "Learn More ↗" | Overview/Migration | 说明可迁移到 YML，外链博客 | 已有 | B23 复查：B22 已做（app/migrate_ui.rs migration_section）：仅 bru 集合显示 "Migration"、"Migrate to YML file format"、说明与 "Learn More ↗"（同一博客链接） |
| ST-025 | Overview / "Convert to YML" 按钮 | Overview/Migration | 打开 Migrate to YML 弹窗 | 已有 | B23 复查：B22 已做："Convert to YML" 打开 Migrate to YML 弹窗（MS-099–106） |
| ST-026 | Overview / "Following requests were not loaded" 卡片（Pathname / Size 表） | Overview/RequestsNotLoaded | 列出过大/失败未加载的请求 | 部分 | B23："Following requests were not loaded" 卡片（警告图标、Pathname（相对集合、/ 分隔）/ Size（KB/MB/GB 两位小数，同 getSizeAndUnit）表），只在有无效文件时显示；差异：只列解析失败的文件，2.5 MB 以上的大文件 Rust 打开时整份读取，不列为未加载（D47①） |
| ST-027 | Overview / 未加载请求行点击 | Overview/RequestsNotLoaded | 打开或聚焦对应请求标签 | 部分 | B23：点击行打开该文件（已打开则切过去）；差异：解析失败的文件打不开，错误条显示原因（JS 打开显示 File Info 的标签，D47④） |
| ST-028 | Docs / "Documentation" 标题 | CollectionSettings/Docs | 右栏标题 | 已有 | heading(Icon::Terminal,"Documentation") |
| ST-029 | Docs / 预览渲染 Markdown | Documentation/DocsEditor (tiptap) | 富文本渲染（表格、代码、链接…） | 部分 | P0 复核：markdown.rs 渲染标题、段落、粗斜删、行内代码、代码块（Copy code）、有序/无序/任务列表、链接（悬浮卡）、引用、分隔线、表格（对齐）；JS 的 tiptap 另渲染原始 HTML 与图片，Rust 不渲染（无网页内核，同 D3） |
| ST-030 | Docs / 空文档占位欢迎内容 | CollectionSettings/Docs documentationPlaceholder | 空时显示示例文档 | 已有 | B5：空文档显示 JS 示例欢迎内容 |
| ST-031 | Docs / 点击预览进入编辑 | DocsEditor onRequestEdit | 在预览区点击进入编辑 | 已有 | B5：双击预览进入编辑 |
| ST-032 | Docs / 编辑态 "Cancel" | CollectionSettings/Docs | 丢弃回到已保存内容并退出编辑 | 已有 | B5：Cancel 恢复已保存内容并退出 |
| ST-033 | Docs / 编辑态 "Save" | CollectionSettings/Docs | 保存并退出编辑 | 已有 | settings.rs primary "Save" |
| ST-034 | Docs / 模式切换 "Rich Text" / "Markdown" | components/ModeSwitch | 富文本与 Markdown 源码切换 | 部分 | B5：egui 无富文本编辑，仅保留 Markdown 模式 |
| ST-035 | Docs / 富文本工具栏 标题下拉（Normal, Heading 1–6） | ui/RichTextEditor/EditorToolbar | 设置段落级别 | 部分 | B23：同 RQ-131 段落下拉（集合与文件夹 Docs 编辑器也有，D50） |
| ST-036 | Docs / 工具栏按钮 Bold, Italic, Strikethrough, Inline code, Link, Bullet list, Numbered list, Task list, Quote, Code block, Table, Undo, Redo, "More formatting options" | EditorToolbar | 格式化操作，窄屏收进溢出菜单 | 部分 | B23：同 RQ-131（D50） |
| ST-037 | Docs / 链接编辑浮层（Text / URL） | EditorLinkEditPopover | 编辑链接文字与地址 | 部分 | B23：同 RQ-131 链接浮层（Text "Text to display" / URL "https://example.com"；光标在已有链接内时预填并显示 Save，D50） |
| ST-038 | Docs / 表格菜单 "Table options"：Delete table, Add row above/below, Delete row, Add column left/right, Delete column | EditorTableMenu | 表格结构编辑 | 部分 | B23：同 RQ-132（D50） |
| ST-039 | Docs / Markdown 模式 CodeEditor（高亮、滚动恢复） | DocsEditor | 源码编辑 | 部分 | B5：代码编辑器特性留 B7 |
| ST-040 | Docs / Cmd/Ctrl+S 保存 | CodeEditor onSave | 快捷保存 | 已有 | settings.rs consume_key(COMMAND,S) |
| ST-041 | Headers / 说明 "Add request headers that will be sent with every request in this collection." | CollectionSettings/Headers | 说明文字 | 已有 | B5：JS 说明文字 |
| ST-042 | Headers / 表格列 Name, Value, Description | Headers + EditableTable | 可编辑表 | 已有 | editor::table（Name/Value/Description） |
| ST-043 | Headers / 行启用复选框 | EditableTable | 启用/禁用行 | 已有 | Checkbox::without_text |
| ST-044 | Headers / 行删除（垃圾桶） | EditableTable | 删除行 | 已有 | "Remove row" |
| ST-045 | Headers / 末尾自动空行 | EditableTable | 输入即新增 | 已有 | blank 行追加 |
| ST-046 | Headers / 列宽拖拽并按标签持久化 | EditableTable columnWidths | 调整列宽 | 已有 | B5：表头分隔线拖拽调宽，按表持久化，双击复位 |
| ST-047 | Headers / Name 自动补全标准 HTTP 头 | Headers (StandardHTTPHeaders) | 下拉建议 | 部分 | B20：codeedit/words.rs 标准头名补全（列表按 know-your-http-well 重建，未逐条核对） |
| ST-048 | Headers / Value 自动补全 MIME + {{var}} 高亮 | SingleLineEditor | 建议与变量高亮 | 已有 | B20：Value 列 MIME 补全（列表取自 JS）+ {{var}} 着色 |
| ST-049 | Headers / 校验 "Header name cannot contain spaces or newlines" / "Header value cannot contain newlines" | Headers getRowError | 行内错误图标 | 已有 | B5：行内红色警告图标 + 悬停 JS 原文 |
| ST-050 | Headers / "Bulk Edit" ↔ "Key/Value Edit" 切换 | Headers + BulkEditor | 原地切换为文本编辑，保留描述 | 已有 | B5：原地切换 Bulk Edit / Key/Value Edit，按同名行保留描述与类型 |
| ST-051 | Headers / "Save" | CollectionSettings/Headers | 保存 collection 文件 | 已有 | settings.rs 顶部 Save + "Unsaved" 标记 |
| ST-052 | Vars / "Pre Request" 小节 | CollectionSettings/Vars | 请求前变量表 | 已有 | editor::variables |
| ST-053 | Vars / "Post Response" 小节 | CollectionSettings/Vars | 响应后变量表 | 已有 | editor::variables |
| ST-054 | Vars / Name 列排序切换（ColumnSortHeader） | VarsTable sortable | 循环升/降/原序，按集合持久化 | 部分 | B5：排序可用但仅内存，不按集合持久化 |
| ST-055 | Vars / 行拖拽重排 | VarsTable reorderable | 拖拽改变顺序 | 已有 | B20：集合/文件夹 Vars 行拖拽重排，经原子写入保存 |
| ST-056 | Vars / Value 多行编辑 + {{ 补全 | VarsTable MultiLineEditor | 变量补全 | 部分 | B5：补全留 B7 |
| ST-057 | Vars / Post Response 列名 "Expr" + InfoTip "You can write any valid JS Template Literal here" | VarsTable | 提示表达式语法 | 已有 | B5：InfoTip 文案同 JS |
| ST-058 | Vars / 数据类型选择器（string/number/boolean 等）+ 类型校验 | DataTypeSelector | 设置变量 dataType | 已有 | B5：数据类型选择器（B4）沿用 |
| ST-059 | Vars / 敏感变量使用警告（SensitiveWarningPopover） | VarsTable | 变量被用于敏感字段时警告 | 部分 | B20：集合/文件夹/请求 Vars 行三角警告 + 浮层；浮层动作按 D37（值写入 .env、变量改为 {{process.env.NAME}}，JS 存为加密 secret） |
| ST-060 | Vars / 名称校验错误 | VarsTable getRowError | 非法字符提示 | 已有 | B5：名称非法时行内错误图标 |
| ST-061 | Vars / "Save" | CollectionSettings/Vars | 保存 | 已有 | |
| ST-062 | Auth / 说明 "Configures authentication for the entire collection…Inherit…Auth tab." | CollectionSettings/Auth | 说明 | 已有 | B5：JS 说明文字 |
| ST-063 | Auth / 模式下拉（MenuDropdown + 选中勾） | CollectionSettings/Auth/AuthMode | 切换 auth mode | 已有 | B5：自定义下拉 + 选中勾，人类可读名称 |
| ST-064 | Auth / 选项 "AWS Sig v4" | AuthMode | 切换 | 已有 | B8：可选，表单与引擎同 RQ-096 |
| ST-065 | Auth / 选项 "Basic Auth" | AuthMode | 切换 | 已有 | |
| ST-066 | Auth / 选项 "WSSE Auth" | AuthMode | 切换 | 已有 | B8：可选，同 RQ-095 |
| ST-067 | Auth / 选项 "Bearer Token" | AuthMode | 切换 | 已有 | |
| ST-068 | Auth / 选项 "Digest Auth" | AuthMode | 切换 | 已有 | B8：可选，同 RQ-093 |
| ST-069 | Auth / 选项 "NTLM Auth" | AuthMode | 切换 | 已有 | B8：可选，同 RQ-094 |
| ST-070 | Auth / 选项 "OAuth 1.0" | AuthMode | 切换 | 已有 | |
| ST-071 | Auth / 选项 "OAuth 2.0" | AuthMode | 切换 | 已有 | |
| ST-072 | Auth / 选项 "API Key" | AuthMode | 切换 | 已有 | |
| ST-073 | Auth / 选项 "Akamai EdgeGrid" + "Beta" 徽章 | AuthMode | 切换 | 已有 | B8：可选，菜单项后带 "Beta" 徽章 |
| ST-074 | Auth / 选项 "No Auth" | AuthMode | 切换 | 已有 | |
| ST-075 | Auth/AWS / 字段 Access Key ID, Secret Access Key, Session Token, Service, Region, Profile Name | Auth/AwsV4Auth | 变量编辑器，密钥字段可遮罩 | 已有 | B8：Access Key ID / Secret Access Key / Session Token / Service / Region / Profile Name，密钥遮罩+眼睛，其余为变量编辑器；引擎见 RQ-096 |
| ST-076 | Auth/Basic / 字段 Username, Password（遮罩+显示切换） | Auth/BasicAuth | 编辑凭据 | 已有 | B5：Username/Password 标签 + 遮罩切换 |
| ST-077 | Auth/Bearer / 字段 Token | Auth/BearerAuth | 编辑 token | 已有 | B5：Token 字段 |
| ST-078 | Auth/Digest / Username, Password | Auth/DigestAuth | 编辑 | 已有 | B8：同 RQ-093 |
| ST-079 | Auth/NTLM / Username, Password, Domain | Auth/NTLMAuth | 编辑 | 已有 | B8：同 RQ-094 表单；握手限制见 RQ-094 |
| ST-080 | Auth/WSSE / Username, Password | Auth/WsseAuth | 编辑 | 已有 | B8：同 RQ-095 |
| ST-081 | Auth/API Key / Key, Value | Auth/ApiKeyAuth | 编辑 | 已有 | B5：Key/Value 字段 |
| ST-082 | Auth/API Key / "Add To" 下拉 Header / Query Params | Auth/ApiKeyAuth | 设置放置位置 | 已有 | B5：Add To 下拉 Header / Query Params |
| ST-083 | Auth/EdgeGrid / Access Token, Client Token, Client Secret, Base URL + "Advanced Settings"（Nonce, Timestamp, Headers to Sign, Max Body Size，带 tooltip） | Auth/EdgeGridAuth | 编辑 | 已有 | B8：同 RQ-097，含 Advanced Settings 与 tooltip |
| ST-084 | Auth/OAuth2 / Grant Type "Password Credentials" | RequestPane/Auth/OAuth2/GrantTypeSelector | 选择授权类型 | 已有 | oauth2/ui.rs |
| ST-085 | Auth/OAuth2 / Grant Type "Authorization Code" | GrantTypeSelector | 同上 | 已有 | oauth2/ui.rs |
| ST-086 | Auth/OAuth2 / Grant Type "Implicit" | GrantTypeSelector | 同上 | 部分 | B20：Grant "implicit"：response_type=token，系统浏览器 + 回环页把 fragment 转入查询后取 access_token（同 state 校验）；不显示 Token URL/Refresh URL/Client secret/Send credentials in/PKCE。差异见 D38⑧：Callback URL 必须是本机回环 http（JS 用自带窗口拦截任意回调地址）；仍显示 Auto-refresh；从其他授权类型切换时不删除旧类型的字段（JS 只写 implicit 的字段）；表单布局同 RQ-114 |
| ST-087 | Auth/OAuth2 / Grant Type "Client Credentials" | GrantTypeSelector | 同上 | 已有 | |
| ST-088 | Auth/OAuth2 / 各授权类型详细表单（复用请求级组件） | RequestPane/Auth/OAuth2/* | 详见请求 Auth 清单 | 部分 | B5：复用请求级 OAuth2 表单；B20：含 Implicit（ST-086）；表单与 JS 的差异见 RQ-114/115 |
| ST-089 | Auth/OAuth1 / 表单（复用请求级组件） | RequestPane/Auth/OAuth1 | 详见请求 Auth 清单 | 部分 | B5：复用请求级 OAuth1 面板 |
| ST-090 | Auth / 密钥字段 SensitiveFieldWarning | components/SensitiveFieldWarning | 明文密钥时提示改用 secret 变量 | 已有 | B15：集合/文件夹 Auth 的密钥字段与请求同用 SensitiveFieldWarning（RQ-116）；一键替换见 RQ-117 |
| ST-091 | Auth / "Save" | CollectionSettings/Auth | 保存 | 已有 | auth_editor.rs "Save" + "Reload"/"Discard and reload" |
| ST-092 | Script / 说明 "Write pre and post-request scripts that will run before and after any request in this collection is sent." | CollectionSettings/Script | 说明 | 已有 | B5：JS 说明文字 |
| ST-093 | Script / 子页签 "Pre Request"（有内容/错误时圆点） | CollectionSettings/Script | 切换编辑器 | 已有 | B5：有内容时圆点 |
| ST-094 | Script / 子页签 "Post Response"（圆点/错误点） | CollectionSettings/Script | 同上 | 已有 | B5：有内容时圆点 |
| ST-095 | Script / CodeEditor（JS 高亮、补全、lint、滚动恢复） | CodeEditor | 编辑脚本 | 部分 | B5：代码编辑器特性留 B7 |
| ST-096 | Script / "Save" | CollectionSettings/Script | 保存 | 已有 | |
| ST-097 | Tests / 说明 "These tests will run any time a request in this collection is sent." | CollectionSettings/Tests | 说明 | 已有 | B5：JS 说明文字 |
| ST-098 | Tests / CodeEditor | CollectionSettings/Tests | 编辑测试脚本 | 部分 | B5：代码编辑器特性留 B7 |
| ST-099 | Tests / "Save" | CollectionSettings/Tests | 保存 | 已有 | |
| ST-100 | Protobuf / "Proto Files (n)" 标题 + 提示 tooltip | CollectionSettings/Protobuf | 说明 proto 文件应放在集合内 | 已有 | B5：config_page/protobuf.rs，计数 + info 提示 |
| ST-101 | Protobuf / 警告 "Some proto files cannot be found. Use the replace option to update their locations." | Protobuf | 文件缺失提示 | 已有 | B5：文件存在性实时检查，文案同 JS |
| ST-102 | Protobuf / Proto 表 File / Path，空态 "No proto files added"，无效标记 | Protobuf | 列表 | 已有 | B5：File/Path 表、空态、缺失行 ⚠ 标记 |
| ST-103 | Protobuf / 行按钮 "Replace file" | Protobuf | 重新选择文件 | 已有 | B5：仅缺失行显示（同 JS） |
| ST-104 | Protobuf / 行按钮 "Remove file" | Protobuf | 删除 | 已有 | B5 |
| ST-105 | Protobuf / "+ Add Proto File" | Protobuf | 浏览添加 .proto | 已有 | B5：rfd 选 .proto，存相对集合根路径（posix，可含 ../） |
| ST-106 | Protobuf / "Import Paths (n)" 标题 + tooltip | Protobuf | 说明 import 目录 | 已有 | B5 |
| ST-107 | Protobuf / 警告 "Some import paths cannot be found at their specified locations." | Protobuf | 缺失提示 | 已有 | B5 |
| ST-108 | Protobuf / Import 表（启用复选框 "Enable/Disable this import path"、Path，空态 "No import paths added"） | Protobuf | 列表 | 已有 | B5：JSON enabled 缺省=禁用（同 JS）；YAML 用 disabled |
| ST-109 | Protobuf / 行按钮 "Replace directory"、"Remove import path" | Protobuf | 替换/删除 | 已有 | B5 |
| ST-110 | Protobuf / "+ Add Import Path" | Protobuf | 浏览添加目录 | 已有 | B5 |
| ST-111 | Protobuf / "Save" | Protobuf | 保存 bruno.json | 已有 | B5：写 bruno.json protobuf / opencollection.yml config.protobuf，保留未知键；gRPC 加载读同一配置；请求页 proto 行新增 "Collection" 菜单列出集合 proto（JS 为 ProtoFileDropdown） |
| ST-112 | Settings / 左侧分组 "General"：Presets, Proxy, Client certificates（含圆点） | CollectionSettings/Settings | 垂直子导航 | 已有 | B5：Settings 页签左侧 General 分组 + 圆点 |
| ST-113 | Settings / 左侧分组 "Protocols"：HTTP, GraphQL（含圆点） | CollectionSettings/Settings | 垂直子导航 | 已有 | B5：Protocols 分组 + 圆点 |
| ST-114 | Settings / 子导航键盘 ArrowUp/ArrowDown/Home/End | Settings handleKeyDown | 焦点移动 | 已有 | B5：方向键/Home/End 移动，Enter/Space 选择 |
| ST-115 | Presets / 标题 "Presets" + 说明 | Presets (SettingsHeader) | | 已有 | B5 |
| ST-116 | Presets / "Default Request Type" 分段 HTTP / GraphQL / gRPC / WebSocket | Presets + constants.js | 新请求默认类型 | 部分 | B5：分段控件；新建请求按 HTTP/GraphQL 预设；gRPC/WebSocket 预设只保存不应用（新建请求对话框尚不能新建 gRPC/WS 请求） |
| ST-117 | Presets / "Default Base URL" 输入（placeholder "Request URL"） | Presets | 新请求预填 URL | 已有 | B5：新建请求预填 URL |
| ST-118 | Presets / "Default Environment" 下拉（None + 各环境） | Presets | 首次打开默认环境 | 已有 | B5：首次打开集合时选中 |
| ST-119 | Presets / "Save" | Presets | 保存 bruno.json | 已有 | B5：写 bruno.json presets / opencollection.yml extensions.bruno |
| ST-120 | 集合 Proxy / 标题 "Proxy Settings" + 说明 | CollectionSettings/ProxySettings | | 已有 | B5 |
| ST-121 | 集合 Proxy / "Proxy mode" 分段 Inherit / Custom / Off + InfoTip 说明 | ProxySettings | 选择继承/自定义/关闭 | 已有 | B5：含 InfoTip；本地 network.json 覆盖时显示警告 |
| ST-122 | 集合 Proxy / "Protocol" 下拉 HTTP / HTTPS / SOCKS4 / SOCKS5 | ProxySettings | | 已有 | B5 |
| ST-123 | 集合 Proxy / "Hostname"（支持 {{var}}） | ProxySettings | | 已有 | B5 |
| ST-124 | 集合 Proxy / "Port" + 校验 toast "Port must be a valid number"/"…between 1 and 65535" | ProxySettings | | 已有 | B5：输入时校验（同 JS onChange），非法输入被拒并 toast 同 JS 文案；保存时按 Number(value) 写为数字（1e3→1000） |
| ST-125 | 集合 Proxy / "Proxy authentication" 复选框 | ProxySettings | 启用认证 | 已有 | |
| ST-126 | 集合 Proxy / "Username" | ProxySettings | | 已有 | |
| ST-127 | 集合 Proxy / "Password"（secret 编辑器 + SensitiveFieldWarning） | ProxySettings | | 部分 | B15：另显示 SensitiveFieldWarning（RQ-116）；B5：明文密码只提示不发送，需 {{process.env.X}}（Rust 策略）；明文值始终遮罩、不可显示（同网络模块规则），只有 dotenv 引用可点眼睛显示，并显示 dotenv 警告 |
| ST-128 | 集合 Proxy / "Proxy bypass" + 说明 "Separate hosts with commas. Wildcards are supported." | ProxySettings | | 已有 | "Bypass" 字段；同 JS shouldUseProxy：无法识别的条目（192.168.*、<local>、CIDR、host:*）不匹配也不导致请求失败 |
| ST-129 | 集合 Proxy / "Save" | ProxySettings | 保存 bruno.json | 已有 | B5：写 bruno.json proxy / opencollection.yml config.proxy，兼容旧格式 |
| ST-130 | 集合证书 / 标题 "Client Certificates" + 说明 | CollectionSettings/ClientCertSettings | | 已有 | B5 |
| ST-131 | 集合证书 / 空态 "No client certificates" + 说明 | ClientCertSettings (ListGroup) | | 已有 | B5 |
| ST-132 | 集合证书 / "Add Certificate" 按钮 | ClientCertSettings | 打开添加弹窗 | 已有 | B5 |
| ST-133 | 集合证书 / 列表项启用开关（"Enable certificate"/"Disable certificate"） | ClientCertSettings ToggleSwitch | | 已有 | B5：开关 |
| ST-134 | 集合证书 / "Remove certificate" | ClientCertSettings | 删除 | 已有 | "Remove" |
| ST-135 | 集合证书 / 只读字段 Host, PFX File / Cert File, Key File（文件名 + 完整路径 tooltip） | ClientCertSettings CertField | 展示 | 已有 | B5：文件名 + 完整路径 tooltip |
| ST-136 | 集合证书 / Passphrase 显示 + "Show passphrase"/"Hide passphrase" | ClientCertSettings | 遮罩切换 | 部分 | B5：只有 dotenv 引用可切换显示；明文口令始终遮罩并显示 dotenv 警告（网络模块规则：不回显明文密钥） |
| ST-137 | 集合证书 / 弹窗 "Add Client Certificate" + 说明（相对路径存储） | ClientCertSettings Modal | | 已有 | B5：Modal + 相对路径说明 |
| ST-138 | 集合证书 / 弹窗 "Domain"（https:// grpcs:// wss:// 前缀轮播，placeholder "example.org"） | ClientCertSettings | | 部分 | B5：前缀轮播；匹配同 cert-utils：可选 https/grpcs/wss 前缀限定协议，* 匹配任意文本（api-*.x），可选端口；Rust 要求整个主机匹配（JS 正则无尾锚）；无法使用的域名跳过该证书并在请求报告中警告，不影响其他请求；gRPC/WebSocket 连接同样按域名使用客户端证书。R3 复核：Rust 要求整个主机匹配，JS 正则无尾锚 |
| ST-139 | 集合证书 / 弹窗 "Type" 单选 "Cert & Key" / "PFX" | ClientCertSettings | | 已有 | "PEM"/"PKCS#12" |
| ST-140 | 集合证书 / 弹窗 "Cert file"、"Key file"、"PFX file" 选择 + "Remove file" | ClientCertSettings CertFileInput | | 已有 | B5：Choose file + Remove file，存相对路径（同 JS path.relative，两侧先解析真实路径）；文件在集合外时显示警告：引擎只在本机网络覆盖中使用集合外的密钥（集合外密钥只在本机覆盖中使用，按 D5） |
| ST-141 | 集合证书 / 弹窗 "Passphrase"（secret + SensitiveFieldWarning） | ClientCertSettings | | 部分 | B15：另显示 SensitiveFieldWarning（RQ-116）；B5：明文口令只提示不发送（dotenv 策略）；明文不可显示，dotenv 引用可显示 |
| ST-142 | 集合证书 / 弹窗 "Add" / Cancel + 表单校验 | ClientCertSettings | 确认添加 | 已有 | B5：提交后显示校验错误 |
| ST-143 | 集合证书 / "Save" | ClientCertSettings | 保存 bruno.json | 已有 | B5 |
| ST-144 | 集合 HTTP / 标题 "HTTP Settings" + "HTTP Version"(Beta) 下拉 Inherit (X) / Auto / HTTP/1.1 / HTTP/2 + "Save" | CollectionSettings/HttpSettings | 集合级 HTTP 版本 | 已有 | B5：同 resolveHttpVersion：Inherit 取应用偏好；引擎按请求应用，每种版本的客户端随会话缓存（共享 cookie）；B9：Inherit 显示并采用 Preferences > General 的 HTTP 版本 |
| ST-145 | 集合 GraphQL / 标题 "GraphQL Settings" + "HTTP Version"(Beta) 下拉 + "Save" | CollectionSettings/GraphqlSettings | GraphQL 请求 HTTP 版本 | 已有 | B5：GraphQL 请求与 schema 拉取使用；Inherit 同 HTTP（HTTP/1.1） |
| ST-146 | FolderSettings / 入口（侧栏文件夹 "Settings" → folder-settings 标签） | RequestTabPanel:542 | 打开文件夹设置 | 已有 | B5：侧栏文件夹菜单 "Settings" → 文件夹设置标签（app/folder.rs）；同时只开一个；有未保存改动时关闭或打开另一文件夹设置会弹 JS ConfirmFolderClose 同款确认框（"Hold on.."，Don't Save / Cancel / Save）；切换集合/退出时计入未保存草稿 |
| ST-147 | FolderSettings / 页签 "Headers" + 计数 | FolderSettings/index.js | | 已有 | B5：folderconfig.rs tab_mark |
| ST-148 | FolderSettings / 页签 "Script" + 圆点 | FolderSettings/index.js | | 已有 | B5 |
| ST-149 | FolderSettings / 页签 "Test" + 圆点 | FolderSettings/index.js | | 已有 | B5 |
| ST-150 | FolderSettings / 页签 "Vars" + 计数 | FolderSettings/index.js | | 已有 | B5 |
| ST-151 | FolderSettings / 页签 "Auth" + 圆点 | FolderSettings/index.js | | 已有 | B5：同 hasEffectiveAuth：有效模式（自身模式；inherit 时取继承来源的模式）不是 none/inherit 时圆点 |
| ST-152 | FolderSettings / 页签 "Docs" + DocsAction | FolderSettings/index.js | | 已有 | B5：Edit/Preview 切换 |
| ST-153 | FolderSettings / 页签 "Settings" + 圆点（有 tags） | FolderSettings/index.js | | 已有 | B5 |
| ST-154 | FolderSettings / AI 助手按钮（Script/Test/Docs） | SettingsAiAssist | | 缺失 | B5：按决策 D2 不做 AI 助手 |
| ST-155 | FolderSettings Headers / 说明 "Request headers that will be sent with every request inside this folder." + 表格 + Bulk Edit + "Save" | FolderSettings/Headers | | 已有 | B5：复用 headers 表 + Bulk Edit |
| ST-156 | FolderSettings Script / 说明 "Pre and post-request scripts that will run before and after any request inside this folder is sent." + Pre/Post 子页签 + "Save" | FolderSettings/Script | | 已有 | B5 |
| ST-157 | FolderSettings Tests / 说明 "These tests will run any time a request in this folder is sent." + 编辑器 + "Save" | FolderSettings/Tests | | 已有 | B5 |
| ST-158 | FolderSettings Vars / "Pre Request" / "Post Response" 表 + "Save" | FolderSettings/Vars | | 已有 | B5 |
| ST-159 | FolderSettings Auth / 说明 + 模式下拉（多 "Inherit"）+ 各模式表单 + "Save" | FolderSettings/Auth, AuthMode | | 已有 | B5：editor::auth_form(AuthOwner::Folder)，含 OAuth2 |
| ST-160 | FolderSettings Auth / Inherit 态 "Auth inherited from {name}:" + 跳转源链接 | RequestPane/Auth/InheritedAuth | 显示并打开继承来源 | 部分 | B5：显示来源名 + 模式并可跳到集合/上级文件夹 Auth；不展示继承来的字段值 |
| ST-161 | FolderSettings Docs / DocsEditor + 编辑态 "Save" | FolderSettings/Documentation | | 已有 | B5：Markdown 预览，双击进入编辑 |
| ST-162 | FolderSettings Settings / 说明 "Configure settings for this folder." | FolderSettings/Settings | | 已有 | B5 |
| ST-163 | FolderSettings Settings / Tags 输入（placeholder "e.g. Production ready"）+ 自动补全 + 标签 "Remove tag" + 继承标签显示 | FolderSettings/Settings/Tags + TagList | | 部分 | B5：复用请求 tag_list（自动补全、可删 chip、继承标签）；该页额外有 Save 按钮。R3 复核：该页多一个 JS 没有的 Save 按钮 |
| ST-164 | Preferences / 入口：状态栏 "Open Preferences"、Cmd/Ctrl+,、LargeResponseWarning 链接 → preferences 标签页 | StatusBar, Hotkeys | 打开首选项 | 已有 | B9：状态栏齿轮、菜单 "Preferences"、Cmd/Ctrl+,、大响应警告链接 → Preferences 标签页（prefs/page.rs） |
| ST-165 | Preferences / 左侧页签 "General" | Preferences/index.js |  | 已有 | B9 |
| ST-166 | Preferences / 左侧页签 "Themes" | Preferences/index.js |  | 已有 | B9 |
| ST-167 | Preferences / 左侧页签 "Display" | Preferences/index.js |  | 已有 | B9 |
| ST-168 | Preferences / 左侧页签 "Proxy" | Preferences/index.js |  | 已有 | B9：嵌入 App defaults 代理表单，改动有效即保存 |
| ST-169 | Preferences / 左侧页签 "Client Certificates" | Preferences/index.js |  | 已有 | B9：嵌入 App defaults 客户端证书表单，改动有效即保存 |
| ST-170 | Preferences / 左侧页签 "Keybindings" | Preferences/index.js |  | 已有 | B9 |
| ST-171 | Preferences / 左侧页签 "AI" | Preferences/index.js |  | 缺失 | B9：按 D2 不做，页签不显示 |
| ST-172 | Preferences / 左侧页签 "Cache" | Preferences/index.js |  | 缺失 | B9：Rust 无文件缓存/搜索缓存/TLS 会话缓存开关，页签不显示 |
| ST-173 | Preferences / 左侧页签 "Support" | Preferences/index.js |  | 已有 | B9 |
| ST-174 | Preferences / 左侧页签 "Beta" | Preferences/index.js |  | 已有 | B9 |
| ST-175 | General / 标题 "General Settings"；分组 Requests, Certificates, Cookies & Authorization, Auto Save, Response, Default Location | Preferences/General + SettingsLayout | 分组布局 | 已有 | B9：标题与六个分组同 JS |
| ST-176 | General / "HTTP Version"(Beta) 下拉 Auto / HTTP/1.1 / HTTP/2，hint "Select the HTTP version to use for sending the request" | General | 全局 HTTP 版本 | 已有 | B9：存 request.httpVersion，集合 Inherit 与无集合请求采用该值 |
| ST-177 | General / "Request Timeout (ms)" + 校验 | General | 全局默认超时 | 已有 | B9：同 JS 校验文案；继承超时的请求采用该值 |
| ST-178 | General / "SSL/TLS Certificate Verification" 复选框 | General | 关闭证书校验 | 已有 | B9：关闭后 HTTP（reqwest）与 WS/gRPC/HTTPS 代理隧道（rustls）都不校验证书和主机名 |
| ST-179 | General / "Use Custom CA Certificate" 复选框 | General | 启用自定义 CA | 已有 | B9 |
| ST-180 | General / CA 文件 "Select File"、文件名显示、"Remove custom CA certificate" | General | 选择/清除 CA 文件 | 已有 | B9："Select File" / 文件名 + "Remove custom CA certificate"；启用但未选文件时不生效（不再报错） |
| ST-181 | General / "Keep Default CA Certificates"（嵌套，仅自定义 CA 时可用） | General | 是否保留系统 CA | 已有 | B9：仅启用且已选 CA 文件时可用；关闭后只信任该 CA |
| ST-182 | General / "Store Cookies automatically" | General | 存储 cookie 开关 | 已有 | B9：关闭后响应的 Set-Cookie 不入 jar（Native 无脚本 cookie API） |
| ST-183 | General / "Send Cookies automatically" | General | 发送 cookie 开关 | 已有 | B9：关闭后请求不带 jar 中的 cookie |
| ST-184 | General / "Use System Browser for OAuth2 Authorization" | General | OAuth2 用系统浏览器 | 部分 | B9：选项可存取；Rust OAuth2 按 D3 始终用系统浏览器 + 回环回调 |
| ST-185 | General / "Enable Auto Save" | General | 自动保存开关 | 部分 | B9：自动保存有文件的请求标签；集合/文件夹设置、环境草稿未自动保存 |
| ST-186 | General / "Auto Save Delay (ms)"（≥500 校验，未启用时禁用） | General | 自动保存间隔 | 已有 | B9：≥500 校验、未启用时禁用，停止编辑满延迟后保存 |
| ST-187 | General / "Max Preview Size (in MB)" + InfoTip "Higher limits may impact performance and memory usage." | General | 响应预览上限 | 已有 | B9：InfoTip 同 JS，上限 500 MB，留空保持原值 |
| ST-188 | General / "Default Location" 输入（placeholder "Click to browse for default location"）+ "Browse" | General | 新工作区/集合默认路径 | 已有 | B9：只读输入（placeholder "Click to browse for default location"，点击或 Browse 选目录）；B14/B15c 起是 Create Workspace、新建集合、克隆等的默认位置，同 JS |
| ST-189 | General / 首选项自动保存（防抖 + Yup 校验错误） | General formik + debounce | 无保存按钮，改动即存 | 已有 | B9：改动即存（无防抖）；任一字段无效时整表不保存（含 Enable Auto Save 与 Default Location），离开字段后显示错误 |
| ST-190 | Themes / 标题 "Appearance" + 模式按钮 Light / Dark / System | Preferences/Themes | 切换明暗/跟随系统 | 已有 | B9：Light / Dark / System（跟随系统明暗） |
| ST-191 | Themes / "Light Theme" 变体卡片（light, light-monochrome, light-pastel, catppuccin-latte, gruvbox-light-soft/medium/hard, vscode-light, cyberdream-light） | Themes + themes/index.js | 选择浅色主题 | 已有 | B9：9 套浅色主题卡片（预览按主题配色绘制），调色板由 JS 主题对象生成（palettes.rs） |
| ST-192 | Themes / "Dark Theme" 变体卡片（dark, dark-monochrome, dark-pastel, catppuccin-frappe/macchiato/mocha, gruvbox-dark-*, nord, dracula, vscode-dark, cyberdream-dark） | Themes | 选择深色主题 | 已有 | B9：13 套深色主题卡片 |
| ST-193 | Display / 标题 "Display" + "Code Editor Font" 文本框 | Display/Font | 代码字体（防抖保存） | 已有 | B9：按字体名在系统字体目录查找（名称或 Name-Regular），用于代码编辑器；离开输入框时生效 |
| ST-194 | Display / "Font Size" 数字框 | Display/Font | 代码字号 | 部分 | B9：1–32 夹取，代码编辑器生效；响应体查看器行高固定仍为 13px |
| ST-195 | Display / "Interface Zoom" 下拉 50%–150% + 选中勾 | Display/Zoom | 界面缩放 | 已有 | B9：50%–150% 下拉 + 勾选 |
| ST-196 | Display / 缩放重置按钮（非 100% 时显示） | Display/Zoom | 恢复 100% | 已有 | B9：非 100% 时显示重置按钮 |
| ST-197 | Prefs Proxy / 标题 "Proxy Settings" | Preferences/ProxySettings |  | 已有 | B9 |
| ST-198 | Prefs Proxy / "Mode" 分段 Off / Custom / System Proxy / PAC | ProxySettings PROXY_MODE_OPTIONS | | 已有 | "Direct"/"Manual"/"System"/"PAC" |
| ST-199 | Prefs Proxy / System Proxy 面板：标题+加载转圈、说明、错误 "Error loading system proxy settings"、"Proxy source:" | ProxySettings/SystemProxy | 展示系统代理来源 | 已有 | B20：network/system_proxy.rs 面板标题+转圈、说明、错误、"Proxy source:"；读取在后台线程 |
| ST-200 | Prefs Proxy / System Proxy 只读字段 http_proxy, https_proxy, no_proxy, pac_url + 提示 "These values cannot be directly updated in Bruno…" | SystemProxy | 展示 | 部分 | B20：四个只读字段 + 提示同 JS；按 D38 仅环境变量 + Windows 注册表（Internet Settings / HKCU\Environment），无 macOS scutil、Linux gsettings/KDE、netsh |
| ST-201 | Prefs Proxy / System Proxy "Refresh" + "Last refreshed:" | SystemProxy | 强制重新读取 | 部分 | B20："Refresh" + "Last refreshed: dd Mon yyyy, hh:mm AM"；Windows 上显示 UTC 时间 |
| ST-202 | Prefs Proxy / Custom "Protocol" HTTP/HTTPS/SOCKS4/SOCKS5 | ProxySettings | | 部分 | 多 SOCKS5H |
| ST-203 | Prefs Proxy / Custom "Hostname"、"Port" | ProxySettings | | 已有 | |
| ST-204 | Prefs Proxy / "Proxy authentication"、"Username" | ProxySettings | | 已有 | |
| ST-205 | Prefs Proxy / "Password" + "Show password"/"Hide password" | ProxySettings | | 部分 | 必须为 {{process.env.X}} 引用，无眼睛 |
| ST-206 | Prefs Proxy / "Proxy bypass" + 说明 | ProxySettings | | 已有 | "Bypass" |
| ST-207 | Prefs Proxy / PAC "URL" / "File" 切换 | ProxySettings | 切换输入方式 | 部分 | 单一 "PAC URL or file" 字段 + "Browse…" |
| ST-208 | Prefs Proxy / PAC URL 输入（placeholder "https://example.com/proxy.pac"）/ File "Select File" + 描述 | ProxySettings | | 部分 | 同上 |
| ST-209 | Prefs Proxy / PAC "Refetch" | ProxySettings handleRefreshPac | 重新下载 PAC | 部分 | B20：PAC 来源非空时显示 "Refetch"，清掉每个集合会话缓存的 PAC 脚本，下次请求重新下载；toast "PAC cache refreshed"/"Failed to refresh PAC cache" |
| ST-210 | Prefs Proxy / 自动保存（防抖） | ProxySettings |  | 已有 | B9：改动有效即保存（无效时显示错误不保存）；设置变化不再清空 cookie |
| ST-211 | Prefs 证书 / 标题 + 说明 "Add client certificates to be used for specific domains." | Preferences/ClientCertSettings |  | 已有 | B9 |
| ST-212 | Prefs 证书 / 列表、空态、启用开关、"Remove certificate"、Passphrase 显隐 | Preferences/ClientCertSettings | 与集合证书相同交互，立即保存 | 部分 | B9：改动有效即保存；启用为复选框；Passphrase 仍须为 {{process.env.X}} 引用（D7） |
| ST-213 | Prefs 证书 / "Add Client Certificate" 弹窗（说明：绝对路径、Domain、Type、文件、Passphrase、"Add"） | Preferences/ClientCertSettings | | 部分 | 内联新增，"Use absolute file paths for app defaults." |
| ST-214 | Keybindings / 标题 "Keybindings" + 全局启用 ToggleSwitch | Preferences/Keybindings | 启用/停用所有快捷键 | 已有 | B9：标题 + 全局开关（关闭后所有快捷键不响应） |
| ST-215 | Keybindings / "Reset Default" + toast "All shortcuts have been reset to default" | Keybindings | 全部恢复默认 | 已有 | B9：无自定义时禁用；toast 同 JS |
| ST-216 | Keybindings / 表格 "Command" / "Keybinding"，按分组标题 | Keybindings | 展示键帽（按 OS） | 已有 | B9：分组表头与键帽按 OS（⌘ / Ctrl / Super） |
| ST-217 | Keybindings / 行编辑 "Customize keys"：录制组合键（最多 3 键）、Backspace/Delete 清空、错误 "Shortcut can't be empty." 与冲突提示、成功闪烁 | Keybindings | 自定义快捷键 | 已有 | B9：录制最多 3 键、Backspace/Delete 清空、同 JS 校验（保留键、冲突、修饰键规则）、成功闪烁；Esc 取消；错误显示在输入框右侧而非浮层；另保留文本编辑键（⌘/Ctrl+A、方向键、Home/End、PageUp/Down、Backspace 组合） |
| ST-218 | Keybindings / 行 "Reset to default" | Keybindings | 单项恢复 | 已有 | B9：删除覆盖项恢复默认 |
| ST-219 | Keybindings / 只读 "Reserved shortcut"（锁图标）+ 空态 "No key bindings available" | Keybindings |  | 已有 | B9：只读行悬停显示锁；本 OS 无可列行时显示空态 "No key bindings available"（存空值的行不列出，同 JS） |
| ST-220 | 快捷键/Tabs：Close Tab ⌘W, Close All Tabs ⌘⇧W, Save ⌘S, Save All Tabs ⌘⇧S, Save All in Workspace ⌥⇧S, Reopen Last Closed Tab ⌘⇧T, Switch to Tab at Position ⌘1–⌘8, Switch to Last Tab ⌘9, Previous/Next Tab ⌘⇧[ / ⌘⇧], Move Tab Left/Right ⌘[ / ⌘] | providers/Hotkeys/keyMappings.js | 默认绑定 | 已有 | B9/B14：Close Tab、Close All Tabs、Save、Save All Tabs、Save All in Workspace（Alt+Shift+S，B14）、Reopen Last Closed Tab、Switch to Tab 1–8/Last、Previous/Next Tab、Move Tab Left/Right 全部按键位表生效 |
| ST-221 | 快捷键/Sidebar：Search Sidebar ⌘F, Copy Item ⌘C, Paste Item ⌘V, Clone Item ⌘D, Rename Item ⌘R, Collapse Sidebar ⌘\ | keyMappings.js |  | 部分 | B9/B23：Search Sidebar ⌘F（B23）、Copy/Paste、Clone、Rename、Collapse Sidebar 全部生效；差异：焦点在任何文字输入框时 ⌘F 不触发（D48③） |
| ST-222 | 快捷键/Requests：Send Request ⌘↵, Change Orientation ⌘J, Prettify ⌥⇧F | keyMappings.js |  | 已有 | B15：Prettify 快捷键已生效（见 RQ-077）；Send Request、Change Orientation 同 B9 |
| ST-223 | 快捷键/Editor：Trigger Autocomplete ⌥Space | keyMappings.js |  | 部分 | B9：补全仍为 B7 的固定 Ctrl/Alt+Space，不读键位表 |
| ST-224 | 快捷键/Collections & Environment：Import Collection ⌘O, Open Collection Folder ⌘⇧O, Edit Environment ⌘E, New Request ⌘N | keyMappings.js |  | 部分 | B9：Edit Environment、New Request、Open Collection Folder 生效；Import Collection 暂同打开目录（B12） |
| ST-225 | 快捷键/Search：Global Search ⌘K | keyMappings.js |  | 已有 | B23：Global Search ⌘K / Ctrl+K 已接到全局搜索（SH-222），可在 Keybindings 页修改 |
| ST-226 | 快捷键/View：Zoom In ⌘=, Zoom Out ⌘-, Reset Zoom ⌘0 | keyMappings.js |  | 已有 | B9：键位表驱动并持久化 |
| ST-227 | 快捷键/Developer Tool：Open in Terminal ⌘T | keyMappings.js | | 已有 | B14：键位表 openTerminal（⌘T / Ctrl+T）打开系统终端，规则见 SH-224（D19） |
| ST-228 | 快捷键/Others：Open Preferences ⌘, / Close Bruno ⌘Q | keyMappings.js |  | 已有 | B9：Open Preferences、Close Bruno |
| ST-229 | AI / 标题 "AI" + Beta 徽章 + 子页签 "Configuration" / "Autocomplete" / "Security" | Preferences/AI | | 缺失 | |
| ST-230 | AI Config / "AI Features" 总开关 + 说明 "Turn on to configure providers and models. Your keys stay local." + 关闭时提示 | Preferences/AI | | 缺失 | |
| ST-231 | AI Config / "Providers" 列表：ProviderCard 开关、"API Key"、Replace key / Remove key / Test connection / Cancel、"Models" 逐个开关 | Preferences/AI/ProviderCard | | 缺失 | |
| ST-232 | AI Config / GitHub Copilot 卡：设备码 "Copy code"、"Use GitHub CLI"、"Refresh models"、"Sign out"、Cancel | Preferences/AI/CopilotProviderCard | | 缺失 | |
| ST-233 | AI Config / "OpenAI-Compatible Endpoints" + "Add endpoint" + 说明 | Preferences/AI | | 缺失 | |
| ST-234 | AI Config / 兼容端点卡：Display name、Base URL、API Key、"Chat Completions"/"Responses API"、Models（Model id / Label）增删、Test connection、删除端点 | Preferences/AI/CompatEndpointCard | | 缺失 | |
| ST-235 | AI Autocomplete / "Inline Autocomplete" 开关、"Model"（"Auto (fastest available)"）、"Trigger"（Aggressive / Debounced / Manual）、"Keymap"（Tab / Esc） | Preferences/AI/AutocompletePane | | 缺失 | |
| ST-236 | AI Security / "Redact sensitive header values"、"Custom redacted headers"、"Redact sensitive body keys"、"Redact secret variable values"、"Custom redacted variables"、"Redact response values" | Preferences/AI/SecurityPane | | 缺失 | |
| ST-237 | Cache / 标题 "Cache" + "File cache"(Beta) 开关 + 说明 + "Clear cache" | Preferences/Cache |  | 缺失 | B20 复查：Rust 无文件缓存，不做 |
| ST-238 | Cache / "Search cache" 说明 + "Clear search cache" | Preferences/Cache |  | 缺失 | B20 复查：Rust 无搜索缓存，不做 |
| ST-239 | Cache / "SSL session cache" 开关 + 说明 + "Clear cache" | Preferences/Cache |  | 缺失 | B20 复查：Rust 连接池常开，无 SSL 会话缓存开关，不做 |
| ST-240 | Support / 标题 "Support"；"Help" 组："Documentation"、"Report Issues"（外链+描述） | Preferences/Support | 打开外部链接 | 已有 | B9：用系统浏览器打开 |
| ST-241 | Support / "Community" 组："GitHub"、"Discord"、"Twitter"、"LinkedIn" | Preferences/Support | 打开外部链接 | 已有 | B9 |
| ST-242 | Beta / 标题 "Beta Features" + 列表 AI Assistant / File cache / Akamai EdgeGrid / HTTP/2 + 跳转 "Go to AI/Cache/General settings" + "View docs" + 空态 | Preferences/Beta |  | 部分 | B9：列出 Akamai EdgeGrid、HTTP/2 及 "Go to General settings" / "View docs"；AI Assistant（D2）与 File cache 不列 |
| ST-243 | JS 沙箱 / 集合头触发图标（盾牌/代码）+ ToolHint "Safe Mode"/"Developer Mode" | SecuritySettings/JsSandboxMode | 打开沙箱菜单 | 部分 | app/chrome.rs 盾牌按钮 "Script permissions" |
| ST-244 | JS 沙箱 / 菜单标题 "JavaScript Sandbox" | JsSandboxMode | | 已有 | B20：盾牌菜单标题 "JavaScript Sandbox" |
| ST-245 | JS 沙箱 / 选项 "Safe Mode" + "Recommended" + 描述 | JsSandboxMode | 单选 | 部分 | Rust 默认即安全沙箱，无该选项文案 |
| ST-246 | JS 沙箱 / 选项 "Developer Mode" + 警告 "Use only if you trust the authors of the collection" + 描述 | JsSandboxMode | 单选 | 部分 | "Collection modules" 复选框（仅允许本地 CommonJS/JSON 模块）；B20 起按集合存入本地偏好（ST-247），无 Developer Mode 文案与警告 |
| ST-247 | JS 沙箱 / 持久化到集合 securityConfig + 失败 toast "Failed to update sandbox mode" | JsSandboxMode | | 部分 | B20：选择按集合路径存到本地偏好（同 JS 存 app 本地），立即保存，失败回退并 toast "Failed to update sandbox mode"；选项仍为 "Collection modules" 复选框（ST-245/246） |
| ST-248 | InheritableSettingsInput / "Timeout (ms)" 继承占位（Preferences 值）、Override 按钮、Inherit 按钮、"Inherited from Preferences" 来源链接 | components/InheritableSettingsInput（RequestPane/Settings 使用） | 请求超时继承全局 | 已有 | B9：继承占位与 Override/Inherit 采用 Preferences 的超时（RQ-142）；信息图标悬停/点击显示 "Inherited from Preferences"，点 "Preferences" 打开 Preferences > General |
| ST-249 | SettingsInput / "Max Redirects" + 说明 | components/SettingsInput | 数字输入 | 已有 | "Maximum redirects" DragValue |
| ST-250 | ToggleSwitch（证书、Keybindings、AI、Cache 使用） | components/ToggleSwitch | 开关控件 | 部分 | Rust 用 checkbox 代替，视觉不同 |
| ST-251 | CheckboxSetting / SettingsGroup / SettingsField / FormField / SegmentedControl / SettingsHeader 布局 | Preferences/SettingsLayout 等 | 统一表单样式（标签、描述、错误） | 已有 | B9：偏好设置页的分组/字段/提示/错误布局 |
| ST-252 | RadioButton（设置区未使用；用于 GenerateDocumentation / ResponseExample） | components/RadioButton | 单选 | 已有 | P0 复核：设置区不用；消费方（GenerateDocumentation、ResponseExample）用 egui 原生单选，行为相同 |
| ST-253 | Accordion（设置区未使用；用于 Cookies） | components/Accordion | 折叠面板 | 已有 | P0 复核：设置区不用；消费方（Cookies）用 egui CollapsingHeader，行为相同 |
| ST-254 | SensitiveFieldWarning（Auth/Proxy/证书密钥字段） | components/SensitiveFieldWarning | 明文密钥警告并可一键替换为 secret 变量 | 部分 | B15/B20：Auth/Proxy/证书密钥字段的警告图标与文案（RQ-116），浮层 "Mark as secret" 一键改为 secret 变量（B20）；差异：值移入 .env（D37①） |

## Notes

- Rust 额外存在、JS 没有的：集合设置内 "Environments" 页签、Overview 的 "Auth" 行与 "Manage .env files" 链接、证书 "Move up"、PAC 回退说明、"Override the collection file on this device"。需决定保留还是对齐 JS。
- 需要用户决定：集合代理/证书在 Rust 中故意不写 bruno.json（本机覆盖 + 密码必须是 {{process.env}} 引用）。如果要完全复刻 JS，需要接受把明文密码写进集合文件。
- egui 难点：tiptap 富文本编辑器（工具栏、表格菜单、链接浮层）在 egui 中没有现成组件，工作量很大，建议先做 Markdown 源码 + 更完整的预览渲染。
- egui 难点：带 {{var}} 高亮/补全的 SingleLineEditor、CodeEditor 语法高亮与 lint、可拖拽排序与可调列宽的表格，都需要自定义控件。
- egui 难点：22 套主题变体需要把 JS 的 theme token 映射到 egui Visuals；"System" 模式依赖 eframe 系统主题检测。
- egui 难点：快捷键录制（keydown/keyup、最多 3 键、冲突检测）需自己实现；macOS 下 Cmd 按住时的 keyup 问题在 egui 中表现不同。
- 需要用户决定：AI 整个分区（Providers、Copilot 登录、兼容端点、自动补全、脱敏）与 Cache、Support、Beta 页签是否在复刻范围内；它们依赖 Electron 主进程能力（密钥加密存储、文件缓存、系统代理读取）。
- 需要用户决定：JS 沙箱 "Developer Mode"（文件系统和系统命令）在 Rust 脚本引擎中没有对应能力，当前只有 "Collection modules"。
- Display/Theme 组件（Light/Dark/System 单选）在 JS 中已不被 Display 引用，未列为独立行。
- OAuth2/OAuth1 详细字段复用请求级组件，逐字段对比见 request-auth 清单，避免重复。
