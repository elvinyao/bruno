# 03 · 非 HTTP 协议（GraphQL / gRPC / WebSocket / SSE）UI 对照清单

范围：GraphQL 请求面板、Query Builder、Docs Explorer；gRPC 地址栏、方法/Proto 管理、消息编辑、响应；WebSocket 地址栏、消息编辑、设置、消息列表；HTTP 流式（SSE）响应；新建请求时的类型选择。
JS 来源路径均相对 `packages/bruno-app/src/components/`（Docs Explorer 位于 `packages/bruno-graphql-docs/src/components/`）。Rust 位置相对 `native/src/`。
共用组件（Headers 表格、Auth 各模式表单、Vars/Script/Tests/Assert/Settings 页签内部、Docs 编辑器、Timeline 通用部分）只在此登记“该协议是否提供入口”，其内部细节归其他清单。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| PR-001 | 新建请求 › 类型单选 `HTTP` | Sidebar/NewRequest/index.js | New Request 模态框中选择 HTTP 类型 | 部分 | app/chrome.rs `New request` 直接新建 HTTP 标签页，无模态框与类型选择 |
| PR-002 | 新建请求 › 类型单选 `GraphQL` | Sidebar/NewRequest/index.js | 创建 graphql-request（独立 .bru 类型） | 部分 | 无类型选择；editor.rs `graphql_choice` 在方法菜单/Body FORMAT 中把 HTTP 请求切成 body_type=graphql（并强制 POST） |
| PR-003 | 新建请求 › 类型单选 `gRPC` | Sidebar/NewRequest/index.js | 创建 grpc-request，URL 行隐藏 HTTP 方法选择器 | 部分 | 需切到顶部菜单 `gRPC` 页面再点 `New`（grpc/mod.rs controls）；不在集合中建文件，保存时才选路径 |
| PR-004 | 新建请求 › 类型单选 `WebSocket` | Sidebar/NewRequest/index.js | 创建 ws-request，URL 行隐藏方法选择器 | 部分 | 顶部菜单 `WebSocket` 页面 `+ New`（ws/mod.rs draw）；同上无模态框 |
| PR-005 | 新建请求 › 类型单选 `From cURL` + 文本框 `Enter cURL request here..` | Sidebar/NewRequest/index.js | 粘贴 curl 命令生成请求，校验 curl 可解析 | 缺失 | native 全局无 cURL 导入 |
| PR-006 | 新建请求 › From cURL 类型下拉 `HTTP` / `GraphQL` | Sidebar/NewRequest/index.js | 自动识别 curl 是否为 GraphQL（body 含 query 等），可手动改 | 缺失 | — |
| PR-007 | 新建请求 › URL 框粘贴 curl 自动切换 From cURL | Sidebar/NewRequest/index.js handlePaste | 在 URL 中粘贴以 curl 开头文本时自动切换类型并识别 | 缺失 | — |
| PR-008 | 新建请求 › `Request Name` / `File Name` / `Options › Show Filesystem Name` / `Cancel` / `Create` | Sidebar/NewRequest/index.js | 名称、文件名（可编辑/还原）、高级选项、创建并 toast `New request created!` | 缺失 | gRPC/WS 页面仅有名称输入框（`Request name`）+ `Save` 弹出文件对话框；细节归侧边栏清单 |
| PR-009 | GraphQL › 地址栏粘贴 curl 解析为 GraphQL | RequestPane/QueryUrl/index.js | 在 graphql 请求 URL 中粘贴 curl，填充 URL/headers/query/variables | 缺失 | — |
| PR-010 | GraphQL › 请求页签 `Query` | RequestPane/GraphQLRequestPane/index.js | 查询编辑器 + 底部可折叠 Variables | 已有 | editor.rs Section::Body 标签显示为 `GraphQL`，内部 graphql/ui.rs 子页 `Query` |
| PR-011 | GraphQL › 请求页签 `Headers` | GraphQLRequestPane | 请求头表格 | 已有 | editor.rs Headers（共用 HTTP） |
| PR-012 | GraphQL › 请求页签 `Auth`（有效认证时显示圆点） | GraphQLRequestPane | 认证配置；StatusDot 指示 | 部分 | editor.rs Auth 已有；页签无状态圆点 |
| PR-013 | GraphQL › 请求页签 `Vars` | GraphQLRequestPane | 请求变量 | 已有 | editor.rs Vars |
| PR-014 | GraphQL › 请求页签 `Script` | GraphQLRequestPane | 前/后置脚本 | 已有 | editor.rs Pre/Post（`Pre Request`/`Post Response`） |
| PR-015 | GraphQL › 请求页签 `Assert` | GraphQLRequestPane | 断言表 | 已有 | editor.rs Assertions |
| PR-016 | GraphQL › 请求页签 `Tests` | GraphQLRequestPane | 测试脚本 | 已有 | editor.rs Tests |
| PR-017 | GraphQL › 请求页签 `Docs` | GraphQLRequestPane | 请求文档（Markdown 编辑/预览） | 缺失 | native 请求编辑器无 Docs 页签 |
| PR-018 | GraphQL › 请求页签 `Settings` | GraphQLRequestPane | 请求级设置 | 已有 | editor.rs Settings（共用 HTTP） |
| PR-019 | GraphQL › 页签栏宽度不足时折叠为更多菜单 | ui/ResponsiveTabs | 响应式隐藏溢出页签 | 已有 | editor.rs `More request tabs`（ChevronsRight 弹出菜单） |
| PR-020 | GraphQL › Query 工具栏 `Prettify`（魔杖图标） | GraphQLRequestPane handlePrettify | prettier 格式化 query，同时格式化 Variables JSON；toast `Query prettified` | 缺失 | graphql/ui.rs 无格式化 |
| PR-021 | GraphQL › Query 工具栏 `Show Query Builder` / `Hide Query Builder` | GraphQLRequestPane | 切换左侧可视化 Query Builder | 缺失 | — |
| PR-022 | GraphQL › Query 工具栏 `More actions`（三点菜单） | GraphQLRequestPane queryMenuItems | 打开含 Docs / 加载 schema 的菜单 | 部分 | native 改为子页按钮 `Query`/`Variables`/`Schema`（graphql/ui.rs toolbar） |
| PR-023 | GraphQL › 菜单项 `Docs` | GraphQLRequestPane | 切换右侧 Documentation Explorer 面板 | 部分 | 子页 `Schema` 内嵌浏览器，不是可并排的侧面板 |
| PR-024 | GraphQL › 菜单项 `Load from Introspection` / `Refresh from Introspection` | GraphQLRequestPane + useGraphqlSchema | 执行内省请求加载 schema；加载中禁用 | 已有 | graphql/ui.rs Schema 子页 `Fetch schema` / `Refresh`，运行中禁用；悬停说明 |
| PR-025 | GraphQL › 菜单项 `Load from File` | useGraphqlSchema loadSchemaFromFile | 从本地 .graphql/.json 文件加载 schema | 缺失 | — |
| PR-026 | GraphQL › schema 加载提示 toast | useGraphqlSchema | `GraphQL Schema loaded successfully`、校验警告、`Error occurred while loading GraphQL Schema: …` | 部分 | 错误以红字显示在 Schema 子页（graphql/ui.rs explorer），无成功提示/校验警告 |
| PR-027 | GraphQL › schema 按 endpoint 缓存（localStorage） | useGraphqlSchema | 重启后同一 URL 自动恢复 schema | 缺失 | graphql/ui.rs toolbar：URL 变化即清空 schema，不持久化 |
| PR-028 | GraphQL › Query 编辑器 行号 | RequestPane/QueryEditor | 显示行号 | 已有 | editor.rs `code()` 绘制行号 |
| PR-029 | GraphQL › Query 编辑器 语法高亮/主题 | QueryEditor（mode graphql） | GraphQL 高亮，深色 monokai | 缺失 | `code()` 为纯 TextEdit |
| PR-030 | GraphQL › Query 编辑器 schema 自动补全 | QueryEditor hintOptions、onHasCompletion | 输入字母自动弹提示；`Ctrl-Space`/`Cmd-Space`/`Alt-Space`/`Shift-Space` 手动触发；提示带类型与描述 | 缺失 | — |
| PR-031 | GraphQL › Query 编辑器 lint 校验 | QueryEditor lint | 依据 schema 标注错误 | 缺失 | 仅发送时 graphql/mod.rs `operations()` 报解析错误 |
| PR-032 | GraphQL › Query 编辑器 悬停信息 / 点击跳转文档 | QueryEditor info/jump | 悬停显示字段说明；点击打开 Docs Explorer 定位到该类型/字段 | 缺失 | — |
| PR-033 | GraphQL › Query 编辑器 代码折叠 | QueryEditor foldGutter | 折叠块 | 已有 | B7b：GraphQL Query 编辑器（codeedit Mode::GraphQl）括号折叠（跳过字符串、`"""` 块字符串与 `#` 注释）、Ctrl/Cmd+Y/I、`#` 注释切换；Query 仍无 GraphQL 语法着色 |
| PR-034 | GraphQL › Query 编辑器 自动闭合括号/匹配括号 | QueryEditor | autoCloseBrackets、matchBrackets | 缺失 | — |
| PR-035 | GraphQL › Query 编辑器 查找栏 | QueryEditor CodeMirrorSearch | Ctrl/Cmd+F 打开搜索替换栏 | 缺失 | — |
| PR-036 | GraphQL › Query 编辑器 快捷键 `Shift-Ctrl-P` / `Shift-Ctrl-F` / 全局 Prettify `Alt+Shift+F` | QueryEditor extraKeys、useKeybinding('prettify') | 格式化 query | 缺失 | — |
| PR-037 | GraphQL › Query 编辑器 粘贴时规范化特殊空白 | QueryEditor _onBeforeChange | 将   等替换为空格 | 缺失 | — |
| PR-038 | GraphQL › Query 编辑器 `Cmd/Ctrl+Enter` 发送、`Cmd/Ctrl+S` 保存 | RequestTabPanel useKeybinding | 发送/保存 | 已有 | app.rs 快捷键（Key::Enter / Key::S） |
| PR-039 | GraphQL › `Variables` 折叠区（标题按钮+箭头） | GraphQLRequestPane variables-header | 点击展开/折叠查询下方变量区 | 部分 | graphql/ui.rs 独立子页 `Variables`，不与 Query 同屏 |
| PR-040 | GraphQL › Variables 拖拽条调整高度 | GraphQLRequestPane variables-dragbar | 拖动改变高度，拖到 <40px 自动折叠 | 缺失 | — |
| PR-041 | GraphQL › Variables JSON 编辑器 | RequestPane/GraphQLVariables | JSON 模式、变量高亮与补全、Cmd+Enter 发送 | 已有 | B7：graphql/ui.rs Variables 用 codeedit JSON 模式（高亮、变量着色/悬停/补全、查找替换）；Cmd+Enter 走全局发送 |
| PR-042 | GraphQL › 操作选择 `OPERATION`（Auto/具体操作） | （JS 无） | — | 已有 | graphql/ui.rs `operation_picker`：native 额外功能，JS 无对应 UI，需确认是否保留 |
| PR-043 | GraphQL › 订阅（subscription）传输 | （JS 无） | JS 无订阅支持 | 已有 | graphql/mod.rs prepare（SSE）+ graphql/websocket.rs（graphql-transport-ws / graphql-ws）；工具栏提示 `HTTP for SSE · ws:// or wss:// for WebSocket`；native 额外 |
| PR-044 | GraphQL › 方法限制 GET/POST | （JS 不限制） | — | 已有 | editor.rs request_bar 对 graphql 仅列 GET/POST；native 额外限制 |
| PR-045 | GraphQL › 额外 `Params` 页签 | （JS GraphQL 无 Params 页签） | — | 已有 | editor.rs sections 仍显示 Params；与 JS 不一致，需决定是否隐藏 |
| PR-046 | GraphQL Query Builder › 侧栏宽度拖拽条 | GraphQLRequestPane query-builder-dragbar | 200–600px 可调，按标签页记忆 | 缺失 | — |
| PR-047 | GraphQL Query Builder › 搜索框 `Search operations...` | RequestPane/QueryBuilder/index.js | 按字段名过滤根字段，搜索时展开所有根类型 | 缺失 | — |
| PR-048 | GraphQL Query Builder › 根类型节点（Query/Mutation/Subscription + 字段数） | QueryBuilder/index.js | 展开/折叠；已有选择时其他根类型禁用 | 缺失 | — |
| PR-049 | GraphQL Query Builder › 字段勾选框 + 展开箭头 | QueryBuilder/FieldNode.js | 勾选字段即同步生成/修改查询文本；展开子字段 | 缺失 | — |
| PR-050 | GraphQL Query Builder › `ARGUMENTS` / `FIELDS` 分区 | FieldNode.js | 字段展开后列出参数与子字段 | 缺失 | — |
| PR-051 | GraphQL Query Builder › 参数勾选框 + 值输入 `Enter value`（必填 `!` 标记） | FieldNode.js ArgValueInput | 启用参数并填值，同步变量 | 缺失 | — |
| PR-052 | GraphQL Query Builder › 枚举/布尔参数下拉 `Select option`（true/false） | FieldNode.js ArgValueInput | 下拉选值 | 缺失 | — |
| PR-053 | GraphQL Query Builder › 列表参数多行输入 + 删除 `Remove item` | FieldNode.js ListArgValueInput | 末行自动追加空行，垃圾桶删除 | 缺失 | — |
| PR-054 | GraphQL Query Builder › Input Object 参数展开（`Expand`/`Collapse`）及子字段勾选/填值 | FieldNode.js InputObjectArgRow | 嵌套输入对象编辑 | 缺失 | — |
| PR-055 | GraphQL Query Builder › 复杂列表参数不支持提示图标 | FieldNode.js | 悬停 `List arguments for complex types are not currently supported.` | 缺失 | — |
| PR-056 | GraphQL Query Builder › Union 片段 `... on X` 勾选 | FieldNode.js / QueryBuilderTree.js | 选择联合类型分支 | 缺失 | — |
| PR-057 | GraphQL Query Builder › 空状态 `No Schema Loaded` + `Load from Introspection` / `Upload Schema File` | QueryBuilder/index.js | 无 schema 时引导加载 | 缺失 | — |
| PR-058 | GraphQL Query Builder › 失败状态 `Failed to Load Schema` + `Try Again` / `Upload Schema File` | QueryBuilder/index.js | 显示错误并重试 | 缺失 | — |
| PR-059 | GraphQL Query Builder › 横幅 `Multiple operations detected` | QueryBuilder/index.js | 多操作时提示无法同步 | 缺失 | — |
| PR-060 | GraphQL Query Builder › 空列表 `No matching fields.` / `No fields available.` | QueryBuilder/index.js | 过滤无结果提示 | 缺失 | — |
| PR-061 | GraphQL Query Builder › 错误边界 `Something went wrong` + `Try Again` | QueryBuilder/ErrorBoundary.js | 渲染异常兜底 | 缺失 | — |
| PR-062 | Docs Explorer › 右侧面板 + 关闭按钮 `✕`（Close Documentation Explorer） | RequestTabPanel/index.js | 浮层面板，按标签页记忆开关 | 部分 | graphql/ui.rs 以 `Schema` 子页替代，无独立面板与关闭按钮 |
| PR-063 | Docs Explorer › 标题栏返回按钮（显示上一级名称） | graphql-docs DocExplorer.tsx | 导航栈返回 | 缺失 | native 只有“当前选中类型”，无历史栈 |
| PR-064 | Docs Explorer › 标题（当前类型/字段名，根为 Documentation Explorer 标题） | DocExplorer.tsx | 显示当前位置 | 部分 | graphql/ui.rs 右侧显示 `kind name` 标题 |
| PR-065 | Docs Explorer › 搜索框 `Search {name}...` + 清除按钮 | DocExplorer/SearchBox.tsx | 在根或当前类型内搜索 | 部分 | graphql/ui.rs `Find type or field` + `Clear`，仅过滤类型列表 |
| PR-066 | Docs Explorer › 搜索结果（类型、字段、`other results`、`No results found.`） | DocExplorer/SearchResults.tsx | 点击类型/字段跳转 | 部分 | 过滤后左侧列表可点；无字段级结果，空时 `No matching types` |
| PR-067 | Docs Explorer › 根页 `root types`（query/mutation/subscription 链接） | DocExplorer/SchemaDoc.tsx | 显示 schema 描述与根类型 | 部分 | native 左侧列出全部类型，不区分根类型 |
| PR-068 | Docs Explorer › 类型页：描述、`fields`、参数、类型链接 | DocExplorer/TypeDoc.tsx | 字段列表，点击字段进入字段页，点击类型名进入类型页 | 部分 | graphql/ui.rs 显示描述与成员签名，点击跳到目标类型；无字段详情页 |
| PR-069 | Docs Explorer › `implements` / `implementations` / `possible types` | TypeDoc.tsx | 接口/联合关系 | 部分 | graphql/schema.rs 把 possibleTypes 并入 members 显示；无 `implements`（interfaces）及分组标题 |
| PR-070 | Docs Explorer › `values`（枚举值）与 `deprecated values` | TypeDoc.tsx | 枚举值列表 | 部分 | graphql/schema.rs 将 enumValues（含 deprecated）并入 members；无 `values`/`deprecated values` 分组 |
| PR-071 | Docs Explorer › `Show deprecated fields...` 按钮 | TypeDoc.tsx | 展开废弃字段 | 缺失 | — |
| PR-072 | Docs Explorer › 字段页（`arguments`、`deprecated arguments`、`directives`、`type`、默认值） | DocExplorer/FieldDoc.tsx | 字段详情 | 缺失 | — |
| PR-073 | Docs Explorer › Markdown 描述渲染 | DocExplorer/MarkdownContent.tsx | 渲染描述 markdown | 部分 | 纯文本显示 |
| PR-074 | Docs Explorer › 状态 `Error fetching schema` / `No Schema Available` / 加载 spinner | DocExplorer.tsx | 状态提示 | 部分 | `Fetch the schema to browse types and fields.` / 红字错误；无 spinner |
| PR-075 | 集合设置 › `GraphQL Settings` › `HTTP Version`（Inherit/Auto/HTTP/1.1/HTTP/2，Beta）+ `Save` | CollectionSettings/GraphqlSettings | 为集合内 GraphQL 请求指定 HTTP 版本 | 已有 | B5：见 ST-145（集合设置 GraphQL 页，Inherit = HTTP/1.1） |
| PR-076 | gRPC › 地址栏协议标识 `gRPC` | RequestPane/GrpcQueryUrl | 左侧彩色 gRPC 标记 | 已有 | grpc/mod.rs controls `ui.strong("gRPC")` |
| PR-077 | gRPC › URL 输入（变量高亮/补全、Enter 发送、Cmd+S 保存） | GrpcQueryUrl SingleLineEditor | 编辑服务器地址 | 已有 | B7b：grpc/mod.rs URL 用 codeedit::VarText：变量着色（不标 `/:x` 路径参数，同 JS）/悬停/`{{` 补全，Enter 发送，Cmd/Ctrl+S 保存；占位 `grpc://host:port` |
| PR-078 | gRPC › URL 变化自动反射（防抖） | GrpcQueryUrl onUrlChange、useReflectionManagement | 未选 proto 时自动调用反射加载方法 | 缺失 | native 需手动点 `Reflect` |
| PR-079 | gRPC › 切换环境自动重新加载方法 | GrpcQueryUrl useEffect | 环境变化时按当前模式重新加载 | 缺失 | — |
| PR-080 | gRPC › 方法下拉触发器（类型图标 + 短方法名 / `Select Method`） | GrpcQueryUrl/MethodDropdown | 显示当前方法 | 部分 | grpc/mod.rs ComboBox 显示完整路径 / `Select method`，旁边文字显示 kind |
| PR-081 | gRPC › 方法下拉搜索框 `Search` | MethodDropdown | 模糊搜索方法，打开时自动聚焦 | 缺失 | — |
| PR-082 | gRPC › 方法按服务分组（服务名标题） | MethodDropdown groupMethodsByService | 分组列表 | 缺失 | 扁平完整路径列表 |
| PR-083 | gRPC › 方法项（类型图标 unary/client-streaming/server-streaming/bidi-streaming + 方法名 + 类型文字，选中高亮） | MethodDropdown | 点选方法 | 部分 | 仅文字 selectable_label |
| PR-084 | gRPC › 方法列表键盘导航（↑/↓/Enter） | MethodDropdown handleKeyDown | 键盘选择 | 缺失 | — |
| PR-085 | gRPC › 方法搜索无结果 `No methods found for the search term` | MethodDropdown | 空提示 | 缺失 | — |
| PR-086 | gRPC › 选方法时若连接活跃则取消连接（toast `gRPC connection cancelled`） | GrpcQueryUrl onMethodSelect | 切换方法自动取消 | 部分 | native 调用进行中整个控件区禁用，无法切换 |
| PR-087 | gRPC › Proto 下拉触发器（`Using Reflection` / `Select Proto File` / 文件名） | GrpcQueryUrl/ProtoFileDropdown | 打开 proto/反射面板 | 部分 | native 为 `Proto…` 按钮 + proto 路径文本框（占位 `Collection proto files`） |
| PR-088 | gRPC › 模式开关 `Mode`：`Proto File` ⇄ `Reflection` | ProtoFileDropdown ToggleSwitch | 切换方法来源；切到反射清空 protoPath 并立即反射 | 部分 | native 用 `Load` / `Reflect` 两个按钮触发，无持久模式状态 |
| PR-089 | gRPC › 反射模式说明 `Using server reflection to discover gRPC methods.` | ProtoFileDropdown | 提示 | 部分 | `Reflect` 按钮悬停 `Load RPC methods from the server using request metadata` |
| PR-090 | gRPC › 子页签 `Proto Files (n)` / `Import Paths (n)` | GrpcQueryUrl/Tabs/TabNavigation | 切换列表 | 缺失 | — |
| PR-091 | gRPC › `From Collection Settings` 列表 + 设置齿轮按钮 | Tabs/ProtoFilesTab | 列出集合配置的 proto 文件；齿轮打开集合 Protobuf 设置 | 缺失 | grpc/collection.rs compile 在后台读取集合 protoFiles，但无列表 UI |
| PR-092 | gRPC › 点选集合 proto 文件（选中高亮、无效文件不可选+警告图标） | Tabs/ProtoFilesTab | 设为本请求 protoPath 并加载方法 | 缺失 | — |
| PR-093 | gRPC › 警告 `Some proto files could not be found.` + 链接 `Manage proto files` | Tabs/ProtoFilesTab | 跳转集合设置 | 缺失 | — |
| PR-094 | gRPC › 空状态 `No proto files configured in collection settings` | Tabs/ProtoFilesTab | 提示 | 缺失 | — |
| PR-095 | gRPC › 按钮 `Browse for Proto File` | Tabs/ProtoFilesTab、useProtoFileManagement | 选文件并加入集合设置，toast `Added proto file to collection` / `Proto file already exists in collection settings` | 部分 | grpc/mod.rs `Proto…` 选文件只写入当前请求，不加入集合 |
| PR-096 | gRPC › Import Paths 列表（勾选启用/禁用，toast `Import path enabled/disabled`） | Tabs/ImportPathsTab | 切换集合 importPaths | 缺失 | 集合 importPaths 的 enabled 仅在编译时读取（grpc/collection.rs） |
| PR-097 | gRPC › 警告 `Some import paths could not be found.` + `Manage import paths` | Tabs/ImportPathsTab | 跳转集合设置 | 缺失 | — |
| PR-098 | gRPC › 空状态 `No import paths configured in collection settings` | Tabs/ImportPathsTab | 提示 | 缺失 | — |
| PR-099 | gRPC › 按钮 `Browse for Import Path` | Tabs/ImportPathsTab | 选目录加入集合设置 | 部分 | native 文本框 `Extra import folder`（不浏览、不持久化到集合） |
| PR-100 | gRPC › 刷新方法图标（`Refresh server reflection` / `Refresh proto file methods`，加载中旋转） | GrpcQueryUrl | 跳过缓存重新加载；无 proto 时 toast `No proto file selected` | 部分 | `Load` / `Reflect` 按钮每次都重新加载；无旋转指示 |
| PR-101 | gRPC › 方法加载结果 toast（`Loaded N gRPC methods from reflection/proto file`、失败提示） | GrpcQueryUrl | 提示 | 部分 | 错误显示在红字错误行（grpc/mod.rs show `Dismiss`）；无成功计数提示 |
| PR-102 | gRPC › 方法缓存（反射/proto 结果存 localStorage） | useReflectionManagement、useProtoFileManagement | 重开请求无需重新加载 | 缺失 | — |
| PR-103 | gRPC › `Generate grpcurl command` 按钮 | GrpcQueryUrl handleGrpcurl | 生成 grpcurl 命令；缺 URL/方法时报错 | 缺失 | — |
| PR-104 | gRPC › 模态框 `Generate gRPCurl Command`（只读 shell 编辑器 + 复制按钮，toast `Command copied to clipboard`） | GrpcQueryUrl/GrpcurlModal | 查看并复制命令 | 缺失 | — |
| PR-105 | gRPC › 保存图标 `Save (Cmd + S)`（有草稿时着色） | GrpcQueryUrl | 保存请求 | 已有 | grpc/mod.rs `Save` 按钮 + Cmd+S，`Edited` 标记 |
| PR-106 | gRPC › 发送箭头 | GrpcQueryUrl grpc-send-request-button | 发起调用（unary 发送 / streaming 建立连接） | 已有 | grpc/mod.rs actions `Send`（client-streaming 显示 `Connect`），Cmd+Enter |
| PR-107 | gRPC › 流式连接中 `Cancel`（X 图标，toast `gRPC connection cancelled`） | GrpcQueryUrl handleCancelConnection | 取消调用 | 已有 | grpc/mod.rs `Cancel`（任意进行中调用均显示） |
| PR-108 | gRPC › 客户端流 结束流（绿色 ✓ 图标，toast `gRPC stream ended`） | GrpcQueryUrl handleEndConnection | 半关闭发送端 | 已有 | grpc/mod.rs `End stream` |
| PR-109 | gRPC › 连接活跃状态条 | GrpcQueryUrl connection-status-strip | 地址栏下方彩条 | 部分 | grpc/mod.rs spinner + 状态文本 `Streaming`/`Sending` |
| PR-110 | gRPC › 请求页签 `Message`（单消息圆点 / 客户端流显示条数） | RequestPane/GrpcRequestPane | 消息编辑 | 部分 | grpc/editor.rs `Messages`，无计数/圆点 |
| PR-111 | gRPC › 请求页签 `Metadata`（启用条数） | GrpcRequestPane | 元数据表 | 部分 | grpc/editor.rs `Metadata`，无计数 |
| PR-112 | gRPC › 请求页签 `Auth`（有效认证圆点） | GrpcRequestPane | 认证 | 部分 | grpc/editor.rs `Auth`，无圆点 |
| PR-113 | gRPC › 请求页签 `Script`（有脚本圆点，脚本错误红点） | GrpcRequestPane | 生命周期脚本 | 部分 | grpc/editor.rs `Scripts`；动作行显示 `N script phases`，页签无圆点 |
| PR-114 | gRPC › 请求页签 `Docs` | GrpcRequestPane | 请求文档 | 缺失 | — |
| PR-115 | gRPC › 消息工具栏标签 `Message N` | RequestPane/GrpcBody MessageToolbar | 每条消息标题 | 部分 | grpc/mod.rs edit_messages 用数字选择 `1 2 …` + 可编辑名称框（JS 不可编辑名称） |
| PR-116 | gRPC › 消息按钮 `Format JSON` | GrpcBody | 格式化该消息 JSON；失败 `Unable to prettify. Invalid JSON format.` | 缺失 | — |
| PR-117 | gRPC › 消息按钮 `Generate sample` | GrpcBody onRegenerateMessage | 依据方法描述生成示例消息，toast `Sample message generated` | 缺失 | — |
| PR-118 | gRPC › 消息按钮 `Send message` / `Connection not active`（仅客户端流） | GrpcBody onSend | 向活动流发送该条消息 | 部分 | grpc/mod.rs 进行中时 `Send` 发送“当前选中”消息 |
| PR-119 | gRPC › 消息按钮 `Delete message`（第 2 条起） | GrpcBody | 删除该条 | 部分 | `Remove` 删除选中条，第一条也可删 |
| PR-120 | gRPC › `Add Message`（客户端流底部按钮 / 空状态按钮） | GrpcBody | 追加 `{}` 消息并滚到底 | 已有 | `+ Message` |
| PR-121 | gRPC › 空状态 `No gRPC messages available` | GrpcBody | 无消息提示 | 部分 | `Empty message  {}` |
| PR-122 | gRPC › 非客户端流只显示第 1 条消息 | GrpcBody messagesToShow | unary/server-streaming 隐藏多余消息 | 缺失 | native 始终显示全部消息 |
| PR-123 | gRPC › 消息 JSON 编辑器（变量高亮、滚动位置记忆、Cmd+Enter 发送） | GrpcBody SingleGrpcMessage CodeEditor | 编辑消息 | 部分 | B7b：消息用 codeedit::code JSON 模式：语法高亮、变量着色/悬停/补全、jsonlint、折叠、查找替换、Ctrl/Cmd+Enter 发送；滚动位置仅会话内按消息保留，不持久化（同 RQ-152，B7c） |
| PR-124 | gRPC › Prettify 快捷键 `Alt+Shift+F` | GrpcBody useKeybinding('prettify') | 格式化光标所在消息 | 缺失 | — |
| PR-125 | gRPC › Metadata 表格 + `Add Metadata` | GrpcRequestPane → RequestHeaders | 增删改启用元数据 | 部分 | grpc/mod.rs edit_metadata：`+ Metadata`、勾选、Name/Value、`×`、提示 `Use base64 for -bin values`；Name/Value 为 codeedit 单行编辑器（B7b：变量着色/悬停/`{{` 补全）；无批量编辑 |
| PR-126 | gRPC Auth › 模式下拉 | GrpcAuth/GrpcAuthMode | 选择认证模式 | 已有 | grpc/editor.rs auth ComboBox |
| PR-127 | gRPC Auth › `Basic Auth` | GrpcAuthMode | — | 已有 | `Basic`（Username/Password） |
| PR-128 | gRPC Auth › `Bearer Token` | GrpcAuthMode | — | 已有 | `Bearer` |
| PR-129 | gRPC Auth › `API Key` | GrpcAuthMode | — | 部分 | `API key (header)`，仅 header 放置，非 header 时提示 `gRPC supports header placement only.` + `Use header` |
| PR-130 | gRPC Auth › `OAuth 2.0` | GrpcAuthMode | — | 缺失 | — |
| PR-131 | gRPC Auth › `WSSE Auth` | GrpcAuthMode | — | 已有 | B8：grpc/editor.rs `WSSE Auth`（Username / Password），以 `x-wsse` 元数据发送，.bru/.yml 往返 |
| PR-132 | gRPC Auth › `Inherit`（显示继承来源） | GrpcAuth | 显示有效认证来源 | 部分 | 说明 `Use the nearest folder or collection authorization.`，不显示来源名 |
| PR-133 | gRPC Auth › `No Auth` | GrpcAuthMode | — | 已有 | `None`；native 另有 `Inline metadata` 模式 |
| PR-134 | gRPC Script › 子页签 `Before Call Start` / `Before Message Send` / `After Message Receive` / `After Call End`（有代码圆点/错误红点） | RequestPane/GrpcScript | 切换 4 个钩子编辑器，默认打开有代码者 | 部分 | grpc/editor.rs scripts 下拉 `Before call`/`Before message send`/`After message receive`/`After call`/`Tests`（有代码加 `•`）+ `Remove`；native 多 `Tests` 阶段 |
| PR-135 | gRPC Script › JS 编辑器（`bru` 提示、错误行定位、滚动记忆） | GrpcScript/ScriptEditorPane | 编辑脚本 | 部分 | 纯 code_editor TextEdit，占位 `Write a JavaScript hook here…` |
| PR-136 | gRPC 响应 › 页签 `Response`（条数） | ResponsePane/GrpcResponsePane | 响应消息 | 部分 | grpc/mod.rs Response::show 单一文本日志，无页签 |
| PR-137 | gRPC 响应 › 单条响应只读 JSON 编辑器 | GrpcResponsePane/GrpcQueryResult | 格式化显示 | 部分 | 逐行文本，可选择复制 |
| PR-138 | gRPC 响应 › 多条响应列表 `Response N` + `Latest` 标签 + 展开/折叠 | GrpcQueryResult | 最新在上，默认展开最新 | 缺失 | native 按到达顺序追加并贴底滚动 |
| PR-139 | gRPC 响应 › 错误横幅 `gRPC Server Error` + 关闭 | GrpcResponsePane/GrpcError | 显示服务器错误，可关闭 | 部分 | 错误消息追加到日志，状态红色 |
| PR-140 | gRPC 响应 › 空状态 `No messages received` / `…A server error occurred but has been dismissed.` | GrpcQueryResult | 提示 | 缺失 | — |
| PR-141 | gRPC 响应 › 页签 `Metadata`（条数，Name/Value 表，`No metadata received`） | GrpcResponsePane/GrpcResponseHeaders | 响应头元数据 | 部分 | grpc/wire.rs display_metadata("Headers") 以文本写入日志 |
| PR-142 | gRPC 响应 › 页签 `Trailers`（条数，`No trailers received`） | GrpcResponsePane/ResponseTrailers | 尾部元数据 | 部分 | display_metadata("Trailers") 写入日志 |
| PR-143 | gRPC 响应 › 页签 `Timeline` | GrpcResponsePane → Timeline | 调用事件时间线 | 缺失 | — |
| PR-144 | gRPC 响应 › 时间线事件（`Request`+方法类型徽标、`Message`、`Metadata`、`Response Message`、`Status`、`Error`、`Stream Ended`、`Cancelled`，可展开） | ResponsePane/Timeline/GrpcTimelineItem | 逐事件展示详情 | 缺失 | — |
| PR-145 | gRPC 响应 › `Clear Timeline`（Timeline 页签时） | ResponsePane/ClearTimeline | 清空时间线 | 缺失 | — |
| PR-146 | gRPC 响应 › 页签 `Tests`（通过数/失败数上标） | GrpcResponsePane/GrpcTestResultsLabel | 测试结果入口 | 部分 | 汇总行 `Tests    N passed    N failed    N script errors` |
| PR-147 | gRPC 响应 › 测试分组（`Before Call Start Tests (n), Passed: x, Failed: y` 等 4 组可折叠，按消息分组，`No tests found`） | GrpcResponsePane/GrpcTestResults | 逐条通过/失败及错误 | 缺失 | 无逐条结果 |
| PR-148 | gRPC 响应 › 状态码 + 文字（`0 OK`、`3 Invalid Argument` 等，PENDING/STREAMING 着色） | GrpcResponsePane/GrpcStatusCode | 状态显示 | 部分 | `0 OK` / `{code} {Code:?}`（如 InvalidArgument）+ 耗时 |
| PR-149 | gRPC 响应 › 响应耗时 | ResponsePane/ResponseTime | 显示 ms | 已有 | 状态文本内 `… ms` |
| PR-150 | gRPC 响应 › `Clear response` | ResponsePane/ResponseClear | 清空响应 | 缺失 | — |
| PR-151 | gRPC 响应 › 布局切换（上下/左右） | ResponsePane/ResponseLayoutToggle | 切换响应方向 | 缺失 | grpc/mod.rs 固定左右两列 |
| PR-152 | gRPC 响应 › 复制 | （JS 编辑器内复制） | — | 已有 | `Copy` 复制全部日志（native 额外按钮） |
| PR-153 | gRPC 响应 › 错误卡片/图标（ResponseAlertsSection、ResponseErrorsIcon） | GrpcResponsePane | 脚本等错误汇总卡片，可关闭后图标重开 | 缺失 | — |
| PR-154 | gRPC 响应 › 加载遮罩 / 占位 | ResponsePane/Overlay、Placeholder | 调用中遮罩，无响应占位 | 部分 | spinner；无占位页 |
| PR-155 | gRPC › 多请求标签页并存 | RequestTabPanel | 每个 gRPC 请求独立标签 | 部分 | native 仅一个 gRPC 工作区（app.rs grpc: Workspace），顶部一个 gRPC 标签 |
| PR-156 | 集合设置 › Protobuf › `Proto Files (n)` 表（Name/Path，`No proto files added`，无效警告） | CollectionSettings/Protobuf | 管理集合 proto 文件 | 缺失 | — |
| PR-157 | 集合设置 › Protobuf › `Replace file` / `Remove file` / `+ Add Proto File` | CollectionSettings/Protobuf | 替换/移除/添加 | 缺失 | — |
| PR-158 | 集合设置 › Protobuf › `Import Paths (n)` 表（启用勾选 `Enable/Disable this import path`、`No import paths added`） | CollectionSettings/Protobuf | 管理 import 路径 | 缺失 | — |
| PR-159 | 集合设置 › Protobuf › `Replace directory` / `Remove import path` / `+ Add Import Path` / `Save` | CollectionSettings/Protobuf | 修改并保存 | 缺失 | — |
| PR-160 | WebSocket › 地址栏协议标识 `WS` | RequestPane/WsQueryUrl | 标记 | 部分 | ws/mod.rs 以状态文本 `Offline`/`Connecting`/`Connected`/`Closing` 代替 |
| PR-161 | WebSocket › URL 输入 `ws://localhost:8080 or wss://example.com` | WsQueryUrl SingleLineEditor | 变量高亮/补全，Enter 运行 | 已有 | B7b：ws/mod.rs URL 用 codeedit::VarText（等宽字体）：变量着色/悬停/`{{` 补全，Enter 连接；占位同 JS `ws://localhost:8080 or wss://example.com`。差异：连接中 URL 不可编辑（Rust 保留） |
| PR-162 | WebSocket › 保存图标 `Save (⌘S)` | WsQueryUrl | 保存 | 已有 | `Save` 按钮 + Cmd+S，`Edited` 标记 |
| PR-163 | WebSocket › `Connect`（插头图标，连接中闪烁） | WsQueryUrl handleConnect | 仅建立连接 | 已有 | `Connect`（primary）；连接中显示 `Cancel` |
| PR-164 | WebSocket › `Close Connection` / `Disconnecting...`（toast `WebSocket connection closed`） | WsQueryUrl handleDisconnect | 关闭连接 | 已有 | `Disconnect`，关闭中 `Closing` 禁用 |
| PR-165 | WebSocket › 连接状态条（已连接绿条 / 断开中） | WsQueryUrl connection-status-strip | 视觉状态 | 部分 | 彩色状态文字 |
| PR-166 | WebSocket › 地址栏 `Send` 按钮 | WsQueryUrl SendButton | 未连接则先连接，再发送当前选中消息；空 URL toast `Please enter a valid WebSocket URL` | 部分 | ws/mod.rs Message 页签 `Send` 仅已连接可用，不会自动连接 |
| PR-167 | WebSocket › 解析后 URL 变化时自动断开 | WsQueryUrl useEffect | 环境/变量改动导致地址变化即断开 | 缺失 | — |
| PR-168 | WebSocket › 请求页签 `Message` | RequestPane/WSRequestPane | 消息编辑 | 已有 | ws/mod.rs Tab::Message |
| PR-169 | WebSocket › 请求页签 `Headers`（启用条数） | WSRequestPane | 握手请求头 | 已有 | `Headers · n`（总数而非启用数） |
| PR-170 | WebSocket › 请求页签 `Auth`（圆点） | WSRequestPane | 认证 | 已有 | `Auth · {type}` |
| PR-171 | WebSocket › 请求页签 `Settings` | WSRequestPane | 连接设置 | 缺失 | — |
| PR-172 | WebSocket › 请求页签 `Docs` | WSRequestPane | 请求文档 | 缺失 | — |
| PR-173 | WebSocket › 额外 `Pre-request` 页签 | （JS 无） | — | 已有 | ws/mod.rs Tab::PreRequest（native 额外，需确认） |
| PR-174 | WebSocket › 连接时锁定握手编辑 | （JS 无） | — | 已有 | `Disconnect to edit the handshake.`（native 额外） |
| PR-175 | WebSocket › Message 工具栏 `Prettify All` | WSRequestPane onPrettifyAll | 格式化所有 JSON 消息 | 缺失 | — |
| PR-176 | WebSocket › Message 工具栏 `Add Message`（+） | WSRequestPane addNewMessage | 新增 `message N`（json）并选中、展开 | 已有 | composer `+`（悬停 `Add message`），默认类型不同需核对 |
| PR-177 | WebSocket › 空状态 `No WebSocket messages available` + `Add message` | RequestPane/WsBody | 无消息时引导 | 缺失 | native 至少保留 1 条消息 |
| PR-178 | WebSocket › 消息手风琴列表（全部消息同屏，展开/折叠，Enter/Space 切换，展开状态持久化） | WsBody、SingleWSMessage | 浏览多条消息 | 部分 | composer 下拉 `n / total` 一次只显示一条 |
| PR-179 | WebSocket › 点击消息设为“选中”（未选中消息变灰） | SingleWSMessage onSelect | 决定 Send 发送哪条 | 已有 | 下拉选择即 `req.selected` |
| PR-180 | WebSocket › 消息名称（双击重命名，Enter 确认/Esc 取消，新建时自动聚焦，悬停显示全名） | SingleWSMessage | 编辑名称 | 部分 | 常驻 `Message name` 输入框 |
| PR-181 | WebSocket › 单条消息 `Send`（悬停按钮） | SingleWSMessage onSendMessage | 发送该条；失败 toast `Failed to send message` | 部分 | 只能发送选中条；错误红字 + `Dismiss` |
| PR-182 | WebSocket › 单条消息 `Delete`（多于 1 条时） | SingleWSMessage onDeleteMessage | 删除 | 已有 | `−`（悬停 `Remove message`），≤1 条禁用 |
| PR-183 | WebSocket › 消息类型下拉（`Raw` 分组：`JSON` / `XML` / `TEXT`） | WsBody/BodyMode | 切换消息格式与编辑器模式 | 已有 | composer 下拉 `text`/`json`/`xml`/`binary`（native 多 binary/Base64） |
| PR-184 | WebSocket › 消息编辑器（语法模式、变量高亮、搜索、高度自适应） | SingleWSMessage CodeEditor | 编辑消息体 | 已有 | B7b：消息用 codeedit::code：按消息类型 JSON/XML/纯文本着色，变量着色/悬停/补全，查找替换，JSON lint 与折叠；占位 `Message or {{variable}}` / `Base64 bytes, e.g. AAH/`；高度填满消息区（Rust 无手风琴） |
| PR-185 | WebSocket › Prettify 快捷键 `Alt+Shift+F` | WSRequestPane useKeybinding | 格式化全部 | 缺失 | — |
| PR-186 | WebSocket Settings › `Timeout`（ms，提示 `Timeout in milliseconds`，默认取偏好，非数字报错） | RequestPane/WSSettingsPane | 连接超时 | 缺失 | ws/transport.rs 握手超时硬编码 20 s |
| PR-187 | WebSocket Settings › `Keep Alive Interval`（ms，`0 (zero) = off`） | WSSettingsPane | 定时 ping 保活 | 缺失 | — |
| PR-188 | WebSocket Auth › 模式 `Basic Auth` / `Bearer Token` / `API Key` / `Inherit` / `No Auth` | WSRequestPane/WSAuth | 认证 | 已有 | ws/mod.rs auth_panel：`None`/`Inherit`/`Basic`/`Bearer`/`API key`（Header/Query 放置） |
| PR-189 | WebSocket Auth › `OAuth 2.0` | WSAuthMode | — | 缺失 | — |
| PR-190 | WebSocket › Headers 表格 `Add Headers` | WSRequestPane → RequestHeaders | 增删改启用 | 部分 | ws/mod.rs headers：`+ Header`、勾选、`Header`/`Value or {{variable}}`、`×`；Header/Value 为 codeedit 单行编辑器（B7b：变量着色/悬停/`{{` 补全）；无批量编辑 |
| PR-191 | WebSocket 响应 › 页签 `Messages` | ResponsePane/WsResponsePane | 收发消息列表 | 部分 | ws/mod.rs 底部可调高 `EVENTS` 面板 |
| PR-192 | WebSocket 响应 › 页签 `Headers`（握手响应头，`No headers received`） | WsResponsePane/WSResponseHeaders | 显示响应头 | 缺失 | 仅记录 `Connected · HTTP 101` |
| PR-193 | WebSocket 响应 › 页签 `Timeline` | WsResponsePane → Timeline | 时间线 | 缺失 | — |
| PR-194 | WebSocket 响应 › 消息行方向图标（incoming/outgoing/info/error） | WsResponsePane/WSMessagesList | 区分方向 | 已有 | `RECV`/`SENT`/`INFO`/`ERROR` 彩色标签 |
| PR-195 | WebSocket 响应 › 消息行内容预览 + ISO 时间戳 | WSMessagesList | 单行省略 | 部分 | 相对秒数 `x.xxs` + 标签 `Text · N B` + 180 字预览 |
| PR-196 | WebSocket 响应 › 展开消息查看（只读编辑器 300px） | WSMessagesList | 行内展开 | 部分 | 点击打开浮窗 `Event preview`（最多 8 KiB）+ `Copy preview` |
| PR-197 | WebSocket 响应 › 展开视图 `hexdump` / 数据类型（json/text…）切换 | WSMessagesList | 十六进制查看 | 缺失 | 二进制以 Base64 显示 |
| PR-198 | WebSocket 响应 › 新消息高亮 2.5 s | WSMessagesList isNew | 视觉提示 | 缺失 | — |
| PR-199 | WebSocket 响应 › 自动跟随底部（向上滚动或有展开项时暂停） | WSMessagesList followOutput | 自动滚动 | 已有 | ScrollArea stick_to_bottom |
| PR-200 | WebSocket 响应 › 空状态 `No messages yet.` / 无响应占位 | WSMessagesList、Placeholder | 提示 | 部分 | 显示 `0 / N` 计数 |
| PR-201 | WebSocket 响应 › `Clear response` | ResponsePane/ResponseClear | 清空消息 | 已有 | EVENTS `Clear` |
| PR-202 | WebSocket 响应 › 关闭码状态（`1000 NORMAL_CLOSURE` 等映射） | WsResponsePane/WSStatusCode | 显示关闭码 | 部分 | INFO 事件 `Peer closed {detail}` |
| PR-203 | WebSocket 响应 › 耗时 / 布局切换 / `Clear Timeline` | WsResponsePane | 右侧工具 | 缺失 | — |
| PR-204 | WebSocket 响应 › 事件上限与裁剪提示 | （JS 无） | — | 已有 | `count / HISTORY_SIZE`、`N older removed`（native 额外） |
| PR-205 | WebSocket › 多请求标签页并存 | RequestTabPanel | 每个 WS 请求独立标签 | 部分 | native 仅一个 WS 工作区；切换文件时 `Discard WebSocket changes?`（`Keep editing`/`Discard`） |
| PR-206 | SSE › 流式响应以消息列表呈现 | ResponsePane/index.js（stream → WSMessagesList） | text/event-stream 逐事件显示，可展开 | 部分 | sse.rs Stream::show 编号行列表，不可展开 |
| PR-207 | SSE › 状态码后缀 ` - STREAMING` | ResponsePane/StatusCode | 流进行中标识 | 已有 | sse.rs `SSE • Live` / `SSE • Stopped`（GraphQL WS 为 `GraphQL WS • Live`） |
| PR-208 | SSE › 实时秒表 | ResponsePane/ResponseStopWatch | 流进行中计时 | 已有 | sse.rs 状态行 `… s` |
| PR-209 | SSE › 响应大小 | ResponsePane/ResponseSize | 已接收字节 | 已有 | sse.rs `… KiB` + `N events` |
| PR-210 | SSE › Send 变 `Cancel` 以停止流 | RequestPane/SendButton | 取消流 | 已有 | editor.rs request_bar `Cancel`；app.rs tab.stream.stop() |
| PR-211 | SSE › 流式时隐藏格式选择器 | ResponsePane/index.js | 流模式不显示 QueryResultTypeSelector | 已有 | 流面板替代普通响应视图（app.rs:81） |
| PR-212 | SSE › `Copy events` / `Latest N` | （JS 无） | — | 已有 | sse.rs（native 额外） |
| PR-213 | 全局 › `Cmd/Ctrl+Enter` 发送（gRPC / WS / GraphQL） | RequestTabPanel useKeybinding('sendRequest') | 发送/运行 | 已有 | grpc/mod.rs shortcut、ws/mod.rs execute、app.rs |

## Notes

- egui 难点：GraphQL 编辑器的 schema 补全、lint、悬停信息、跳转、代码折叠、查找栏需要自研编辑器层（或引入 tree-sitter/自写 GraphQL tokenizer + egui `TextEdit` layouter + 自定义弹窗），工作量最大；所有协议的消息/脚本编辑器同理（语法高亮、变量高亮/补全）。
- Query Builder 依赖“勾选 ⇄ 查询文本”双向同步（JS `useQueryBuilder` + `utils/graphql/queryBuilder.js` AST 改写），Rust 需移植 AST 生成与回写逻辑，egui 树形 + 内联输入可实现但状态较多。
- Docs Explorer 需要导航栈、字段详情页、deprecated 折叠与 Markdown 渲染；egui 无原生 Markdown，需 egui_commonmark 等（不得在本任务安装，需决策）。
- gRPC 方法下拉的模糊搜索、分组、键盘导航在 egui `ComboBox` 中无现成支持，需自定义 Popup。
- WebSocket 消息手风琴列表（多条同屏、展开记忆、滚动钉住）与 egui 即时模式滚动区配合需小心；hexdump 视图可纯 Rust 实现。
- 需用户决定：native 额外功能（GraphQL `OPERATION` 选择、GraphQL 订阅 SSE/WS、GraphQL 仅 GET/POST、GraphQL 仍显示 `Params` 页签、WS `Pre-request` 页签、WS `binary` 类型、gRPC `Inline metadata` 认证与 `Tests` 阶段、gRPC 消息命名）是保留还是为“完全复刻”移除。
- 需用户决定：native 当前 gRPC/WS 为“单工作区 + 独立文件对话框”模式，JS 为集合内多标签页 + New Request 模态框；完全复刻需重构为统一标签页模型。
- 需用户决定：OAuth 2.0（gRPC/WS）、WSSE（gRPC）认证、HTTP 版本选择（GraphQL 集合设置）是否纳入本期；它们依赖共用 Auth/网络层的清单。
- JS `WSResponseSortOrder` 组件存在但未被任何面板引用，已不计入清单。
