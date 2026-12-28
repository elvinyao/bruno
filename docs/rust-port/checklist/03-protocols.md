# 03 · 非 HTTP 协议（GraphQL / gRPC / WebSocket / SSE）UI 对照清单

范围：GraphQL 请求面板、Query Builder、Docs Explorer；gRPC 地址栏、方法/Proto 管理、消息编辑、响应；WebSocket 地址栏、消息编辑、设置、消息列表；HTTP 流式（SSE）响应；新建请求时的类型选择。
JS 来源路径均相对 `packages/bruno-app/src/components/`（Docs Explorer 位于 `packages/bruno-graphql-docs/src/components/`）。Rust 位置相对 `native/src/`。
共用组件（Headers 表格、Auth 各模式表单、Vars/Script/Tests/Assert/Settings 页签内部、Docs 编辑器、Timeline 通用部分）只在此登记“该协议是否提供入口”，其内部细节归其他清单。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| PR-001 | 新建请求 › 类型单选 `HTTP` | Sidebar/NewRequest/index.js | New Request 模态框中选择 HTTP 类型 | 已有 | B15d：集合 New Request 弹窗类型单选 HTTP / GraphQL / gRPC / WebSocket / From cURL，集合预设 requestType（http/graphql/grpc/ws）决定默认选中 |
| PR-002 | 新建请求 › 类型单选 `GraphQL` | Sidebar/NewRequest/index.js | 创建 graphql-request（独立 .bru 类型） | 已有 | B15d：GraphQL 单选新建 GraphQL 请求（body_type=graphql，POST，URL 行无方法选择）；方法菜单/Body FORMAT 中的切换（editor.rs graphql_choice）保留 |
| PR-003 | 新建请求 › 类型单选 `gRPC` | Sidebar/NewRequest/index.js | 创建 grpc-request，URL 行隐藏 HTTP 方法选择器 | 已有 | B15d：gRPC 单选在所选文件夹中新建 grpc 请求文件（fsops::create_protocol_request → grpc::create_request_file：名称、URL、auth inherit、一条 {} 消息，seq 排在最后，重名编号），URL 行无方法选择器，创建后在 gRPC 页面打开；顶部菜单 gRPC 页面 New 保留 |
| PR-004 | 新建请求 › 类型单选 `WebSocket` | Sidebar/NewRequest/index.js | 创建 ws-request，URL 行隐藏方法选择器 | 已有 | B15d：WebSocket 单选同 PR-003 新建 ws 请求文件（名称、URL、auth inherit、一条空 json 消息），创建后在 WebSocket 页面打开 |
| PR-005 | 新建请求 › 类型单选 `From cURL` + 文本框 `Enter cURL request here..` | Sidebar/NewRequest/index.js | 粘贴 curl 命令生成请求，校验 curl 可解析 | 已有 | B13：两处入口——集合 New Request 弹窗（app/items.rs）类型单选新增 `From cURL`，显示 `cURL Command` 多行框（`Enter cURL request here..`），Create 写入新请求文件；顶部菜单 `New request from cURL…`（curl/dialog.rs，无需集合，开未保存标签页）。解析移植 utils/curl（curl/mod.rs 分词 + parse-curl，curl/import.rs 为 curl-to-json / getRequestFromCurlCommand），覆盖 parse-curl / curl-to-json / index 的 spec 用例；空框 `curlCommand is required`，无法解析 `Invalid cURL Command`。分词照搬 Bruno 的 cleanCurlCommand（`$'..'` 解码、`\'` 改写）+ shell-quote（未闭合引号跳过、未加引号的 `#` 注释掉其后全部、反斜杠+换行产生空参数并结束当前选项、`${` 无 `}` 为 Bad substitution 即无效、`*`/`?` 为 glob）；`-d ''` 视为无 body；`-H` 值只取第一行；`-b` 覆盖 `-H Cookie`；From cURL 新请求写 `encodeUrl: false`、`forwardAuthorizationHeader: false`；IDN 主机转 punycode。解析线性，超过 1 MiB 的命令判为无效（提示 `cURL command is too long`）；输入停顿 250 ms 后才重判类型。与 JS 差异：`-F 'k=a@b'` 文本值不被丢弃；`-u` 按第一个冒号拆分；任意 `-X<方法>` 连写都识别；URL 不做 Node url.parse 的其余转义，只转空格、引号、尖括号、反引号，保留 `{{var}}`；`{{baseUrl}}/x` 可识别为 URL；`-o`、`--max-time` 等的参数值不再误当 URL；不支持 Windows cmd 的 `^`（JS 亦不支持） |
| PR-006 | 新建请求 › From cURL 类型下拉 `HTTP` / `GraphQL` | Sidebar/NewRequest/index.js | 自动识别 curl 是否为 GraphQL（body 含 query 等），可手动改 | 部分 | B13：HTTP / GraphQL 下拉，命令变化后（停顿 250 ms，防止长命令逐键解析）按 identifyCurlRequestType 重判（URL 以 /graphql 结尾或 Content-Type 含 application/graphql），可手动改；GraphQL 时解析 JSON body 的 query / variables（字符串形式的 variables 解包后美化，保留 `{{var}}`）；与 JS 差异：`application/graphql` 的原文 body 直接作为 query（JS 得到空 query）R3 复核：`application/graphql` 的原文 body 直接作为 query（JS 得到空 query） |
| PR-007 | 新建请求 › URL 框粘贴 curl 自动切换 From cURL | Sidebar/NewRequest/index.js handlePaste | 在 URL 中粘贴以 curl 开头文本时自动切换类型并识别 | 已有 | B13：New Request 弹窗 URL 框粘贴 `curl …` 时切到 From cURL，命令填入文本框并识别类型（items.rs） |
| PR-008 | 新建请求 › `Request Name` / `File Name` / `Options › Show Filesystem Name` / `Cancel` / `Create` | Sidebar/NewRequest/index.js | 名称、文件名（可编辑/还原）、高级选项、创建并 toast `New request created!` | 已有 | B13 弹窗的 Request Name / File Name / Options / Cancel / Create 与 toast "New request created!"；B15d：gRPC / WebSocket 也走此弹窗（名称/文件名校验同 HTTP） |
| PR-009 | GraphQL › 地址栏粘贴 curl 解析为 GraphQL | RequestPane/QueryUrl/index.js | 在 graphql 请求 URL 中粘贴 curl，填充 URL/headers/query/variables | 部分 | B13：GraphQL 请求 URL 栏粘贴 curl（editor.rs paste_curl）填入 URL、方法（仅 GET/POST）、请求头（命令有头时）、query、variables，toast `GraphQL query imported successfully`，无效命令 toast `Invalid cURL command`；HTTP 请求见 RQ-049。R3 复核：方法只取 GET/POST（随 PR-044），JS 按命令原样 |
| PR-010 | GraphQL › 请求页签 `Query` | RequestPane/GraphQLRequestPane/index.js | 查询编辑器 + 底部可折叠 Variables | 已有 | editor.rs Section::Body 标签显示为 `GraphQL`，内部 graphql/ui.rs 子页 `Query` |
| PR-011 | GraphQL › 请求页签 `Headers` | GraphQLRequestPane | 请求头表格 | 已有 | editor.rs Headers（共用 HTTP） |
| PR-012 | GraphQL › 请求页签 `Auth`（有效认证时显示圆点） | GraphQLRequestPane | 认证配置；StatusDot 指示 | 部分 | editor.rs Auth 已有；页签无状态圆点 |
| PR-013 | GraphQL › 请求页签 `Vars` | GraphQLRequestPane | 请求变量 | 已有 | editor.rs Vars |
| PR-014 | GraphQL › 请求页签 `Script` | GraphQLRequestPane | 前/后置脚本 | 已有 | editor.rs Pre/Post（`Pre Request`/`Post Response`） |
| PR-015 | GraphQL › 请求页签 `Assert` | GraphQLRequestPane | 断言表 | 已有 | editor.rs Assertions |
| PR-016 | GraphQL › 请求页签 `Tests` | GraphQLRequestPane | 测试脚本 | 已有 | editor.rs Tests |
| PR-017 | GraphQL › 请求页签 `Docs` | GraphQLRequestPane | 请求文档（Markdown 编辑/预览） | 已有 | B13：核对：B2 已加 Docs 页签（同 RQ-129），GraphQL 请求同样显示 |
| PR-018 | GraphQL › 请求页签 `Settings` | GraphQLRequestPane | 请求级设置 | 已有 | editor.rs Settings（共用 HTTP） |
| PR-019 | GraphQL › 页签栏宽度不足时折叠为更多菜单 | ui/ResponsiveTabs | 响应式隐藏溢出页签 | 已有 | editor.rs `More request tabs`（ChevronsRight 弹出菜单） |
| PR-020 | GraphQL › Query 工具栏 `Prettify`（魔杖图标） | GraphQLRequestPane handlePrettify | prettier 格式化 query，同时格式化 Variables JSON；toast `Query prettified` | 部分 | B13：graphql/ui.rs 工具栏 `Prettify`：graphql/format.rs 按 prettier 3.8 布局（两空格、一行一字段、参数行内、保留注释与单个空行、参数间有注释或空行时逐行），先按 Bruno 填充空 `{}` 再还原，变量指令可解析，格式化前后记号一致才写回；Variables 为 JSON 时一并格式化（保留 {{变量}} 与数字原文）；toast `Query prettified` / `Error occurred while prettifying GraphQL query`。差异：不按 80 列折行长参数。R3 复核：不按 80 列折行长参数（prettier 会折） |
| PR-021 | GraphQL › Query 工具栏 `Show Query Builder` / `Hide Query Builder` | GraphQLRequestPane | 切换左侧可视化 Query Builder | 已有 | 与 PR-046 重复：B13 Query 页工具栏 Query Builder 开关，悬停 "Show/Hide Query Builder" |
| PR-022 | GraphQL › Query 工具栏 `More actions`（三点菜单） | GraphQLRequestPane queryMenuItems | 打开含 Docs / 加载 schema 的菜单 | 部分 | B13：工具栏 `Docs` 开关 + `Schema` 菜单（Load/Refresh from Introspection、Load from File）+ `Prettify`；Query/Variables 仍为子页（见 PR-039） |
| PR-023 | GraphQL › 菜单项 `Docs` | GraphQLRequestPane | 切换右侧 Documentation Explorer 面板 | 已有 | B13：`Docs` 开关在编辑器右侧打开可调宽的 Documentation Explorer 面板，按标签页保留开关 |
| PR-024 | GraphQL › 菜单项 `Load from Introspection` / `Refresh from Introspection` | GraphQLRequestPane + useGraphqlSchema | 执行内省请求加载 schema；加载中禁用 | 已有 | B13：`Schema` 菜单 `Load from Introspection`；已从内省加载后显示 `Refresh from Introspection`；加载中禁用并显示转圈 |
| PR-025 | GraphQL › 菜单项 `Load from File` | useGraphqlSchema loadSchemaFromFile | 从本地 .graphql/.json 文件加载 schema | 已有 | B13：`Load from File`：.graphql/.graphqls/.gql/.json（内省 JSON 的 data.__schema、__schema 或 __schema 对象本身，否则按 SDL 解析，含 extend、extend schema、带描述的 schema 定义、@deprecated），最大 64 MiB，读取与解析在后台线程；加载失败时保留原 schema 与来源 |
| PR-026 | GraphQL › schema 加载提示 toast | useGraphqlSchema | `GraphQL Schema loaded successfully`、校验警告、`Error occurred while loading GraphQL Schema: …` | 已有 | B13：toast `GraphQL Schema loaded successfully`、`Schema validation issues: …`（检查无字段的对象/接口/输入类型和缺少 Query 根类型，文案同 graphql-js）、`Error occurred while loading GraphQL Schema: …` |
| PR-027 | GraphQL › schema 按 endpoint 缓存（localStorage） | useGraphqlSchema | 重启后同一 URL 自动恢复 schema | 已有 | B13：graphql/cache.rs 按 URL（FNV 散列为文件名）把 introspection JSON 或 schema 文件原文写入应用缓存目录 graphql-schemas/；打开或 URL 改为已缓存地址时后台读取恢复（不弹 toast），读不出的缓存删除；URL 改变时清空由 introspection / 缓存得来的 schema（同 JS） |
| PR-028 | GraphQL › Query 编辑器 行号 | RequestPane/QueryEditor | 显示行号 | 已有 | editor.rs `code()` 绘制行号 |
| PR-029 | GraphQL › Query 编辑器 语法高亮/主题 | QueryEditor（mode graphql） | GraphQL 高亮，深色 monokai | 部分 | B13：codeedit Mode::GraphQl 着色（response/highlight.rs graphql）：关键字、`$var`、`@directive`、`name:`（参数/别名/输入字段）、字段名、字符串（含单行 `"""`）、数字、`#` 注释；跨行块字符串只着色首行（按行着色）R3 复核：跨行块字符串只着色首行 |
| PR-030 | GraphQL › Query 编辑器 schema 自动补全 | QueryEditor hintOptions、onHasCompletion | 输入字母自动弹提示；`Ctrl-Space`/`Cmd-Space`/`Alt-Space`/`Shift-Space` 手动触发；提示带类型与描述 | 部分 | B13：graphql/service.rs（上下文分析）+ codeedit/service.rs（列表）：按 schema 补全字段（含 `__typename`）、参数、枚举值、`true/false`、输入对象字段、`... on` 后的类型、变量定义类型、顶层关键字；输入字母/数字/`_`/`@`/`(` 自动弹出，Ctrl/Alt/Shift/Cmd+Space 手动触发（每种手动触发在仅一项时都直接插入，同 `completeSingle: true`），↑↓ / Enter / Tab / Esc；条目右侧类型，下方描述（无描述 `Self descriptive.`）与弃用原因。与 JS 差异：过滤为子串匹配、前缀优先，不是 graphql-language-service 的模糊排序；片段名与变量名不补全；超过 512 KiB 的文本不再补全、不弹悬停卡片。R3 复核：过滤为子串匹配、前缀优先，不是 graphql-language-service 的模糊排序；片段名与变量名不补全 |
| PR-031 | GraphQL › Query 编辑器 lint 校验 | QueryEditor lint | 依据 schema 标注错误 | 部分 | B13：语法错误与 schema 校验的第一个错误标在行号槽（悬停显示消息，按 graphql-js 文案）：未知字段、未知参数、缺少必填参数、叶子字段带选择集、对象字段缺选择集、未知类型、无此根操作。与 JS 差异：只标第一处；未覆盖 graphql-js 其余校验规则（变量类型、片段、重复名等）R3 复核：只标第一处错误；未覆盖 graphql-js 其余校验规则 |
| PR-032 | GraphQL › Query 编辑器 悬停信息 / 点击跳转文档 | QueryEditor info/jump | 悬停显示字段说明；点击打开 Docs Explorer 定位到该类型/字段 | 已有 | B13：悬停字段、参数、输入字段、枚举值、类型名弹出卡片（`Type.field: Type`、描述、弃用）；Ctrl/Cmd+单击打开 Docs Explorer 定位到该字段或类型 |
| PR-033 | GraphQL › Query 编辑器 代码折叠 | QueryEditor foldGutter | 折叠块 | 已有 | B7b：GraphQL Query 编辑器（codeedit Mode::GraphQl）括号折叠（跳过字符串、`"""` 块字符串与 `#` 注释）、Ctrl/Cmd+Y/I、`#` 注释切换；Query 仍无 GraphQL 语法着色 |
| PR-034 | GraphQL › Query 编辑器 自动闭合括号/匹配括号 | QueryEditor | autoCloseBrackets、matchBrackets | 已有 | B13：GraphQL 编辑器自动闭合 `() [] {} "" ''`（有选区时包裹，已有闭合符时跳过，空括号对中 Backspace 同删）；光标旁括号与配对括号高亮，无配对标红（跳过字符串与 `#` 注释） |
| PR-035 | GraphQL › Query 编辑器 查找栏 | QueryEditor CodeMirrorSearch | Ctrl/Cmd+F 打开搜索替换栏 | 已有 | B13 核对：codeedit 查找替换栏（B7a）在 Query 编辑器可用，Ctrl/Cmd+F，Ctrl+H 或 Cmd+Alt+F 带替换 |
| PR-036 | GraphQL › Query 编辑器 快捷键 `Shift-Ctrl-P` / `Shift-Ctrl-F` / 全局 Prettify `Alt+Shift+F` | QueryEditor extraKeys、useKeybinding('prettify') | 格式化 query | 已有 | B13：Prettify 快捷键（Preferences 的 prettify，默认 Alt+Shift+F）及 Query 页 Shift-Ctrl-P / Shift-Ctrl-F |
| PR-037 | GraphQL › Query 编辑器 粘贴时规范化特殊空白 | QueryEditor _onBeforeChange | 将   等替换为空格 | 已有 | B13：GraphQL 编辑器粘贴时 U+2000–U+200A、U+2028、U+2029、U+202F、U+00A0 换成空格 |
| PR-038 | GraphQL › Query 编辑器 `Cmd/Ctrl+Enter` 发送、`Cmd/Ctrl+S` 保存 | RequestTabPanel useKeybinding | 发送/保存 | 已有 | app.rs 快捷键（Key::Enter / Key::S） |
| PR-039 | GraphQL › `Variables` 折叠区（标题按钮+箭头） | GraphQLRequestPane variables-header | 点击展开/折叠查询下方变量区 | 已有 | B21：graphql/ui.rs：Query 下方 Variables 折叠区（⏵ / ⏷ Variables 标题按钮），默认收起、展开 150px，按标签页记住；去掉原来独立的 Variables 子页 |
| PR-040 | GraphQL › Variables 拖拽条调整高度 | GraphQLRequestPane variables-dragbar | 拖动改变高度，拖到 <40px 自动折叠 | 已有 | B21：折叠区顶部拖拽条，高度 80px 到面板 60%，拖到不足 40px 收起（`variables_drag`） |
| PR-041 | GraphQL › Variables JSON 编辑器 | RequestPane/GraphQLVariables | JSON 模式、变量高亮与补全、Cmd+Enter 发送 | 已有 | B7：graphql/ui.rs Variables 用 codeedit JSON 模式（高亮、变量着色/悬停/补全、查找替换）；Cmd+Enter 走全局发送 |
| PR-042 | GraphQL › 操作选择 `OPERATION`（Auto/具体操作） | （JS 无） | — | 部分 | graphql/ui.rs `operation_picker`：native 额外功能，JS 无对应 UI，需确认是否保留。R3 复核：JS 无此 UI（Rust 独有的操作选择器），未决定是否保留 |
| PR-043 | GraphQL › 订阅（subscription）传输 | （JS 无） | JS 无订阅支持 | 部分 | graphql/mod.rs prepare（SSE）+ graphql/websocket.rs（graphql-transport-ws / graphql-ws）；工具栏提示 `HTTP for SSE · ws:// or wss:// for WebSocket`；native 额外。R3 复核：JS 没有 GraphQL 订阅传输（Rust 独有） |
| PR-044 | GraphQL › 方法限制 GET/POST | （JS 不限制） | — | 部分 | editor.rs request_bar 对 graphql 仅列 GET/POST；native 额外限制。R3 复核：JS 不限制 GraphQL 方法，Rust 只列 GET/POST |
| PR-045 | GraphQL › 额外 `Params` 页签 | （JS GraphQL 无 Params 页签） | — | 部分 | editor.rs sections 仍显示 Params；与 JS 不一致，需决定是否隐藏。R3 复核：Rust 的 GraphQL 请求仍有 Params 页签，JS 没有 |
| PR-046 | GraphQL Query Builder › 侧栏宽度拖拽条 | GraphQLRequestPane query-builder-dragbar | 200–600px 可调，按标签页记忆 | 已有 | B13：Query 页工具栏 `Query Builder` 开关（悬停 Show/Hide Query Builder）；左侧面板拖宽 200–600px 且不超过一半宽，每个标签页各自记住宽度（graphql/builder_ui.rs） |
| PR-047 | GraphQL Query Builder › 搜索框 `Search operations...` | RequestPane/QueryBuilder/index.js | 按字段名过滤根字段，搜索时展开所有根类型 | 已有 | B13：`Search operations...` 按根字段名（不分大小写）过滤，有搜索词时展开全部根类型 |
| PR-048 | GraphQL Query Builder › 根类型节点（Query/Mutation/Subscription + 字段数） | QueryBuilder/index.js | 展开/折叠；已有选择时其他根类型禁用 | 已有 | B13：Query / Mutation / Subscription 节点与字段数，点击展开/折叠；某根类型已有勾选时其他根类型禁用 |
| PR-049 | GraphQL Query Builder › 字段勾选框 + 展开箭头 | QueryBuilder/FieldNode.js | 勾选字段即同步生成/修改查询文本；展开子字段 | 部分 | B13：graphql/builder.rs 移植 queryBuilder.js + useQueryBuilder：勾选字段即生成查询（勾选祖先、启用必填参数、展开），取消勾选删除其下全部勾选与参数；编辑查询文本反向同步树（parseQueryToState，多操作/解析失败时不同步）；输出按 prettier 排版（一行超 80 列时变量定义/参数分行，经 prettier 核对），保留已有操作名，变量合并进 Variables JSON（删除先前生成而不再使用的）。与 JS 差异：JS 在同一类型再次出现（如 `User.friends`）时生成空选择集，Rust 按已勾选的路径生成。R3 复核：同一类型再次出现时按已勾选路径生成（JS 生成空选择集） |
| PR-050 | GraphQL Query Builder › `ARGUMENTS` / `FIELDS` 分区 | FieldNode.js | 字段展开后列出参数与子字段 | 已有 | B13：字段展开后 `ARGUMENTS` / `FIELDS` 分区 |
| PR-051 | GraphQL Query Builder › 参数勾选框 + 值输入 `Enter value`（必填 `!` 标记） | FieldNode.js ArgValueInput | 启用参数并填值，同步变量 | 已有 | B13：参数勾选框、`!` 必填标记、未启用时显示类型、启用后 `Enter value`；值按 Int / Float / Boolean 转换写入变量（parseInt / parseFloat 语义） |
| PR-052 | GraphQL Query Builder › 枚举/布尔参数下拉 `Select option`（true/false） | FieldNode.js ArgValueInput | 下拉选值 | 已有 | B13：枚举与布尔参数下拉 `Select option` / 枚举值 / `true` `false` |
| PR-053 | GraphQL Query Builder › 列表参数多行输入 + 删除 `Remove item` | FieldNode.js ListArgValueInput | 末行自动追加空行，垃圾桶删除 | 已有 | B13：列表参数每项一行，末行为空行（填写后自动追加），已填行带 `Remove item` 垃圾桶 |
| PR-054 | GraphQL Query Builder › Input Object 参数展开（`Expand`/`Collapse`）及子字段勾选/填值 | FieldNode.js InputObjectArgRow | 嵌套输入对象编辑 | 已有 | B13：Input Object 参数与嵌套字段 `Expand` / `Collapse`，子字段勾选、填值；勾选时自动展开并启用上级字段 |
| PR-055 | GraphQL Query Builder › 复杂列表参数不支持提示图标 | FieldNode.js | 悬停 `List arguments for complex types are not currently supported.` | 已有 | B13：复杂类型列表参数显示 info 图标，悬停 `List arguments for complex types are not currently supported.` |
| PR-056 | GraphQL Query Builder › Union 片段 `... on X` 勾选 | FieldNode.js / QueryBuilderTree.js | 选择联合类型分支 | 已有 | B13：Union 成员 `... on X` 行，勾选生成内联片段，可展开选字段 |
| PR-057 | GraphQL Query Builder › 空状态 `No Schema Loaded` + `Load from Introspection` / `Upload Schema File` | QueryBuilder/index.js | 无 schema 时引导加载 | 已有 | B13：无 schema 时 `No Schema Loaded` + 说明 + `Load from Introspection` / `Upload Schema File` |
| PR-058 | GraphQL Query Builder › 失败状态 `Failed to Load Schema` + `Try Again` / `Upload Schema File` | QueryBuilder/index.js | 显示错误并重试 | 已有 | B13：加载失败时 `Failed to Load Schema` + 错误信息 + `Try Again` / `Upload Schema File` |
| PR-059 | GraphQL Query Builder › 横幅 `Multiple operations detected` | QueryBuilder/index.js | 多操作时提示无法同步 | 已有 | B13：多操作时横幅 `Multiple operations detected` + 说明，树不同步 |
| PR-060 | GraphQL Query Builder › 空列表 `No matching fields.` / `No fields available.` | QueryBuilder/index.js | 过滤无结果提示 | 已有 | B13：`No matching fields.` / `No fields available.` |
| PR-061 | GraphQL Query Builder › 错误边界 `Something went wrong` + `Try Again` | QueryBuilder/ErrorBoundary.js | 渲染异常兜底 | 已有 | B13：树绘制出错（panic）时 catch_unwind 兜底显示 `Something went wrong` + `Try Again` |
| PR-062 | Docs Explorer › 右侧面板 + 关闭按钮 `✕`（Close Documentation Explorer） | RequestTabPanel/index.js | 浮层面板，按标签页记忆开关 | 已有 | B13：graphql/docs.rs 右侧面板，标题栏 ✕ 悬停 `Close Documentation Explorer` |
| PR-063 | Docs Explorer › 标题栏返回按钮（显示上一级名称） | graphql-docs DocExplorer.tsx | 导航栈返回 | 已有 | B13：导航栈，返回链接显示上一级名称（根为 `Schema`），悬停 `Go back to …` |
| PR-064 | Docs Explorer › 标题（当前类型/字段名，根为 Documentation Explorer 标题） | DocExplorer.tsx | 显示当前位置 | 已有 | B13：根页标题 `Documentation Explorer`，类型页/字段页显示名称 |
| PR-065 | Docs Explorer › 搜索框 `Search {name}...` + 清除按钮 | DocExplorer/SearchBox.tsx | 在根或当前类型内搜索 | 已有 | B13：根页与有字段的类型页显示搜索框 `Search {name}...` + 清除按钮，每页单独保存搜索词 |
| PR-066 | Docs Explorer › 搜索结果（类型、字段、`other results`、`No results found.`） | DocExplorer/SearchResults.tsx | 点击类型/字段跳转 | 部分 | B13：同 JS SearchResults：当前类型字段在前、`other results` 分组、类型名与 `Type.field`、只匹配参数时列出参数、`No results found.`；最多 100 条（JS 只在每个类型前检查上限，单个类型可超出；Rust 对每条结果都检查）；类型页字段多时只绘制可见行。R3 复核：100 条上限按每条结果检查（JS 只在每个类型前检查，可超出） |
| PR-067 | Docs Explorer › 根页 `root types`（query/mutation/subscription 链接） | DocExplorer/SchemaDoc.tsx | 显示 schema 描述与根类型 | 已有 | B13：根页 schema 描述（默认 `A GraphQL schema provides a root type for each kind of operation.`）+ `root types`（query/mutation/subscription 链接） |
| PR-068 | Docs Explorer › 类型页：描述、`fields`、参数、类型链接 | DocExplorer/TypeDoc.tsx | 字段列表，点击字段进入字段页，点击类型名进入类型页 | 已有 | B13：类型页描述（`No Description`）、`fields`（参数、类型链接、默认值、描述、废弃原因），点字段进字段页、点类型进类型页 |
| PR-069 | Docs Explorer › `implements` / `implementations` / `possible types` | TypeDoc.tsx | 接口/联合关系 | 已有 | B13：对象 `implements` 在前；接口 `implementations`、联合 `possible types` 在后（SDL 时由 implements 反推） |
| PR-070 | Docs Explorer › `values`（枚举值）与 `deprecated values` | TypeDoc.tsx | 枚举值列表 | 已有 | B13：`values` 与 `deprecated values`（`Show deprecated values...`） |
| PR-071 | Docs Explorer › `Show deprecated fields...` 按钮 | TypeDoc.tsx | 展开废弃字段 | 已有 | B13：`deprecated fields` + `Show deprecated fields...` |
| PR-072 | Docs Explorer › 字段页（`arguments`、`deprecated arguments`、`directives`、`type`、默认值） | DocExplorer/FieldDoc.tsx | 字段详情 | 已有 | B13：字段页 `type`、`arguments`、`directives`（仅 SDL 文件有）、`deprecated arguments`（`Show deprecated arguments...`）、默认值。内省查询同 JS 用 getIntrospectionQuery() 默认选项，不请求参数的废弃信息 |
| PR-073 | Docs Explorer › Markdown 描述渲染 | DocExplorer/MarkdownContent.tsx | 渲染描述 markdown | 已有 | B13：描述用 markdown.rs 渲染 |
| PR-074 | Docs Explorer › 状态 `Error fetching schema` / `No Schema Available` / 加载 spinner | DocExplorer.tsx | 状态提示 | 已有 | B13：`Error fetching schema` / `No Schema Available` / 加载中转圈 |
| PR-075 | 集合设置 › `GraphQL Settings` › `HTTP Version`（Inherit/Auto/HTTP/1.1/HTTP/2，Beta）+ `Save` | CollectionSettings/GraphqlSettings | 为集合内 GraphQL 请求指定 HTTP 版本 | 已有 | B5：见 ST-145（集合设置 GraphQL 页，Inherit = HTTP/1.1） |
| PR-076 | gRPC › 地址栏协议标识 `gRPC` | RequestPane/GrpcQueryUrl | 左侧彩色 gRPC 标记 | 已有 | grpc/mod.rs controls `ui.strong("gRPC")` |
| PR-077 | gRPC › URL 输入（变量高亮/补全、Enter 发送、Cmd+S 保存） | GrpcQueryUrl SingleLineEditor | 编辑服务器地址 | 已有 | B7b：grpc/mod.rs URL 用 codeedit::VarText：变量着色（不标 `/:x` 路径参数，同 JS）/悬停/`{{` 补全，Enter 发送，Cmd/Ctrl+S 保存；占位 `grpc://host:port` |
| PR-078 | gRPC › URL 变化自动反射（防抖） | GrpcQueryUrl onUrlChange、useReflectionManagement | 未选 proto 时自动调用反射加载方法 | 已有 | B13：反射模式、无 protoPath 时 URL 停止变化 3 秒后自动反射（同 REFLECTION_DEBOUNCE_MS）；打开请求时自动加载 |
| PR-079 | gRPC › 切换环境自动重新加载方法 | GrpcQueryUrl useEffect | 环境变化时按当前模式重新加载 | 已有 | B13：切换环境后按当前模式重新加载方法 |
| PR-080 | gRPC › 方法下拉触发器（类型图标 + 短方法名 / `Select Method`） | GrpcQueryUrl/MethodDropdown | 显示当前方法 | 已有 | B13：grpc/pickers.rs 触发按钮：方法类型色点 + 短名（同 JS `path.split('.').at(-1)`）/ `Select Method`；无方法时不显示（同 JS） |
| PR-081 | gRPC › 方法下拉搜索框 `Search` | MethodDropdown | 模糊搜索方法，打开时自动聚焦 | 部分 | B13：弹出框搜索框 `Search`，打开时自动聚焦并清空。按 fast-fuzzy 默认选项：忽略大小写、符号与空格，Damerau 编辑距离的子串匹配（Sellers），得分 1 − 编辑数/查询长度 ≥ 0.6，按得分、匹配位置、路径长度排序（本机无 fast-fuzzy，按其算法实现，未逐字比对）R3 复核：按 fast-fuzzy 算法自行实现，未与 fast-fuzzy 对照 |
| PR-082 | gRPC › 方法按服务分组（服务名标题） | MethodDropdown groupMethodsByService | 分组列表 | 已有 | B13：按服务名分组，组标题为服务全名 |
| PR-083 | gRPC › 方法项（类型图标 unary/client-streaming/server-streaming/bidi-streaming + 方法名 + 类型文字，选中高亮） | MethodDropdown | 点选方法 | 部分 | B13：每项类型色点 + 方法名 + 类型文字，选中/键盘焦点高亮。差异：色点代替 JS 的四种 gRPC 图标（字体无此图标）R3 复核：色点代替 JS 的四种 gRPC 图标 |
| PR-084 | gRPC › 方法列表键盘导航（↑/↓/Enter） | MethodDropdown handleKeyDown | 键盘选择 | 已有 | B13：↑/↓ 移动焦点、Enter 选择；输入搜索词时焦点到第一项 |
| PR-085 | gRPC › 方法搜索无结果 `No methods found for the search term` | MethodDropdown | 空提示 | 已有 | B13：`No methods found for the search term` |
| PR-086 | gRPC › 选方法时若连接活跃则取消连接（toast `gRPC connection cancelled`） | GrpcQueryUrl onMethodSelect | 切换方法自动取消 | 已有 | B13：调用中仍可切换方法，切换即取消调用并 toast `gRPC connection cancelled` |
| PR-087 | gRPC › Proto 下拉触发器（`Using Reflection` / `Select Proto File` / 文件名） | GrpcQueryUrl/ProtoFileDropdown | 打开 proto/反射面板 | 已有 | B13：URL 旁下拉 `Using Reflection` / `Select Proto File` / 文件名 |
| PR-088 | gRPC › 模式开关 `Mode`：`Proto File` ⇄ `Reflection` | ProtoFileDropdown ToggleSwitch | 切换方法来源；切到反射清空 protoPath 并立即反射 | 已有 | B13：`Mode` `Proto File` ⇄ `Reflection`；切到反射清空 protoPath 并立即反射，切回清空方法。打开请求时按有无 protoPath 决定模式（同 JS）；原 Rust “protoPath 为空时编译集合全部 proto” 的分支已删除（D15）；方法重新加载后已保存的方法不在列表中时清空（同 reconcileSelectedMethod） |
| PR-089 | gRPC › 反射模式说明 `Using server reflection to discover gRPC methods.` | ProtoFileDropdown | 提示 | 已有 | B13：`Using server reflection to discover gRPC methods.` |
| PR-090 | gRPC › 子页签 `Proto Files (n)` / `Import Paths (n)` | GrpcQueryUrl/Tabs/TabNavigation | 切换列表 | 已有 | B13：`Proto Files (n)` / `Import Paths (n)` |
| PR-091 | gRPC › `From Collection Settings` 列表 + 设置齿轮按钮 | Tabs/ProtoFilesTab | 列出集合配置的 proto 文件；齿轮打开集合 Protobuf 设置 | 已有 | B13：`From Collection Settings` 列表 + 齿轮打开集合 Protobuf 设置 |
| PR-092 | gRPC › 点选集合 proto 文件（选中高亮、无效文件不可选+警告图标） | Tabs/ProtoFilesTab | 设为本请求 protoPath 并加载方法 | 部分 | B13：点选设为 protoPath 并加载方法；缺失文件红字 ⚠ 且不可选；fix1：集合外的 proto 文件（及 import 路径）只有在本机通过 Browse 选过才加载，否则报 "… is outside the collection; choose it again with Browse"（D31④） |
| PR-093 | gRPC › 警告 `Some proto files could not be found.` + 链接 `Manage proto files` | Tabs/ProtoFilesTab | 跳转集合设置 | 已有 | B13：`Some proto files could not be found.` + `Manage proto files` |
| PR-094 | gRPC › 空状态 `No proto files configured in collection settings` | Tabs/ProtoFilesTab | 提示 | 已有 | B13：`No proto files configured in collection settings` |
| PR-095 | gRPC › 按钮 `Browse for Proto File` | Tabs/ProtoFilesTab、useProtoFileManagement | 选文件并加入集合设置，toast `Added proto file to collection` / `Proto file already exists in collection settings` | 已有 | B13：`Browse for Proto File` 加入集合设置（相对集合根）并 toast `Added proto file to collection` / `Proto file already exists in collection settings`；不在集合中时只写入请求；fix1：选择记在本机，使集合外的文件可加载（D31④） |
| PR-096 | gRPC › Import Paths 列表（勾选启用/禁用，toast `Import path enabled/disabled`） | Tabs/ImportPathsTab | 切换集合 importPaths | 已有 | B13：勾选写回集合设置并 toast `Import path enabled` / `Import path disabled`；缺失目录不可勾选 |
| PR-097 | gRPC › 警告 `Some import paths could not be found.` + `Manage import paths` | Tabs/ImportPathsTab | 跳转集合设置 | 已有 | B13：`Some import paths could not be found.` + `Manage import paths` |
| PR-098 | gRPC › 空状态 `No import paths configured in collection settings` | Tabs/ImportPathsTab | 提示 | 已有 | B13：`No import paths configured in collection settings` |
| PR-099 | gRPC › 按钮 `Browse for Import Path` | Tabs/ImportPathsTab | 选目录加入集合设置 | 已有 | B13：`Browse for Import Path` 选目录加入集合设置，toast `Added import path to collection`，重复时 `Failed to add import path: Import path already exists`；原“Extra import folder”文本框已移除 |
| PR-100 | gRPC › 刷新方法图标（`Refresh server reflection` / `Refresh proto file methods`，加载中旋转） | GrpcQueryUrl | 跳过缓存重新加载；无 proto 时 toast `No proto file selected` | 已有 | B13：刷新图标悬停 `Refresh server reflection` / `Refresh proto file methods`，加载中显示转圈；无 proto 时 toast `No proto file selected` |
| PR-101 | gRPC › 方法加载结果 toast（`Loaded N gRPC methods from reflection/proto file`、失败提示） | GrpcQueryUrl | 提示 | 已有 | B13：toast `Loaded N gRPC methods from reflection/proto file`、`Failed to load gRPC methods: …`（反射）/ `Failed to load gRPC methods`（proto）；详细错误仍显示在错误行 |
| PR-102 | gRPC › 方法缓存（反射/proto 结果存 localStorage） | useReflectionManagement、useProtoFileManagement | 重开请求无需重新加载 | 部分 | B13：grpc/cache.rs 把反射或 proto 加载得到的 DescriptorPool 编码后存入应用缓存目录 grpc-methods/（反射按插值后的 URL，与 Bruno 一样每个环境各占一格；proto 按路径 + 集合根）。打开请求、环境切换、URL 防抖反射、切换模式、选 proto 时先读缓存（在后台线程读，不卡界面），命中且含已保存方法则直接列出、不弹 toast，否则照常加载；刷新按钮跳过缓存。写入用唯一临时文件名，目录最多保留 128 个文件 / 128 MiB（旧的先删）。与 JS 差异：存在磁盘缓存目录而非 localStorage。R3 复核：缓存存在磁盘缓存目录（JS 存 localStorage），清除 JS 的浏览器存储不影响它 |
| PR-103 | gRPC › `Generate grpcurl command` 按钮 | GrpcQueryUrl handleGrpcurl | 生成 grpcurl 命令；缺 URL/方法时报错 | 部分 | B13：终端图标 `Generate grpcurl command`；缺 URL toast `Please enter a valid gRPC server URL`，缺方法 `Please select a gRPC method`；命令按 JS generateGrpcurlCommand 生成（-plaintext/unix（含 unix-abstract:）、无协议的 `host:port` 按 JS 规则：回环地址明文、其他走 TLS，-H 元数据含认证、-import-path/-proto、-d、客户端流 heredoc），变量已替换、不运行脚本。差异：不加 -cacert/-cert/-key。R3 复核：不加 -cacert/-cert/-key |
| PR-104 | gRPC › 模态框 `Generate gRPCurl Command`（只读 shell 编辑器 + 复制按钮，toast `Command copied to clipboard`） | GrpcQueryUrl/GrpcurlModal | 查看并复制命令 | 已有 | B13：窗口 `Generate gRPCurl Command`（只读）+ `Copy`，toast `Command copied to clipboard` |
| PR-105 | gRPC › 保存图标 `Save (Cmd + S)`（有草稿时着色） | GrpcQueryUrl | 保存请求 | 已有 | grpc/mod.rs `Save` 按钮 + Cmd+S，`Edited` 标记 |
| PR-106 | gRPC › 发送箭头 | GrpcQueryUrl grpc-send-request-button | 发起调用（unary 发送 / streaming 建立连接） | 已有 | grpc/mod.rs actions `Send`（client-streaming 显示 `Connect`），Cmd+Enter |
| PR-107 | gRPC › 流式连接中 `Cancel`（X 图标，toast `gRPC connection cancelled`） | GrpcQueryUrl handleCancelConnection | 取消调用 | 已有 | B13：X 图标 `Cancel`，toast `gRPC connection cancelled` |
| PR-108 | gRPC › 客户端流 结束流（绿色 ✓ 图标，toast `gRPC stream ended`） | GrpcQueryUrl handleEndConnection | 半关闭发送端 | 已有 | B13：✓ 图标 `End stream`，toast `gRPC stream ended` |
| PR-109 | gRPC › 连接活跃状态条 | GrpcQueryUrl connection-status-strip | 地址栏下方彩条 | 部分 | grpc/mod.rs spinner + 状态文本 `Streaming`/`Sending` |
| PR-110 | gRPC › 请求页签 `Message`（单消息圆点 / 客户端流显示条数） | RequestPane/GrpcRequestPane | 消息编辑 | 已有 | B13：页签改名 `Message`；客户端/双向流显示条数，其余有消息时圆点 |
| PR-111 | gRPC › 请求页签 `Metadata`（启用条数） | GrpcRequestPane | 元数据表 | 已有 | B13：`Metadata` 显示启用条数 |
| PR-112 | gRPC › 请求页签 `Auth`（有效认证圆点） | GrpcRequestPane | 认证 | 已有 | B13：`Auth` 非 none 时圆点（不解析继承来源） |
| PR-113 | gRPC › 请求页签 `Script`（有脚本圆点，脚本错误红点） | GrpcRequestPane | 生命周期脚本 | 部分 | B13：页签改名 `Script`，有脚本时圆点；无脚本错误红点 |
| PR-114 | gRPC › 请求页签 `Docs` | GrpcRequestPane | 请求文档 | 已有 | B15：gRPC 页签 `Docs`（有文档时圆点），Markdown 预览/编辑（双击或 Edit/Preview 切换，同 HTTP Docs）；调用进行中也可编辑；.bru `docs {}` 块（跳过花括号后的空行）与 .yml `docs`（字符串或 {type, content}）读写，清空时删除 |
| PR-115 | gRPC › 消息工具栏标签 `Message N` | RequestPane/GrpcBody MessageToolbar | 每条消息标题 | 已有 | B13：每条消息标题 `Message N`；名称不再显示/编辑（仍随文件保存） |
| PR-116 | gRPC › 消息按钮 `Format JSON` | GrpcBody | 格式化该消息 JSON；失败 `Unable to prettify. Invalid JSON format.` | 已有 | B13：`Format JSON`（保留 {{变量}}），失败 toast `Unable to prettify. Invalid JSON format.` |
| PR-117 | gRPC › 消息按钮 `Generate sample` | GrpcBody onRegenerateMessage | 依据方法描述生成示例消息，toast `Sample message generated` | 部分 | B13：刷新图标 `Generate sample`：按方法输入类型生成（grpc/sample.rs，数值/布尔/字符串/bytes/枚举/嵌套/repeated/map，递归 6 层截止且全部最多约 2000 个值，oneof 只取第一个成员；Timestamp、Duration、包装类型、Any、FieldMask、Struct 等按 proto3 JSON 形式生成，可直接发送），toast `Sample message generated`；未加载方法时 `Method path not found in request`。差异：随机值不是 faker；JS 把 Timestamp 等写成普通字段对象。R3 复核：随机值不是 faker；Timestamp 等按 proto3 JSON 形式（JS 写成普通字段对象） |
| PR-118 | gRPC › 消息按钮 `Send message` / `Connection not active`（仅客户端流） | GrpcBody onSend | 向活动流发送该条消息 | 已有 | B13：客户端/双向流每条消息的发送图标，悬停 `Send message` / `Connection not active` |
| PR-119 | gRPC › 消息按钮 `Delete message`（第 2 条起） | GrpcBody | 删除该条 | 已有 | B13：垃圾桶 `Delete message`，第 2 条起显示 |
| PR-120 | gRPC › `Add Message`（客户端流底部按钮 / 空状态按钮） | GrpcBody | 追加 `{}` 消息并滚到底 | 已有 | B13：客户端/双向流底部 `Add Message`，追加后消息列表滚到底；无消息时空状态 `Add Message` |
| PR-121 | gRPC › 空状态 `No gRPC messages available` | GrpcBody | 无消息提示 | 已有 | B13：`No gRPC messages available` + `Add Message` |
| PR-122 | gRPC › 非客户端流只显示第 1 条消息 | GrpcBody messagesToShow | unary/server-streaming 隐藏多余消息 | 已有 | B13：unary/server-streaming 只显示第 1 条消息 |
| PR-123 | gRPC › 消息 JSON 编辑器（变量高亮、滚动位置记忆、Cmd+Enter 发送） | GrpcBody SingleGrpcMessage CodeEditor | 编辑消息 | 部分 | B7b：消息用 codeedit::code JSON 模式：语法高亮、变量着色/悬停/补全、jsonlint、折叠、查找替换、Ctrl/Cmd+Enter 发送；滚动位置仅会话内按消息保留，不持久化（同 RQ-152，B7c） |
| PR-124 | gRPC › Prettify 快捷键 `Alt+Shift+F` | GrpcBody useKeybinding('prettify') | 格式化光标所在消息 | 已有 | B13：Prettify 快捷键格式化最近点击的消息 |
| PR-125 | gRPC › Metadata 表格 + `Add Metadata` | GrpcRequestPane → RequestHeaders | 增删改启用元数据 | 部分 | grpc/mod.rs edit_metadata：`+ Metadata`、勾选、Name/Value、`×`、提示 `Use base64 for -bin values`；Name/Value 为 codeedit 单行编辑器（B7b：变量着色/悬停/`{{` 补全）；无批量编辑 |
| PR-126 | gRPC Auth › 模式下拉 | GrpcAuth/GrpcAuthMode | 选择认证模式 | 已有 | grpc/editor.rs auth ComboBox |
| PR-127 | gRPC Auth › `Basic Auth` | GrpcAuthMode | — | 已有 | `Basic`（Username/Password） |
| PR-128 | gRPC Auth › `Bearer Token` | GrpcAuthMode | — | 已有 | `Bearer` |
| PR-129 | gRPC Auth › `API Key` | GrpcAuthMode | — | 部分 | `API key (header)`，仅 header 放置，非 header 时提示 `gRPC supports header placement only.` + `Use header` |
| PR-130 | gRPC Auth › `OAuth 2.0` | GrpcAuthMode | — | 部分 | B15d：gRPC Auth 菜单 "OAuth 2.0"：复用 HTTP 的 OAuth 2.0 面板（Review / Get token / Refresh / Clear，设置表单），.bru auth:oauth2 与 .yml 嵌套 OAuth2（flow/credentials/tokenConfig…）读写；调用、反射与 grpcurl 前按 HTTP 同一会话令牌自动获取/刷新，Header 放置为 metadata `authorization: {prefix} {token}`，Query 放置写入 URL 参数（同 JS placeOAuth2Token）；继承集合/文件夹 OAuth2 同样生效。与 HTTP 相同的缺口：无 Implicit、无 Additional Params、令牌查看器（RQ-105/113/115） |
| PR-131 | gRPC Auth › `WSSE Auth` | GrpcAuthMode | — | 已有 | B8：grpc/editor.rs `WSSE Auth`（Username / Password），以 `x-wsse` 元数据发送，.bru/.yml 往返 |
| PR-132 | gRPC Auth › `Inherit`（显示继承来源） | GrpcAuth | 显示有效认证来源 | 部分 | 说明 `Use the nearest folder or collection authorization.`，不显示来源名 |
| PR-133 | gRPC Auth › `No Auth` | GrpcAuthMode | — | 部分 | `None`；native 另有 `Inline metadata` 模式。R3 复核：Rust 另有 JS 没有的 "Inline metadata" 模式 |
| PR-134 | gRPC Script › 子页签 `Before Call Start` / `Before Message Send` / `After Message Receive` / `After Call End`（有代码圆点/错误红点） | RequestPane/GrpcScript | 切换 4 个钩子编辑器，默认打开有代码者 | 部分 | grpc/editor.rs scripts 下拉 `Before call`/`Before message send`/`After message receive`/`After call`/`Tests`（有代码加 `•`）+ `Remove`；native 多 `Tests` 阶段 |
| PR-135 | gRPC Script › JS 编辑器（`bru` 提示、错误行定位、滚动记忆） | GrpcScript/ScriptEditorPane | 编辑脚本 | 部分 | 纯 code_editor TextEdit，占位 `Write a JavaScript hook here…` |
| PR-136 | gRPC 响应 › 页签 `Response`（条数） | ResponsePane/GrpcResponsePane | 响应消息 | 已有 | B13：grpc/response.rs 页签 `Response`（条数） |
| PR-137 | gRPC 响应 › 单条响应只读 JSON 编辑器 | GrpcResponsePane/GrpcQueryResult | 格式化显示 | 已有 | B13：单条响应为只读 JSON 视图（语法着色） |
| PR-138 | gRPC 响应 › 多条响应列表 `Response N` + `Latest` 标签 + 展开/折叠 | GrpcQueryResult | 最新在上，默认展开最新 | 已有 | B13：多条时 `Response N` 列表，最新在上带 `Latest`，可展开/折叠，默认展开最新 |
| PR-139 | gRPC 响应 › 错误横幅 `gRPC Server Error` + 关闭 | GrpcResponsePane/GrpcError | 显示服务器错误，可关闭 | 已有 | B13：`gRPC Server Error` 横幅 + ✕ 关闭 |
| PR-140 | gRPC 响应 › 空状态 `No messages received` / `…A server error occurred but has been dismissed.` | GrpcQueryResult | 提示 | 已有 | B13：`No messages received` / `No messages received. A server error occurred but has been dismissed.` |
| PR-141 | gRPC 响应 › 页签 `Metadata`（条数，Name/Value 表，`No metadata received`） | GrpcResponsePane/GrpcResponseHeaders | 响应头元数据 | 已有 | B13：`Metadata` 页签（条数，Name/Value 表，`No metadata received`） |
| PR-142 | gRPC 响应 › 页签 `Trailers`（条数，`No trailers received`） | GrpcResponsePane/ResponseTrailers | 尾部元数据 | 已有 | B13：`Trailers` 页签（条数，`No trailers received`；错误时取状态里的尾部元数据） |
| PR-143 | gRPC 响应 › 页签 `Timeline` | GrpcResponsePane → Timeline | 调用事件时间线 | 已有 | B13：gRPC 响应新增 `Timeline` 页签（事件数上标），response/events.rs |
| PR-144 | gRPC 响应 › 时间线事件（`Request`+方法类型徽标、`Message`、`Metadata`、`Response Message`、`Status`、`Error`、`Stream Ended`、`Cancelled`，可展开） | ResponsePane/Timeline/GrpcTimelineItem | 逐事件展示详情 | 部分 | B13：Request（方法类型徽标、URL 与方法、Metadata、非客户端流的首条消息）、Message（客户端流发送）、Metadata、Response Message #n、Status（`0 OK` 徽标 + Trailers）、Error（错误、状态徽标、Error Metadata）、Stream Ended（Total messages）、Cancelled；逐条展开，相对时间（悬停 ISO）；最多 500 条；清空响应与新调用不清时间线。与 JS 差异：Request 事件不显示代理信息。R3 复核：Request 事件不显示代理信息 |
| PR-145 | gRPC 响应 › `Clear Timeline`（Timeline 页签时） | ResponsePane/ClearTimeline | 清空时间线 | 已有 | B13：Timeline 页签时右侧 `Clear Timeline` |
| PR-146 | gRPC 响应 › 页签 `Tests`（通过数/失败数上标） | GrpcResponsePane/GrpcTestResultsLabel | 测试结果入口 | 部分 | B13：`Tests` 页签上标（失败红、通过绿）；内容仍为汇总行 + 脚本输出 |
| PR-147 | gRPC 响应 › 测试分组（`Before Call Start Tests (n), Passed: x, Failed: y` 等 4 组可折叠，按消息分组，`No tests found`） | GrpcResponsePane/GrpcTestResults | 逐条通过/失败及错误 | 部分 | B15d：Tests tab 按钩子分组："Before Call Start Tests" / "Before Message Send Tests" / "After Message Receive Tests" / "After Call End Tests"（"{title} (n), Passed: x, Failed: y"，有结果时默认展开，可折叠且保留），按消息分组 "Message N"，✓/✕ + 错误信息，无结果时 "No tests found"；Rust 另有请求 tests 脚本的 "Tests" 组与下方脚本输出（错误/日志）R3 复核：另有 JS 没有的请求 tests 脚本 "Tests" 组与脚本输出 |
| PR-148 | gRPC 响应 › 状态码 + 文字（`0 OK`、`3 Invalid Argument` 等，PENDING/STREAMING 着色） | GrpcResponsePane/GrpcStatusCode | 状态显示 | 已有 | B13：`0 OK`、`3 Invalid Argument` 等（同 grpcStatusCodePhraseMap）、`PENDING`/`STREAMING` 着色；非 gRPC 失败显示 `Call failed` |
| PR-149 | gRPC 响应 › 响应耗时 | ResponsePane/ResponseTime | 显示 ms | 已有 | 状态文本内 `… ms` |
| PR-150 | gRPC 响应 › `Clear response` | ResponsePane/ResponseClear | 清空响应 | 已有 | B13：垃圾桶图标 `Clear response` |
| PR-151 | gRPC 响应 › 布局切换（上下/左右） | ResponsePane/ResponseLayoutToggle | 切换响应方向 | 已有 | B13：响应头部布局按钮在左右两列与上下（下方面板可拖高）之间切换，新调用与清空保留选择 |
| PR-152 | gRPC 响应 › 复制 | （JS 编辑器内复制） | — | 部分 | `Copy` 复制全部日志（native 额外按钮）R3 复核：JS 无此按钮（Rust 独有） |
| PR-153 | gRPC 响应 › 错误卡片/图标（ResponseAlertsSection、ResponseErrorsIcon） | GrpcResponsePane | 脚本等错误汇总卡片，可关闭后图标重开 | 部分 | B21：gRPC Response 页顶部错误卡片（复用 HTTP 的 ResponseAlertsSection），切到其他页或关闭后标题栏错误图标可重开，新调用清空。四个钩子各自一条，标签同 JS（Before Call Start、Before Message Send、After Message Receive、After Call End、Test），同一钩子再次出错时保留最新一条，按 JS 顺序排列。差异：错误没有文件与行号、堆栈（脚本引擎不提供） |
| PR-154 | gRPC 响应 › 加载遮罩 / 占位 | ResponsePane/Overlay、Placeholder | 调用中遮罩，无响应占位 | 部分 | B13：调用中状态 `PENDING`/`STREAMING` + 转圈；无占位页 |
| PR-155 | gRPC › 多请求标签页并存 | RequestTabPanel | 每个 gRPC 请求独立标签 | 部分 | native 仅一个 gRPC 工作区（app.rs grpc: Workspace），顶部一个 gRPC 标签 |
| PR-156 | 集合设置 › Protobuf › `Proto Files (n)` 表（Name/Path，`No proto files added`，无效警告） | CollectionSettings/Protobuf | 管理集合 proto 文件 | 已有 | B13：核对：B5 集合设置 Protobuf 已实现（ST-100～ST-102） |
| PR-157 | 集合设置 › Protobuf › `Replace file` / `Remove file` / `+ Add Proto File` | CollectionSettings/Protobuf | 替换/移除/添加 | 已有 | B13：核对：B5（ST-103～ST-105） |
| PR-158 | 集合设置 › Protobuf › `Import Paths (n)` 表（启用勾选 `Enable/Disable this import path`、`No import paths added`） | CollectionSettings/Protobuf | 管理 import 路径 | 已有 | B13：核对：B5（ST-106～ST-108） |
| PR-159 | 集合设置 › Protobuf › `Replace directory` / `Remove import path` / `+ Add Import Path` / `Save` | CollectionSettings/Protobuf | 修改并保存 | 已有 | B13：核对：B5 集合设置 Protobuf 页（Replace directory / Remove import path / + Add Import Path / Save） |
| PR-160 | WebSocket › 地址栏协议标识 `WS` | RequestPane/WsQueryUrl | 标记 | 已有 | B13：地址栏左侧 `WS` 标识，后接连接状态文字 |
| PR-161 | WebSocket › URL 输入 `ws://localhost:8080 or wss://example.com` | WsQueryUrl SingleLineEditor | 变量高亮/补全，Enter 运行 | 部分 | B7b：ws/mod.rs URL 用 codeedit::VarText（等宽字体）：变量着色/悬停/`{{` 补全，Enter 连接；占位同 JS `ws://localhost:8080 or wss://example.com`。差异：连接中 URL 不可编辑（Rust 保留）R3 复核：连接中 URL 不可编辑（JS 可编辑） |
| PR-162 | WebSocket › 保存图标 `Save (⌘S)` | WsQueryUrl | 保存 | 已有 | `Save` 按钮 + Cmd+S，`Edited` 标记 |
| PR-163 | WebSocket › `Connect`（插头图标，连接中闪烁） | WsQueryUrl handleConnect | 仅建立连接 | 已有 | `Connect`（primary）；连接中显示 `Cancel` |
| PR-164 | WebSocket › `Close Connection` / `Disconnecting...`（toast `WebSocket connection closed`） | WsQueryUrl handleDisconnect | 关闭连接 | 已有 | `Disconnect`，关闭中 `Closing` 禁用 |
| PR-165 | WebSocket › 连接状态条（已连接绿条 / 断开中） | WsQueryUrl connection-status-strip | 视觉状态 | 部分 | 彩色状态文字 |
| PR-166 | WebSocket › 地址栏 `Send` 按钮 | WsQueryUrl SendButton | 未连接则先连接，再发送当前选中消息；空 URL toast `Please enter a valid WebSocket URL` | 已有 | B13：未连接时 Send（及消息行 Send）先连接，连上后发送该条（同 ensureWsConnection），连接失败则丢弃；空 URL toast `Please enter a valid WebSocket URL`；发送失败 toast `Failed to send message` |
| PR-167 | WebSocket › 解析后 URL 变化时自动断开 | WsQueryUrl useEffect | 环境/变量改动导致地址变化即断开 | 部分 | B13：连接期间在后台按集合 / 环境 / 请求变量插值 URL（每 250 ms 及 URL 改动时重算）；插值后的 URL 与连接时不同且稳定 400 ms 即断开，空 URL 不断开——URL 栏编辑与变量值改动都触发；环境 / 集合切换本已重置会话。与 JS 差异：变量值改动最多晚 250 ms 被发现。R3 复核：变量值改动最多晚 250 ms 被发现 |
| PR-168 | WebSocket › 请求页签 `Message` | RequestPane/WSRequestPane | 消息编辑 | 已有 | ws/mod.rs Tab::Message |
| PR-169 | WebSocket › 请求页签 `Headers`（启用条数） | WSRequestPane | 握手请求头 | 已有 | `Headers · n`（总数而非启用数） |
| PR-170 | WebSocket › 请求页签 `Auth`（圆点） | WSRequestPane | 认证 | 已有 | `Auth · {type}` |
| PR-171 | WebSocket › 请求页签 `Settings` | WSRequestPane | 连接设置 | 已有 | B13：ws/mod.rs `Settings` 页签（Message、Headers、Auth、Settings、Pre-request） |
| PR-172 | WebSocket › 请求页签 `Docs` | WSRequestPane | 请求文档 | 已有 | B15：WebSocket 页签 `Docs`，同 PR-114（.bru/.yml 读写、连接中也可编辑）；页签标题无圆点（WS 页签沿用文字计数样式） |
| PR-173 | WebSocket › 额外 `Pre-request` 页签 | （JS 无） | — | 部分 | ws/mod.rs Tab::PreRequest（native 额外，需确认）R3 复核：JS 无此页签（Rust 独有），未决定是否保留 |
| PR-174 | WebSocket › 连接时锁定握手编辑 | （JS 无） | — | 部分 | `Disconnect to edit the handshake.`（native 额外）R3 复核：JS 不锁定握手编辑（Rust 独有） |
| PR-175 | WebSocket › Message 工具栏 `Prettify All` | WSRequestPane onPrettifyAll | 格式化所有 JSON 消息 | 已有 | B13：Message 工具栏 `Prettify All`：格式化全部 JSON/XML 消息（JSON 可含 // 与 /* */ 注释，注释留在原处，同 jsonc-parser），无变化 toast `Nothing to prettify` |
| PR-176 | WebSocket › Message 工具栏 `Add Message`（+） | WSRequestPane addNewMessage | 新增 `message N`（json）并选中、展开 | 部分 | composer `+`（悬停 `Add message`），默认类型不同需核对。R3 复核：新消息类型为 text（JS addNewMessage 为 json），并立即进入改名 |
| PR-177 | WebSocket › 空状态 `No WebSocket messages available` + `Add message` | RequestPane/WsBody | 无消息时引导 | 已有 | B13：消息可删到 0 条，显示 `No WebSocket messages available` + `Add message`（ws/messages.rs） |
| PR-178 | WebSocket › 消息手风琴列表（全部消息同屏，展开/折叠，Enter/Space 切换，展开状态持久化） | WsBody、SingleWSMessage | 浏览多条消息 | 部分 | B13：全部消息同屏手风琴，点 chevron 展开/折叠，消息头获焦时 Enter/Space 切换，默认展开选中消息；部分：展开状态只在本次打开期间保留（JS 按请求存 localStorage） |
| PR-179 | WebSocket › 点击消息设为“选中”（未选中消息变灰） | SingleWSMessage onSelect | 决定 Send 发送哪条 | 已有 | B13：点击消息头选中；选中的描边高亮，未选中名称变灰 |
| PR-180 | WebSocket › 消息名称（双击重命名，Enter 确认/Esc 取消，新建时自动聚焦，悬停显示全名） | SingleWSMessage | 编辑名称 | 已有 | B13：双击名称重命名（Enter / 失焦确认，Esc 取消），新建消息自动进入改名并聚焦，悬停显示全名 |
| PR-181 | WebSocket › 单条消息 `Send`（悬停按钮） | SingleWSMessage onSendMessage | 发送该条；失败 toast `Failed to send message` | 部分 | B13：每条消息头 Send 按钮（常显，JS 为悬停显示）；未连接时先连接；失败 toast `Failed to send message`。R3 复核：按钮常显（JS 悬停时显示） |
| PR-182 | WebSocket › 单条消息 `Delete`（多于 1 条时） | SingleWSMessage onDeleteMessage | 删除 | 已有 | `−`（悬停 `Remove message`），≤1 条禁用 |
| PR-183 | WebSocket › 消息类型下拉（`Raw` 分组：`JSON` / `XML` / `TEXT`） | WsBody/BodyMode | 切换消息格式与编辑器模式 | 已有 | composer 下拉 `text`/`json`/`xml`/`binary`（native 多 binary/Base64） |
| PR-184 | WebSocket › 消息编辑器（语法模式、变量高亮、搜索、高度自适应） | SingleWSMessage CodeEditor | 编辑消息体 | 已有 | B7b：消息用 codeedit::code：按消息类型 JSON/XML/纯文本着色，变量着色/悬停/补全，查找替换，JSON lint 与折叠；占位 `Message or {{variable}}` / `Base64 bytes, e.g. AAH/`；高度填满消息区（Rust 无手风琴） |
| PR-185 | WebSocket › Prettify 快捷键 `Alt+Shift+F` | WSRequestPane useKeybinding | 格式化全部 | 已有 | B13：Prettify 快捷键在 Message 页签执行 Prettify All |
| PR-186 | WebSocket Settings › `Timeout`（ms，提示 `Timeout in milliseconds`，默认取偏好，非数字报错） | RequestPane/WSSettingsPane | 连接超时 | 部分 | B13：`Timeout`（info 提示 `Timeout in milliseconds`），未设置时显示偏好设置的请求超时；非数字红字并提示 `Timeout needs to be a valid number`，未设置或非数字时连接按 JS ws-client 默认 30000 ms；0 为不限时；.bru `settings` 块 / YAML `settings` 读写，按输入原样保存（.bru 去掉首尾空格，YAML 按 Number() 写数字：空为 0、1e3 为 1000）；YAML 里非数字按原文保存（JS 写 0）R3 复核：YAML 里非数字按原文保存（JS 写 0） |
| PR-187 | WebSocket Settings › `Keep Alive Interval`（ms，`0 (zero) = off`） | WSSettingsPane | 定时 ping 保活 | 已有 | B13：`Keep Alive Interval`（提示同 JS，`0 (zero) = off`），按间隔发送 ping |
| PR-188 | WebSocket Auth › 模式 `Basic Auth` / `Bearer Token` / `API Key` / `Inherit` / `No Auth` | WSRequestPane/WSAuth | 认证 | 已有 | ws/mod.rs auth_panel：`None`/`Inherit`/`Basic`/`Bearer`/`API key`（Header/Query 放置） |
| PR-189 | WebSocket Auth › `OAuth 2.0` | WSAuthMode | — | 部分 | B15d：WebSocket Auth "OAuth 2.0"：同 PR-130 的面板与 .bru/.yml 读写；握手前取令牌，Header 放置为 `Authorization: {prefix} {token}`，Query 放置加到握手 URL；继承的 OAuth2 也可连接。缺口同 PR-130 |
| PR-190 | WebSocket › Headers 表格 `Add Headers` | WSRequestPane → RequestHeaders | 增删改启用 | 部分 | ws/mod.rs headers：`+ Header`、勾选、`Header`/`Value or {{variable}}`、`×`；Header/Value 为 codeedit 单行编辑器（B7b：变量着色/悬停/`{{` 补全）；无批量编辑 |
| PR-191 | WebSocket 响应 › 页签 `Messages` | ResponsePane/WsResponsePane | 收发消息列表 | 部分 | ws/mod.rs 底部可调高 `EVENTS` 面板 |
| PR-192 | WebSocket 响应 › 页签 `Headers`（握手响应头，`No headers received`） | WsResponsePane/WSResponseHeaders | 显示响应头 | 已有 | B13：EVENTS 面板 `Headers` 页签：握手响应头 Name/Value 表，`No headers received` |
| PR-193 | WebSocket 响应 › 页签 `Timeline` | WsResponsePane → Timeline | 时间线 | 已有 | B13：WebSocket `Timeline` 页签：Request（URL、Headers）、Metadata（握手响应头）、Message（发送）、Response Message（接收）、Error、Stream Ended（关闭码徽标）；跨连接保留 |
| PR-194 | WebSocket 响应 › 消息行方向图标（incoming/outgoing/info/error） | WsResponsePane/WSMessagesList | 区分方向 | 已有 | `RECV`/`SENT`/`INFO`/`ERROR` 彩色标签 |
| PR-195 | WebSocket 响应 › 消息行内容预览 + ISO 时间戳 | WSMessagesList | 单行省略 | 部分 | 相对秒数 `x.xxs` + 标签 `Text · N B` + 180 字预览 |
| PR-196 | WebSocket 响应 › 展开消息查看（只读编辑器 300px） | WSMessagesList | 行内展开 | 部分 | B13：消息列表改为手风琴，点击收/发消息行内展开只读编辑器（最高 300 px，可滚动），`json`/`raw` 与 `hexdump` 切换，`Copy`；展开内容按消息缓存，不每帧重算。差异：会话只保留每条消息前 8 KiB，展开内容最多 8 KiB |
| PR-197 | WebSocket 响应 › 展开视图 `hexdump` / 数据类型（json/text…）切换 | WSMessagesList | 十六进制查看 | 部分 | B13：事件列表改为手风琴：收/发消息可展开，`hexdump`（hexy 格式：8 位偏移、4 位一组、ASCII）与 `json` / `raw` 切换，内容区最高 300px，带 Copy；行尾 ISO 时间戳（悬停相对连接时刻）。与 JS 差异：二进制消息正文以 Base64 显示（JS 按 UTF-8 解码），hexdump 为原始字节；单条最多 8 KiB。R3 复核：二进制消息正文以 Base64 显示（JS 按 UTF-8 解码）；hexdump 格式未与 hexy 对照（QA 测试 ws/tests/b13b_qa_tests.rs:43 仍忽略） |
| PR-198 | WebSocket 响应 › 新消息高亮 2.5 s | WSMessagesList isNew | 视觉提示 | 已有 | B13：新收/发消息底色高亮 2.5 s |
| PR-199 | WebSocket 响应 › 自动跟随底部（向上滚动或有展开项时暂停） | WSMessagesList followOutput | 自动滚动 | 已有 | ScrollArea stick_to_bottom |
| PR-200 | WebSocket 响应 › 空状态 `No messages yet.` / 无响应占位 | WSMessagesList、Placeholder | 提示 | 已有 | B13：连接后无事件时 `No messages yet.` |
| PR-201 | WebSocket 响应 › `Clear response` | ResponsePane/ResponseClear | 清空消息 | 已有 | EVENTS `Clear` |
| PR-202 | WebSocket 响应 › 关闭码状态（`1000 NORMAL_CLOSURE` 等映射） | WsResponsePane/WSStatusCode | 显示关闭码 | 已有 | B13：对端关闭码显示 `1000 NORMAL_CLOSURE` 等（同 wsStatusCodePhraseMap），1000 绿色其余红色 |
| PR-203 | WebSocket 响应 › 耗时 / 布局切换 / `Clear Timeline` | WsResponsePane | 右侧工具 | 部分 | B13：事件栏右侧显示最后一个事件距连接的毫秒数、布局切换（下方 / 右侧）、Timeline 页签时 `Clear Timeline`。与 JS 差异：耗时取最后事件时刻。R3 复核：耗时取最后事件时刻 |
| PR-204 | WebSocket 响应 › 事件上限与裁剪提示 | （JS 无） | — | 部分 | `count / HISTORY_SIZE`、`N older removed`（native 额外）R3 复核：JS 无此提示（Rust 独有） |
| PR-205 | WebSocket › 多请求标签页并存 | RequestTabPanel | 每个 WS 请求独立标签 | 部分 | native 仅一个 WS 工作区；切换文件时 `Discard WebSocket changes?`（`Keep editing`/`Discard`） |
| PR-206 | SSE › 流式响应以消息列表呈现 | ResponsePane/index.js（stream → WSMessagesList） | text/event-stream 逐事件显示，可展开 | 已有 | B13：SSE 事件行可点击展开 data（JSON 美化 / raw，或 hexdump），按可见区域绘制（show_viewport），展开状态按事件序号保留 |
| PR-207 | SSE › 状态码后缀 ` - STREAMING` | ResponsePane/StatusCode | 流进行中标识 | 已有 | sse.rs `SSE • Live` / `SSE • Stopped`（GraphQL WS 为 `GraphQL WS • Live`） |
| PR-208 | SSE › 实时秒表 | ResponsePane/ResponseStopWatch | 流进行中计时 | 已有 | sse.rs 状态行 `… s` |
| PR-209 | SSE › 响应大小 | ResponsePane/ResponseSize | 已接收字节 | 已有 | sse.rs `… KiB` + `N events` |
| PR-210 | SSE › Send 变 `Cancel` 以停止流 | RequestPane/SendButton | 取消流 | 已有 | editor.rs request_bar `Cancel`；app.rs tab.stream.stop() |
| PR-211 | SSE › 流式时隐藏格式选择器 | ResponsePane/index.js | 流模式不显示 QueryResultTypeSelector | 已有 | 流面板替代普通响应视图（app.rs:81） |
| PR-212 | SSE › `Copy events` / `Latest N` | （JS 无） | — | 部分 | sse.rs（native 额外）R3 复核：JS 无此功能（Rust 独有） |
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
