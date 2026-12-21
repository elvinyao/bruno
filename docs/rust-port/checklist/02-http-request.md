# 02 HTTP 请求编辑 — JS ↔ Rust 对照清单

JS 来源路径相对于 `packages/bruno-app/src/components/`（`ui/`、`providers/`、`utils/` 相对于 `packages/bruno-app/src/`）。Rust 位置相对于 `native/`。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| RQ-001 | 标签栏：请求标签外观（彩色 method + 名称，悬停显示全名 title） | RequestTabs/RequestTab/index.js | 每个打开的请求一个标签，method 按颜色显示，名称过长截断，hover 显示全名 | 部分 | src/app/chrome.rs `request_tab()`：有彩色 method + 名称截断(170px)，无全名 tooltip |
| RQ-002 | 标签栏：未保存指示（draft 点 / 渐变关闭按钮） | RequestTabs/RequestTab/GradientCloseButton, DraftTabIcon.js | 有改动时显示圆点，悬停变成关闭 X | 已有 | chrome.rs `request_tab()`：dirty 时 ACCENT 圆点，hover 显示 X |
| RQ-003 | 标签栏：关闭按钮 X | RequestTabs/RequestTab/GradientCloseButton | 点击关闭；有改动则弹确认 | 已有 | chrome.rs `strip()` → `Confirm::Close` |
| RQ-004 | 标签栏：鼠标中键关闭 | RequestTabs/RequestTab/index.js `handleMouseUp` | 中键点击关闭标签（有改动先确认） | 已有 | chrome.rs `response.middle_clicked()` |
| RQ-005 | 关闭确认弹窗 "Unsaved changes" / "Hold on.." | RequestTabs/RequestTab/ConfirmRequestClose | 文案 "You have unsaved changes in request {name}."；按钮 `Don't Save` / `Cancel` / `Save`（保存后关闭） | 部分 | src/app.rs 末尾 Modal "Discard unsaved changes?" 仅 `Keep editing`/`Discard`，缺 Save-and-close |
| RQ-006 | 标签点击切换；再次点击已激活标签 → 在侧边栏定位 | RequestTabs/index.js `handleClick` (revealTabInSidebar) | 切换焦点；激活标签再点展开侧边栏并滚动到该项 | 部分 | chrome.rs 可切换；侧边栏仅高亮 active，无展开/滚动定位 |
| RQ-007 | 预览标签（斜体，双击转为常驻） | RequestTabs/RequestTab/index.js `makeTabPermanent` | 单击侧边栏打开的临时标签斜体显示，双击标签固定 | 缺失 | 无预览标签概念 |
| RQ-008 | 标签拖拽排序 | RequestTabs/DraggableTab.js | 拖动标签改变顺序 | 缺失 | — |
| RQ-009 | 标签栏溢出滚动：`Left Chevron` / `Right Chevron` 按钮 + 自动滚动到激活标签 | RequestTabs/index.js | 溢出时显示左右箭头，每次滚 120px；激活标签自动 scrollIntoView | 部分 | chrome.rs `ScrollArea::horizontal` 隐藏滚动条，可滚轮滚动；无箭头、无自动定位 |
| RQ-010 | 新建标签按钮 `New Transient Request` + 下拉 `HTTP` / `GraphQL` / `gRPC` / `WebSocket` | CreateTransientRequest/index.js | 在当前集合新建临时请求，按类型选择 | 部分 | chrome.rs `Icon::Plus` "New request" 仅新建 HTTP Untitled；WS/gRPC 走菜单页面 |
| RQ-011 | 标签右键菜单（容器） | RequestTabs/RequestTab/index.js `RequestTabMenu` | 右键标签弹出 MenuDropdown，含下列 9 项 | 已有 | B1：chrome.rs 标签右键菜单 |
| RQ-012 | 右键菜单 `New Request`（带快捷键提示） | 同上 | 打开 New Request 弹窗（目标为当前标签所在文件夹） | 已有 | B1： |
| RQ-013 | 右键菜单 `Clone Request` → Clone 弹窗（名称 "Enter Item name"、文件名、Clone） | 同上 + Sidebar/.../CloneCollectionItem | 复制当前请求为新文件 | 已有 | B1：克隆当前（含未保存）内容 |
| RQ-014 | 右键菜单 `Revert Changes`（无 draft 时禁用） | 同上 `handleRevertChanges` | 丢弃当前请求的未保存改动 | 已有 | B1： |
| RQ-015 | 右键菜单 `Close`（激活标签显示 Ctrl/Cmd+W 提示） | 同上 `handleCloseTab` | 关闭标签；有改动时**静默保存**后关闭 | 部分 | B1：有未保存改动时弹确认，不静默保存（决定 D5） |
| RQ-016 | 右键菜单 `Close Others` / `Close to the Left` / `Close to the Right`（无对应标签时禁用） | 同上 | 批量关闭其他/左侧/右侧标签，存在未保存时弹 SaveRequestsModal | 已有 | B1：app/tab_close.rs |
| RQ-017 | 右键菜单 `Close Saved` | 同上 `handleCloseSavedTabs` | 关闭所有无改动的标签 | 已有 | B1： |
| RQ-018 | 右键菜单 `Close All`（Ctrl/Cmd+Shift+W） | 同上 | 关闭全部标签，存在未保存时弹 SaveRequestsModal | 已有 | B1： |
| RQ-019 | 批量关闭未保存弹窗（SaveRequestsModal） | providers/App/ConfirmAppClose/SaveRequestsModal | "Hold on.." 列出未保存项（含 `Inspect tab` 跳转），按钮 `Don't Save` / `Cancel` / `Save`(多项时 `Save All`) | 已有 | B1：Don't Save / Cancel / Save（多项 Save All） |
| RQ-020 | 重命名标签 | — | JS 标签右键菜单**无** Rename；重命名在侧边栏（Ctrl/Cmd+R），见侧边栏清单 | 缺失 | 记录以免遗漏；Rust 只能在“另存为”时取文件名 |
| RQ-021 | 特殊标签（Collection/Folder/Environment Settings、Runner、Mock 等）在同一标签栏 | RequestTabs/RequestTab/index.js `SpecialTab` | 各类设置页以标签形式打开，各自 draft 确认弹窗 | 部分 | chrome.rs 只有 "Collection"、"Git"、"WebSocket"、"gRPC" 固定标签；详见其他清单 |
| RQ-022 | 示例标签（ExampleTab） | RequestTabs/ExampleTab | 打开请求的 Response Example 作为独立标签 | 缺失 | 无 examples 支持 |
| RQ-023 | 标签加载中/未找到状态（RequestTabLoading / RequestTabNotFound） | RequestTabs/RequestTab/* | 文件加载中显示名称+spinner；文件丢失显示未找到并可关闭 | 部分 | Rust 用全局 spinner 覆盖（`file_pending`），无标签内状态 |
| RQ-024 | 集合头部条（CollectionHeader：集合名/工作区切换、Request/App/File view、Variables、Runner、More actions 等） | RequestTabs/CollectionHeader | 标签栏上方集合级操作 | 部分 | chrome.rs `collection_bar()`；明细属集合/工作区清单 |
| RQ-025 | 快捷键 Ctrl/Cmd+W 关闭标签 | providers/Hotkeys/keyMappings.js `closeTab` | 关闭当前标签 | 已有 | src/app.rs `shortcuts()` |
| RQ-026 | 快捷键 Ctrl/Cmd+Shift+W 关闭全部 | keyMappings.js `closeAllTabs` | 关闭所有标签 | 已有 | B1： |
| RQ-027 | 快捷键 Ctrl/Cmd+S 保存 | keyMappings.js `save` | 保存当前请求（未命名则弹保存） | 已有 | app.rs `shortcuts()`；未命名请求用系统保存对话框 |
| RQ-028 | 快捷键 Ctrl/Cmd+Shift+S 保存全部标签 | keyMappings.js `saveAllTabs` | 保存所有未保存标签 | 已有 | B9：Save All Tabs |
| RQ-029 | 快捷键 Ctrl/Cmd+Shift+T 重新打开最近关闭标签 | keyMappings.js `reopenLastClosedTab` | 恢复最近关闭的标签 | 已有 | B1： |
| RQ-030 | 快捷键 Ctrl/Cmd+1…8 / Ctrl/Cmd+9 切换到第 N / 最后一个标签 | keyMappings.js `switchToTab*`/`switchToLastTab` | 按位置切换 | 已有 | B9：按位置切换 / 最后一个 |
| RQ-031 | 快捷键 Ctrl/Cmd+Shift+[ / ] 上/下一个标签 | keyMappings.js `switchToPreviousTab/NextTab` | 循环切换 | 已有 | B9：上/下一个标签（循环） |
| RQ-032 | 快捷键 Ctrl/Cmd+[ / ] 左/右移动标签 | keyMappings.js `moveTabLeft/Right` | 调整标签顺序 | 已有 | B9：左/右移动标签 |
| RQ-033 | 快捷键 Ctrl/Cmd+Enter 发送请求 | keyMappings.js `sendRequest` | 发送当前请求（运行中再次触发=重发） | 已有 | app.rs `shortcuts()` |
| RQ-034 | 快捷键 Ctrl/Cmd+N 新建请求 | keyMappings.js `newRequest` | 打开 New Request 弹窗 | 部分 | app.rs 直接新建 Untitled 标签，无弹窗 |
| RQ-035 | 快捷键 Ctrl/Cmd+J 切换请求/响应布局方向 | keyMappings.js `changeLayout` | 横向/纵向切换 | 已有 | B9：Cmd/Ctrl+J（B3）改由键位表驱动 |
| RQ-036 | 请求/响应分割条（拖动调整，双击复位） | RequestTabPanel/index.js `handleDragbarMouseDown` | 拖动改变比例，双击恢复默认 | 部分 | app.rs `SidePanel/TopBottomPanel::resizable`；无双击复位 |
| RQ-037 | 请求/响应布局：左右 / 上下 | RequestTabPanel/index.js `isVerticalLayout` | 切换布局方向（偏好持久化） | 部分 | chrome.rs 工具栏 `Side by side` / `Stack request and response`；宽度<730 自动上下；不持久化 |
| RQ-038 | 面板折叠指示器（拖到阈值折叠，点击展开） | RequestTabPanel/CollapsedPanelIndicator | "Click to expand {label} pane, or drag to resize" | 缺失 | — |
| RQ-039 | 请求文件状态页：RequestNotFound（`Close Tab` 按钮）/ RequestNotLoaded（大文件，Name/Path/Size + 加载选项）/ RequestIsLoading | RequestTabPanel/* | 异常或大文件时替代编辑器显示 | 缺失 | 打开失败只在底部错误条显示 |
| RQ-040 | 发送前 Prompt 变量弹窗 "Input Required"（`Continue`） | RequestPane/PromptVariables/PromptVariablesModal | 请求含 `{{?prompt}}` 变量时逐项输入 | 缺失 | — |
| RQ-041 | 发送失败 toast（NetworkError） | RequestTabPanel/index.js `handleRun` | 网络错误 toast 5 秒 | 部分 | app.rs `render_reply` 在响应区红字显示错误 |
| RQ-042 | File Mode：请求以原始文件编辑（FileEditor） | RequestTabPanel/index.js `collection.fileMode` | 集合切到文件模式时请求页为纯文本 .bru/.yml 编辑器 | 缺失 | — |
| RQ-043 | Method 下拉：`GET` `POST` `PUT` `DELETE` `PATCH` `OPTIONS` `HEAD` `TRACE` `CONNECT`（按方法着色） | RequestPane/QueryUrl/HttpMethodSelector | 选择 HTTP 方法 | 已有 | B1：TRACE、CONNECT，bru/yml 往返测试 |
| RQ-044 | Method 下拉 `+ Add Custom`（自定义方法输入框，Enter 确认/Escape 取消，自动大写） | 同上 `handleAddCustomMethod` | 输入任意方法名 | 缺失 | — |
| RQ-045 | URL 编辑器 placeholder "Enter URL or paste a cURL request" | RequestPane/QueryUrl/index.js | 空时提示 | 部分 | editor.rs placeholder 为 "https://api.example.com/users" |
| RQ-046 | URL 中 `{{var}}` 高亮（有效/无效不同色）与 `:pathParam` 高亮 | SingleLineEditor + utils/common/codemirror `defineCodeMirrorBrunoVariablesMode` | 变量着色，未定义变量标红 | 已有 | B7：codeedit::VarText（URL 模式）：{{var}} 按能否解析着色（Bruno 浅色主题绿/红），:pathParam 着色；差异：`{{ name }}` 带空格按 Rust 插值去空格判为有效（JS 判红）；path 参数恒为有效色（Path 表由 URL 自动同步） |
| RQ-047 | URL/字段变量自动补全（输入 `{` / `{{` 弹出带作用域的变量列表） | utils/codemirror/autocomplete.js | 按 Request/Folder/Collection/Environment/Global/Runtime/Process Env/Dynamic 列出 | 部分 | B7：URL、表格 Value/Description 单元格、代码编辑器（含文件夹/集合设置）：`{{` 后（单行字段另含单个 `{`）弹出候选，同 JS 忽略大小写过滤（$ 名称亦然）、前缀匹配在前、子串匹配在后，各组按 Global/Collection/Environment/Folder/Request/Runtime/Process Env/Dynamic 再按名称（localeCompare 近似）排序并标作用域，已完整输入的名称仍列出，最多 50 条；↑↓/Enter/Tab 选择，鼠标在行上按下即选中并把焦点还给编辑器，Esc 关闭，自动补齐缺少的 `}}`；B7b：WebSocket/gRPC 的 URL 与消息编辑器已接入（变量取其文件所在文件夹/集合 + 自身 vars）；缺 OAuth2 作用域、按 `.` 分段逐级提示、作用域图标（B7c） |
| RQ-048 | 变量悬停信息浮层（brunoVarInfo） | utils/codemirror/brunoVarInfo.js | 显示变量名、作用域徽标、值；可内联编辑值、secret 显隐、只读说明（"read-only"/"Set by scripts (read-only)"/"No active environment"）、非法名警告、动态变量说明 | 部分 | B7：悬停 {{var}} 显示名称+作用域徽标、插值后的值（同 JS interpolate，可选中）+ Copy（复制插值后的值）；只读说明 "read-only"/"Set by scripts (read-only)"/"No active environment"、非法名与未知动态变量警告、动态变量说明；未设置的 process.env.X 同 JS 显示 Process Env + read-only；缺行内编辑值、跳转定义、Add to 作用域切换、OAuth2/继承说明（B7b）；secret 遮罩按 D10 无对象 |
| RQ-049 | 粘贴 cURL 自动导入（HTTP / GraphQL） | RequestPane/QueryUrl/index.js `handleHttpPaste`/`handleGraphqlPaste` | 粘贴 `curl ...` 时解析出 URL/方法/头/body/auth 填入；toast "cURL command imported successfully" | 已有 | B13：HTTP / GraphQL 请求 URL 栏粘贴 `curl …`（editor.rs paste_curl）填入 URL、方法、请求头（命令有头时）、body（json/xml/text/表单/multipart/文件）与 auth（Basic/Digest/NTLM）；GraphQL 只填 URL/方法/头/query/variables 并 toast `GraphQL query imported successfully`；无效命令 toast `Invalid cURL command`。与 JS 差异：HTTP 导入成功不弹 toast（JS handleHttpPaste 亦无成功 toast） |
| RQ-050 | URL 栏 Enter 发送 / Alt+Enter | SingleLineEditor `extraKeys` | Enter 运行；Alt+Enter 运行（或允许换行时插入换行） | 已有 | editor.rs `url.lost_focus() && Enter` |
| RQ-051 | URL 中换行显示为 ↲ 箭头 | SingleLineEditor `_updateNewlineMarkers` | 显示隐藏换行 | 缺失 | — |
| RQ-052 | Ctrl/Cmd+点击 URL 外部打开 | SingleLineEditor `setupLinkAware` | 链接感知 | 缺失 | — |
| RQ-053 | URL ↔ Query 参数双向同步 | RequestPane/QueryParams + slices | 编辑 URL 更新 Query 表，编辑表更新 URL，禁用行保留 | 已有 | src/query.rs `from_url`/`from_table`/`on_open` |
| RQ-054 | Path 参数由 URL `:name` 自动生成 | collections slice `requestUrlChanged` | 输入 `/users/:id` 自动出现 path 行 | 缺失 | Rust path 表需手工添加 |
| RQ-055 | `Generate Code` 按钮（代码图标，空 URL 时 toast "URL is required"） | RequestPane/QueryUrl/index.js | 打开生成代码弹窗 | 已有 | B11：URL 栏保存按钮左侧的 `</>` 按钮（提示 "Generate Code"）；空 URL 时 toast "URL is required" |
| RQ-056 | 保存按钮（软盘图标，tooltip "Save (Ctrl + S)"，有改动时变色） | RequestPane/QueryUrl/index.js | 有改动才可保存 | 部分 | editor.rs `Icon::DeviceFloppy` "Save request"；无变色、tooltip 无快捷键 |
| RQ-057 | `Send` / `Cancel` 按钮 | RequestPane/SendButton | 运行中显示 Cancel（本 fork 中 HTTP 的 cancel 处理为空函数） | 已有 | editor.rs `primary(... "Send"/"Cancel")`，Rust Cancel 会真正中止任务 |
| RQ-058 | 请求子标签：`Params` `Body` `Headers` `Auth` `Vars` `Script` `Assert` `Tests` `Docs` `App` `Settings` | RequestPane/HttpRequestPane/index.js `TAB_CONFIG` | 切换请求编辑面板，按请求标签记忆 | 部分 | B2：editor.rs `editor()` 新增 Docs；App 标签（RQ-134）不在范围；GraphQL 时 Body 改名 "GraphQL" |
| RQ-059 | 子标签指示：Params/Headers/Vars/Assert 启用数上标；Body/Auth/Script/Tests/Docs/App/Settings 圆点；脚本/测试错误红点 | HttpRequestPane `indicators` + StatusDot | 一眼看出哪些面板有内容 | 部分 | B2：editor/logic.rs `mark()` + theme.rs `tab_marked()`：计数上标与圆点同 JS；Auth 继承时按集合/文件夹解析；无脚本/测试错误红点 |
| RQ-060 | 子标签溢出 `>>` 菜单（ResponsiveTabs，测量宽度，激活项换入可见区） | ui/ResponsiveTabs | 窄宽度下多余标签进入下拉 | 部分 | editor.rs 按固定阈值显示 9/6/4 个 + ChevronsRight 菜单，激活溢出项以文字提示 |
| RQ-061 | Params：`Query` 表（Name / Value / Description，Value 为多行编辑器带变量补全） | RequestPane/QueryParams | 编辑查询参数 | 部分 | B7：Value/Description 单元格有变量着色、悬停与 `{{` 补全；仍为单行（多行见 RQ-144） |
| RQ-062 | Params：`Bulk Edit` ↔ `Key/Value Edit` 切换 | QueryParams + BulkEditor | 原位切换为文本编辑，`name:value` 每行，`//` 前缀=禁用 | 部分 | editor.rs `bulk()`：弹窗+`Apply`/`Cancel`，只编辑启用行（禁用行保留不显示），无 `//` 语法 |
| RQ-063 | Params：`Path` 标题 + InfoTip（说明 `:name` 用法） | QueryParams | 解释路径变量 | 已有 | B2：editor.rs Path 标题 + `info_tip`（JS 文案） |
| RQ-064 | Params：Path 表（名称只读，无勾选/删除/新增行） | QueryParams `pathColumns` | 只能填值 | 已有 | B2：`Columns.fixed`：名称只读，无勾选/删除/新增行；无路径参数时仅显示标题 |
| RQ-065 | 表格：启用勾选框 | EditableTable | 每行启用/禁用 | 已有 | editor.rs `table()` Checkbox |
| RQ-066 | 表格：删除行（垃圾桶） | EditableTable | 删除该行 | 已有 | editor.rs Trash 图标 "Remove row" |
| RQ-067 | 表格：末尾空行自动新增 | EditableTable `createEmptyRow` | 在空行输入即新增 | 已有 | editor.rs `blank` 行 |
| RQ-068 | 表格：拖拽排序（grip 手柄） | EditableTable + useMouseRowDrag | 行重排 | 缺失 | — |
| RQ-069 | 表格：列宽拖动调整（按标签持久化） | EditableTable `resize-handle` | 调整列宽 | 缺失 | 列宽按比例固定 |
| RQ-070 | 表格：可排序列头（A-Z / Z-A 循环，Vars 名称列） | EditableTable/ColumnSortHeader + hooks/useSortCycle | "Sorted A-Z"/"Sorted Z-A" | 部分 | B2：Vars 名称列 A-Z/Z-A/原顺序循环（editor/logic.rs `Sort`，按标签页记忆）；其他表格未启用排序 |
| RQ-071 | 表格：Description 列（多行编辑器，`{{` 补全） | EditableTable/descriptionColumn.js | 每行备注 | 部分 | B7：单行，带变量着色/悬停/`{{` 补全；长文本 hover 显示；非多行编辑器 |
| RQ-072 | BulkEditor 元数据保留（description 按名称+邻近匹配） | BulkEditor `preserveMetadata` | 批量编辑后不丢备注 | 已有 | src/query.rs `preserve_descriptions` |
| RQ-073 | Body 模式选择器（分组下拉）：Form → `Multipart Form` `Form URL Encoded`；Raw → `JSON` `XML` `TEXT` `SPARQL`；Other → `File / Binary` `No Body`；位于子标签栏右侧 | RequestPane/RequestBody/RequestBodyMode, BodyModeSelector | 切换 body 模式 | 部分 | editor.rs "FORMAT" ComboBox，平铺原始 id（none/json/…），位置在面板内 |
| RQ-074 | `No Body` 空态 | RequestPane/RequestBody | 显示 "No Body" | 已有 | editor.rs "Select a format to add a request body." |
| RQ-075 | JSON 编辑器（语法高亮、jsonlint 校验（变量占位兼容）、折叠、Ctrl/Cmd+/ 注释、变量高亮） | RequestBody → CodeEditor mode=application/ld+json | 编辑 JSON body | 已有 | B7：codeedit::code JSON 模式：语法高亮、变量着色/悬停/补全、查找替换、行号；B7b：jsonlint（同 JS 允许注释，字符串外 `{{var}}` 当作值；serde_json 报首个错误，行号变红加下划线、悬停显示消息；JS 在错误列打标记）、折叠（见 RQ-147）、Ctrl/Cmd+/ `//` 注释切换；被换行截断的值（如 `tru⏎`）报在该值所在行（同 jsonlint）；超过 512 KB 不做 lint 与折叠（同 JS degraded） |
| RQ-076 | XML / TEXT / SPARQL 编辑器 | RequestBody → CodeEditor | 对应语法模式 | 部分 | B7：XML 语法高亮；TEXT/SPARQL 为纯文本模式（SPARQL 无语法模式）；均有变量着色/悬停/补全/查找替换 |
| RQ-077 | `Prettify` 按钮（JSON/XML）+ Alt+Shift+F；失败 toast "Unable to prettify. Invalid JSON/XML format." | RequestBody/RequestBodyMode `onPrettify` | 格式化 body | 缺失 | — |
| RQ-078 | Form URL Encoded 表（Key / Value / Description，可排序） | RequestPane/FormUrlEncodedParams | 编辑表单字段 | 部分 | editor.rs `table(…, false)`：列名 Name/Value，无 Description、无排序 |
| RQ-079 | Multipart Form 表（Key / Value(文本或文件) / `Select File` 上传按钮 / Content-Type(placeholder "Auto") / Description / 勾选 / 删除 / 排序） | RequestPane/MultipartFormParams | 编辑 multipart | 部分 | src/uploads/editor.rs `multipart()`：`+  Text`/`+  Files` 行、"Field name"、"Content-Type (auto)"、`Choose files…`；无 Description、无排序；文本/文件类型创建后不可切换 |
| RQ-080 | Multipart 文件 chips（文件名 chip、× 移除、溢出 "N more files" 下拉、继续添加） | MultipartFileChipsCell | 紧凑显示多文件 | 部分 | uploads/editor.rs `paths()` 每个文件一行路径文本框 + `Choose…` + `×` |
| RQ-081 | File / Binary 表（File `Select File` / Content-Type "Auto" / `Selected` 单选 / Description / 删除 / `+ Add File`） | RequestPane/FileBody + FilePickerEditor | 选择要发送的二进制文件 | 部分 | uploads/editor.rs `binary()`：`Send` 单选、路径、`Choose…`、Content-Type、`×`、`+  Add file`；无 Description |
| RQ-082 | GraphQL body | GraphQLRequestPane / GraphQLVariables / QueryEditor（JS 中是独立 graphql-request 类型，非 body 模式） | Query / Variables / Schema 文档 | 部分 | src/graphql/ui.rs（Rust 作为 body_type）；详见 GraphQL 清单 |
| RQ-083 | Headers 表（Name 标准头自动补全 / Value MIME 自动补全 / Description） | RequestPane/RequestHeaders | 编辑请求头 | 部分 | editor.rs `headers()`：无自动补全 |
| RQ-084 | Headers `Bulk Edit` | RequestHeaders + BulkEditor | 同 RQ-062 | 部分 | editor.rs `bulk()` 弹窗 |
| RQ-085 | `Show Additional Headers (N)` / `Hide Additional Headers`（眼睛图标）及分组 "Inherited & Runtime Headers (N)" / "Request Headers (N)" 可折叠 | RequestHeaders | 查看继承自集合/文件夹的头和运行时默认头 | 缺失 | — |
| RQ-086 | 继承头来源链接 "Open headers in {source}" | RequestHeaders `renderInheritedHeaderAction` | 跳到集合/文件夹设置的 Headers | 缺失 | — |
| RQ-087 | 默认头提示（User-Agent 等，可省略说明） | RequestHeaders `defaultHeaderHint` | info 图标解释运行时默认头 | 缺失 | — |
| RQ-088 | Auth 模式下拉：`AWS Sig v4` `Basic Auth` `Bearer Token` `Digest Auth` `NTLM Auth` `OAuth 1.0` `OAuth 2.0` `WSSE Auth` `API Key` `Akamai EdgeGrid` `Inherit` `No Auth` | RequestPane/Auth/AuthMode | 选择认证方式 | 已有 | B8：12 种模式全部可选，按 JS 请求菜单顺序和名称（collection 设置用 JS 集合菜单顺序：WSSE 第三、无 Inherit），Akamai EdgeGrid 后带 "Beta" 徽章 |
| RQ-089 | `Inherit`：显示 "Auth inherited from {name}"、继承模式链接（打开来源设置）、只读展示继承字段 | RequestPane/Auth/InheritedAuth | 了解实际生效的认证 | 缺失 | Rust inherit 只显示 OAuth2 "Review OAuth 2.0 settings" |
| RQ-090 | `No Auth` | Auth/AuthFields | 无字段 | 已有 | — |
| RQ-091 | Basic Auth：`Username`、`Password`（secret 掩码+眼睛+敏感警告） | Auth/BasicAuth | 填写凭据 | 部分 | editor.rs Grid，标签为原始 key，密码固定掩码（`{{` 开头不掩码），无眼睛、无警告 |
| RQ-092 | Bearer Token：`Token`（secret） | Auth/BearerAuth | 填写 token | 部分 | 同上 |
| RQ-093 | Digest Auth：`Username`、`Password` | Auth/DigestAuth | Digest 认证 | 部分 | B8：editor.rs signed_auth_panel（Username / Password 遮罩+眼睛）；bruno-http sign/digest.rs：首个 401 + `WWW-Authenticate: Digest` 时重试一次（qop=auth、nc=00000001、48 位 cnonce、opaque），请求已有 Authorization 或用户名/密码为空时不应答（同 JS）；与 JS 不同：另支持 MD5-sess、SHA-256、SHA-256-sess（JS 只接受 MD5，其它算法直接返回 401）；跨源重定向且未转发 Authorization 时目标的 401 不再应答（D9），同源重定向丢掉旧 URI 的 Digest 头并重新应答；空 opaque 不发送、URL 末尾单独的 `?` 不计入 uri（同 JS）；用户名按 Node 写成 Latin-1 字节（超出 U+00FF 的字符请求报错，同 Node）；部分原因：密码字段明文时缺 SensitiveFieldWarning（见 RQ-116） |
| RQ-094 | NTLM Auth：`Username`、`Password`、`Domain` | Auth/NTLMAuth | NTLM 认证 | 部分 | B8：表单 Username / Password（遮罩）/ Domain；sign/ntlm.rs Type1→Type2→Type3 握手（Type2 带 NTLM2 key 时 LMv2/NTLMv2，否则 LM/NTLM v1；手写 MD4），每次请求用新的 HTTP/1.1 连接池顺序发送，握手在同一 TCP 连接上（本地测试验证）；重定向后同源或转发 Authorization 时重新协商；客户端证书 + HTTPS 代理时握手走与 dispatch 相同的嵌套连接（同一连接，服务器关闭后重连）；跨源重定向且未转发 Authorization 时，无论握手进行到哪一步，本次请求都不再协商（D9）；Timeline / 网络日志中 NTLM 消息显示为 `Authorization: NTLM <redacted>`；Domain 为空时按 JS 发送并参与哈希的空域；OEM 字符串（含 Type 1）每字符一字节（同 ntlm-client）；工作站名同 Node os.hostname()：Unix（含 macOS）用 gethostname，Windows 用 COMPUTERNAME，取不到则为空；部分原因：reqwest 连接池无法强制指定连接，服务器 401 时关闭连接则握手失败；PAC 只用第一条路由（不做故障转移）；不发送 JS 的 `X-retry: false` 头；密码字段明文时缺 SensitiveFieldWarning（见 RQ-116） |
| RQ-095 | WSSE Auth：`Username`、`Password` | Auth/WsseAuth | WSSE 认证 | 部分 | B8：表单 Username / Password（遮罩）；`X-WSSE: UsernameToken Username=…, PasswordDigest=base64(hex(sha1(nonce+created+password))), Nonce=<16 字节 hex>, Created=<ISO 毫秒>`，同 JS；跨源重定向按 D9 去掉；用户名按 Node 写成 Latin-1 字节；部分原因：密码字段明文时缺 SensitiveFieldWarning（见 RQ-116） |
| RQ-096 | AWS Sig v4：`Access Key ID`、`Secret Access Key`、`Session Token`、`Service`、`Region`、`Profile Name` | Auth/AwsV4Auth | AWS 签名 | 部分 | B8：表单 6 个字段（Secret Access Key / Session Token 遮罩）；sign/awsv4.rs 按 aws4 库签名：X-Amz-Date、X-Amz-Security-Token、s3 的 X-Amz-Content-Sha256、有正文时补 Content-Type/Content-Length，签名除 authorization/user-agent 等外的全部请求头 + host，服务/区域可从 *.amazonaws.com 主机名推断；AWS 测试套件 get-vanilla 等向量通过；每跳重签，跨源重定向不重签；部分：Profile Name 只读 ~/.aws/credentials 与 ~/.aws/config 的静态密钥（无 SSO / assume-role / credential_process）；查询串中非 UTF-8 的转义按 Node querystring 解为 U+FFFD 再签名；密钥字段明文时缺 SensitiveFieldWarning（见 RQ-116） |
| RQ-097 | Akamai EdgeGrid：`Access Token`、`Client Token`、`Client Secret`、`Base URL`；`Advanced Settings`：`Nonce`、`Timestamp`、`Headers to Sign`、`Max Body Size` | Auth/EdgeGridAuth/index.tsx | EdgeGrid 签名 | 部分 | B8：Access Token / Client Token / Client Secret（遮罩）+ "Advanced Settings"（Base URL / Nonce / Timestamp / Headers to Sign / Max Body Size，带 JS 同文 InfoTip）；sign/edgegrid.rs EG1-HMAC-SHA256，Akamai 官方向量通过；Base URL 为空时以请求 URL 作占位提示（JS 直接显示为值）；Advanced Settings 图标用齿轮（图标子集无 adjustments）；Max Body Size 非数字时保存报错（JS 静默存 null）；正文按字节截断（JS 按字符）；URL 末尾单独的 `?` 不计入签名路径（同 JS）；空 Max Body Size 在 .yml 中省略该键（同 bruno-filestore），只在该字段改动时校验；部分原因（与 JS 的剩余差异）：Base URL 占位提示、齿轮图标、Max Body Size 非数字时保存报错、正文按字节截断（均见上），以及密钥字段明文时缺 SensitiveFieldWarning（见 RQ-116） |
| RQ-098 | API Key：`Key`、`Value`(secret)、`Add To` 下拉 `Header` / `Query Param` | Auth/ApiKeyAuth | API Key 认证 | 部分 | editor.rs placement 用 selectable "header"/"query"；标签原始 key |
| RQ-099 | OAuth 1.0 基本字段：`Consumer Key`、`Consumer Secret`（RSA 时隐藏）、`Token`、`Token Secret` | Auth/OAuth1 | OAuth1 凭据 | 部分 | src/editor/oauth1.rs 全字段平铺，标签为 consumerKey 等原始名，不随签名方法隐藏 |
| RQ-100 | OAuth 1.0 `Signature Method`：HMAC-SHA1/256/512、RSA-SHA1/256/512、PLAINTEXT | Auth/OAuth1 | 选择签名算法 | 已有 | oauth1.rs ComboBox `OAuth1::METHODS` |
| RQ-101 | OAuth 1.0 `Private Key`（RSA 时显示；编辑器 + `Upload File` + `Clear file`） | Auth/OAuth1 | 提供 RSA 私钥 | 部分 | oauth1.rs 多行文本，支持 `@file(path)` 文本，无上传/清除按钮，不随方法显隐 |
| RQ-102 | OAuth 1.0 `Add Params To`：`Header` / `Query Params` / `Body`（Body 时警告文案） | Auth/OAuth1 | 签名参数位置 | 部分 | oauth1.rs header/query/body + "Replaces a non-form body with an OAuth form." 原始值标签 |
| RQ-103 | OAuth 1.0 `Include Body Hash` 勾选 | Auth/OAuth1 | 对非表单 body 计算 hash | 已有 | oauth1.rs "Hash non-form bodies" |
| RQ-104 | OAuth 1.0 `Advanced` 折叠区：`Callback URL`、`Verifier`、`Timestamp`、`Nonce`、`Version`、`Realm` | Auth/OAuth1 | 高级参数 | 部分 | oauth1.rs 全部字段常显，无折叠；Timestamp/Nonce 提示 "Generated on send" |
| RQ-105 | OAuth 2.0 Grant Type 下拉：`Password Credentials` `Authorization Code` `Implicit` `Client Credentials` | Auth/OAuth2/GrantTypeSelector | 选择授权类型 | 部分 | src/oauth2/ui.rs `edit()` "Grant"：缺 Implicit，显示原始 id |
| RQ-106 | OAuth 2.0 Configuration 字段：`Callback URL`、`Authorization URL`、`Access Token URL`、`Client ID`、`Client Secret`、`Scope`、`State`、`Username`/`Password`（按 grant 显示） | Auth/OAuth2/*/inputsConfig.js | 填写端点与客户端信息 | 已有 | oauth2/ui.rs（标签 "Token URL" 等略有不同） |
| RQ-107 | OAuth 2.0 `Use system browser for OAuth` 勾选 | Auth/OAuth2/AuthorizationCode | 用系统浏览器或内置窗口授权 | 部分 | Rust 始终系统浏览器（"Browser sign-in is always manual"），无开关 |
| RQ-108 | OAuth 2.0 `Add Credentials to`：`Request Body` / `Basic Auth Header` | Auth/OAuth2/* | 客户端凭据位置 | 已有 | oauth2/ui.rs "Send credentials in" body/basic_auth_header |
| RQ-109 | OAuth 2.0 `Use PKCE` 勾选 | Auth/OAuth2/AuthorizationCode | 启用 PKCE | 已有 | oauth2/ui.rs "PKCE (S256)" true/false |
| RQ-110 | OAuth 2.0 Token 区：`Token Source`(Access Token / ID Token)、`Token ID`、`Add token to`(Header / URL)、`Header Prefix` / `Query Param Key` | Auth/OAuth2/* | 令牌使用方式 | 已有 | oauth2/ui.rs "Use token"/"Credentials ID"/"Place token in"/"Header prefix"/"Query key" |
| RQ-111 | OAuth 2.0 `Refresh Token URL` | Auth/OAuth2/* | 刷新端点 | 已有 | oauth2/ui.rs "Refresh URL" |
| RQ-112 | OAuth 2.0 Settings：`Automatically fetch token if not found`、`Auto refresh token (with refresh URL)`（Implicit 为 `Auto fetch token`） | Auth/OAuth2/* | 发送时自动取/刷新 | 已有 | oauth2/ui.rs "Auto-fetch on send"/"Auto-refresh on expiry" 下拉 true/false |
| RQ-113 | OAuth 2.0 `Advanced Settings` → Additional Params：`Authorization` / `Token` / `Refresh` 子标签，表 Key / Value / Send In(headers/queryparams/body) / 启用 / 删除，`Add Parameter` | Auth/OAuth2/AdditionalParams | 附加参数 | 缺失 | — |
| RQ-114 | OAuth 2.0 操作按钮：`Get Access Token`、`Refresh Token`（有 refresh_token 时）、`Cancel Authorization`（系统浏览器等待时）、`Clear Cache` | Auth/OAuth2/Oauth2ActionButtons | 获取/刷新/取消/清除令牌，toast 提示 | 部分 | oauth2/ui.rs 需先点 Rust 独有 `Review OAuth 2.0 settings`，再 `Get token`/`Sign in via browser`、`Refresh token`、`Clear token`；进行中 `Cancel` |
| RQ-115 | OAuth 2.0 令牌查看器：可折叠 Access/Refresh/ID Token 区、`Copy token`、Decoded Payload(JWT)、"Expires in …"/"Expired"、Token Type、Scope、"No token found"、错误提示 | Auth/OAuth2/Oauth2TokenViewer | 查看令牌详情 | 部分 | oauth2/ui.rs 仅状态文字（Token available/Expired/No token · 放置位置），不显示令牌内容 |
| RQ-116 | 敏感字段警告图标（secret 字段明文时） | SensitiveFieldWarning/index.js | 提示应改为 secret 变量 | 缺失 | — |
| RQ-117 | 敏感警告浮层动作：`Save as secret variable` / `Mark as secret` / `Move to environment` | SensitiveFieldWarning/SensitiveWarningPopover | 一键转为 secret | 缺失 | — |
| RQ-118 | Secret 变量表单："Save as a secret variable"、from {source}、`Name`、`Value`、`Save to`（Collection Environment / Global Environment）、`Close` | SensitiveWarningPopover/SecretVariableForm | 创建 secret 变量并替换字段为 `{{name}}` | 缺失 | — |
| RQ-119 | Vars `Pre Request` 表（Name 可排序 / Value / Description） | RequestPane/Vars/VarsTable | 请求级变量 | 已有 | B2：editor.rs `sorted_variables()`，Name 可排序 |
| RQ-120 | Vars 数据类型选择器（`string` `number` `boolean` `object`） | DataTypeSelector | 指定变量类型并校验 | 已有 | B2：值单元格右侧类型菜单 + 校验警告（vartype.rs）；发送时按 JS 规则转换（engine.rs `load_vars`）；整串 {{ref}} 不警告 |
| RQ-121 | Vars 明文变量警告浮层（plainVariableUsageWarning） | VarsTable + SensitiveWarningPopover | 名称像敏感值时提示 | 缺失 | — |
| RQ-122 | Vars `Post Response` 表（Name / `Expr` + InfoTip "You can write any valid JS expression here" / Description） | Vars/VarsTable | 响应后变量 | 已有 | B2：列名 "Expr" + InfoTip "You can write any valid JS expression here" |
| RQ-123 | Script 子标签 `Pre Request` / `Post Response`（各带状态点/错误点） | RequestPane/Script | 切换前置/后置脚本 | 部分 | editor.rs selectable_value，无状态点 |
| RQ-124 | 脚本编辑器：JS 高亮、bru/req/res API 自动补全（含详情面板）、lint、折叠、搜索 | Script → CodeEditor mode=javascript, utils/codemirror/autocomplete.js | 写脚本 | 部分 | B7：JavaScript 语法高亮、变量着色/悬停/`{{` 补全、查找替换、行号；B7b：bru/req/res API 补全（codeedit/api_manifest.rs 取自 bruno-js script-api.d.ts 清单，按脚本类型过滤：pre-request 无 res、gRPC 钩子仅 bru 与 bru.grpc；逐段提示、前缀在前子串在后、最多 50 条、必填/全部参数两种写法、`jar().` 空调用链），右侧详情面板（签名、摘要、说明、示例+Copy、Docs 链接到 api-reference.usebruno.com），↑↓/Enter/Tab/点击选择、Esc 关闭，Ctrl+Space 无单词时列全局；折叠（RQ-147）；缺 JSHint lint（无 JS 引擎，B7c） |
| RQ-125 | AI 助手按钮（Script / Tests / Docs / App 子标签栏右侧） | RequestPane/TabBarAiAssist + AIAssist | AI 生成/修改脚本并应用 | 缺失 | — |
| RQ-126 | Assert 表（`Expr` / `Operator` 下拉 / `Value` / Description / 启用 / 删除 / 排序） | RequestPane/Assertions | 断言 | 部分 | editor.rs Name/Value 两列自由文本（如 `res.status` + `eq 200`） |
| RQ-127 | Assert 运算符下拉：eq neq gt gte lt lte in notIn contains notContains length matches notMatches startsWith endsWith between isEmpty isNotEmpty isNull isUndefined isDefined isTruthy isFalsy isJson isNumber isString isBoolean isArray | Assertions/AssertionOperator | 选择运算符（一元运算符禁用值输入） | 缺失 | 需手写在 Value |
| RQ-128 | Tests 编辑器 | RequestPane/Tests | JS 测试脚本 | 部分 | B7：同 RQ-124（JS 高亮、查找替换、变量）；缺 API 补全、lint、折叠 |
| RQ-129 | Docs 子标签 + `Edit` / `Preview` 切换按钮 | Documentation, Documentation/DocsAction | 请求文档 | 已有 | B2：Docs 子标签，右侧 `Edit`/`Preview` 按钮（按标签页记忆） |
| RQ-130 | Docs 编辑模式切换 `Rich Text` / `Markdown` | ModeSwitch, Documentation/DocsEditor | 富文本或 GFM 源码编辑 | 缺失 | — |
| RQ-131 | Docs 富文本工具栏：段落 `Normal`/`Heading 1`–`Heading 6`、bold、italic、strike、link（编辑/打开浮层）、bullet/ordered/task list、table、code、code block、blockquote、undo、redo、`More formatting options` | ui/RichTextEditor | 所见即所得编辑 | 缺失 | — |
| RQ-132 | Docs 表格菜单：`Delete table`、`Add row above`、`Add row below`、`Delete row`、`Add column left`、`Add column right`、`Delete column` | ui/RichTextEditor/components/EditorTableMenu | 表格编辑 | 缺失 | — |
| RQ-133 | Docs 预览（渲染 markdown，双击进入编辑） | Documentation/DocsEditor | 只读查看 | 已有 | B2：src/markdown.rs 预览（标题、段落、粗/斜/删除线、行内代码、代码块、列表/任务列表、链接→浏览器、引用、分割线、表格）；双击进入编辑；集合文档共用 |
| RQ-134 | `App` 子标签（HTML 编辑器，Settings 中 `Enable App` 开启后出现） | RequestPane/AppCodeEditor | 请求内嵌 App 代码 | 缺失 | — |
| RQ-135 | Settings 说明文案 "Configure request settings for this item." | RequestPane/Settings | 面板说明 | 已有 | B2：editor/settings.rs 说明文案 |
| RQ-136 | Settings `Tags`（TagList：标签 chip、`Remove tag`、输入 "e.g. Production ready"、按集合已有标签补全、可展开的继承文件夹标签） | RequestPane/Settings/Tags, TagList | 给请求打标签（用于 Runner 过滤） | 已有 | B2：editor/settings.rs `tags()`：chip + "Remove tag"、"e.g. Production ready"、Enter 添加、JS 校验文案、集合标签补全、"N Inherited from parent" 文件夹标签 |
| RQ-137 | Settings `URL Encoding` 开关 | RequestPane/Settings | 自动编码 URL 查询参数 | 已有 | B2：开关 "URL Encoding" + 说明 |
| RQ-138 | Settings `Automatically Follow Redirects` 开关 | RequestPane/Settings | 跟随重定向 | 已有 | B2：开关 "Automatically Follow Redirects" + 说明 |
| RQ-139 | Settings `Forward Authorization on Redirect`（跨源时也发送 Authorization/Proxy-Authorization） | RequestPane/Settings | 重定向转发认证头 | 已有 | B2：开关 "Forward Authorization on Redirect"（默认开）；同源始终保留，跨源关闭时去掉 Authorization/Proxy-Authorization（crates/http `follow()`） |
| RQ-140 | Settings `Enable App` 开关 | RequestPane/Settings | 显示 App 标签与 App 视图 | 缺失 | — |
| RQ-141 | Settings `Max Redirects` 输入 | RequestPane/Settings + SettingsInput | 最大重定向次数 | 已有 | B2：数字输入 "Max Redirects" + 说明（与 JS 一样不随跟随开关禁用） |
| RQ-142 | Settings `Timeout (ms)`（可继承集合值，InheritableSettingsInput） | RequestPane/Settings + InheritableSettingsInput | 超时，留空继承 | 已有 | B2：`timeout: inherit` 读写；继承时禁用输入并以继承值为占位、`Override`/`Inherit` 链接；（B2 时 Native 无 Preferences 超时）；B9：继承值取 Preferences > General 的 Request Timeout，"Inherited from Preferences" 来源链接打开 Preferences > General |
| RQ-143 | 单行/多行编辑器 secret 掩码 + 眼睛显隐按钮 | SingleLineEditor `secretEye`, MultiLineEditor/SecretEyeButton | 查看/隐藏敏感值 | 部分 | B2：theme.rs `secret_edit()` 眼睛按钮（HTTP/WS/gRPC/OAuth1/OAuth2 单行密钥字段，默认掩码）；多行编辑器未做 |
| RQ-144 | MultiLineEditor：表格单元格可多行、Ctrl/Cmd+Enter 运行、变量高亮/补全 | MultiLineEditor | 编辑长值 | 部分 | B7：表格单元格有变量着色/悬停/补全（单行 VarText）；无多行单元格 |
| RQ-145 | CodeEditor 搜索栏（Ctrl/Cmd+F）："Search..."、正则/区分大小写/全词切换、`Previous (Shift+Enter)`、`Next (Enter)`、匹配计数、`Close`/Esc | CodeMirrorSearch | 编辑器内查找 | 部分 | B7：Ctrl/Cmd+F 打开浮动搜索栏："Search..."、"N / M"/"0 results"、区分大小写 Aa、全词 W、Previous (Shift+Enter)/Next (Enter)、Close；查找或替换框中 Esc 关闭；选中文本作初始查询，匹配高亮并滚动（标记上限 100000）；缺正则开关（不加 regex 依赖，D4）；大小写折叠仅 ASCII |
| RQ-146 | CodeEditor 替换（Cmd+Alt+F / Ctrl+H）："Replace..."、`Replace`、`Replace all`、`Show replace`/`Hide replace` | CodeMirrorSearch | 查找替换 | 已有 | B7："Replace..."、Replace（Enter 亦可，替换后跳到替换文本之后的下一处，同 JS）、Replace all（不受标记上限限制，替换全部）、Ctrl/Cmd+Enter 全部替换、Show replace/Hide replace；Ctrl+H / Cmd+Alt+F 直接打开替换 |
| RQ-147 | CodeEditor 折叠（gutter 折叠、Ctrl/Cmd+Y 全部折叠、Ctrl/Cmd+I 全部展开，JSON/XML 显示折叠计数） | CodeEditor `foldOptions` | 代码折叠 | 已有 | B7b：codeedit/fold.rs + gutter.rs：JSON/JavaScript/GraphQL 括号折叠（跳过字符串与注释）、XML 元素折叠（跳过注释/CDATA/属性引号）；JavaScript 跳过正则字面量 `/…/`、GraphQL 跳过 `"""块字符串"""`（同 CodeMirror 按 token 类型）；超过 512 KB 无折叠（同 JS degraded）；gutter 三角点击折叠/展开，Ctrl/Cmd+Y 全部折叠、Ctrl/Cmd+I 全部展开；折叠后显示 `↤n↦`（JSON 键/元素数、XML 子元素数）或 `↔`，点击展开；光标进入折叠块即展开、↑↓ 跨过；编辑前后的折叠随位置保留。差异：闭合括号行仍显示（JS 折成一行 `{↔}`）；JSON 计数用于所有 JSON 模式编辑器（JS 仅请求体） |
| RQ-148 | CodeEditor 行号 | CodeEditor | 显示行号 | 已有 | editor.rs `code()` 手绘行号 |
| RQ-149 | CodeEditor Tab 缩进 / Shift+Tab 反缩进、Ctrl/Cmd+/ 注释（JSON） | CodeEditor `extraKeys` | 缩进与注释 | 已有 | B7b：codeedit/edit.rs：Tab 多行或整行选中时缩进，否则插入 2 空格；缩进/反缩进同 CodeMirror indentMore/indentLess（按列 ±2 重建为空格、Tab 按 2 列计；选区内空白行清空；从行首开始的选区保持从行首开始）；Ctrl/Cmd+/ 同 Bruno 的 toggleComment（不带 indent）：未全部注释时在行首加 `// `（GraphQL `# `），单独一行空行也加，全部已注释则去掉；XML 在首行行首加 `<!-- `、末行行尾加 ` -->`；纯文本无；补全列表打开时这些键归列表 |
| RQ-150 | CodeEditor 自动补全触发（Ctrl+Space / Alt+Space） | CodeEditor, keyMappings `triggerAutocomplete` | 手动弹出补全 | 部分 | B7：Ctrl+Space / Alt+Space 在 codeedit 编辑器弹出变量列表；紧跟单个 `{` 时补成 `{{name}}`（同 JS 强制 SINGLE_BRACE），在 `{{` 外选择时插入完整 `{{name}}`（Rust 补充）；B7b：WebSocket/gRPC 编辑器已接入；脚本编辑器在 bru/req/res 单词上弹 API 提示、无单词时列全局（RQ-124）；参数 Bulk Edit 对话框未接入（B7c） |
| RQ-151 | CodeEditor 状态栏："{size} · {mode} mode"，长行时 `enable full editor` / `disable full editor` | CodeEditor/StatusBar | 大文本性能模式 | 缺失 | — |
| RQ-152 | 编辑器视图状态持久化（折叠、光标、滚动按标签保存） | CodeEditor/state-persistence.js | 切换标签后恢复 | 部分 | egui 会话内按 id 保留 TextEdit 状态与折叠（B7b），不持久化到磁盘、切换后不恢复滚动 |
| RQ-153 | 右键菜单 `Set as variable`（编辑器选中文本时） | SetAsVariableMenu | 将选中值提取为变量 | 缺失 | — |
| RQ-154 | Set as variable 浮层：值摘要、作用域徽标、"Variable name" 输入、`Copy name`、名称错误、覆盖警告 "Replaces the existing …"、`Add to` 作用域列表（含新建环境）、`Secret` 勾选、`Cancel`、`Set Variable`/`Overwrite` | SetAsVariablePopover, VariableScopeList | 创建/覆盖变量并替换选区为 `{{name}}` | 缺失 | — |
| RQ-155 | Generate Code 弹窗（标题 "Generate Code"） | Sidebar/.../GenerateCodeItem/index.js | 生成请求代码片段 | 已有 | B11：标题 "Generate Code"，见 SH-133 |
| RQ-156 | Generate Code 语言下拉（httpsnippet 全部 target，`Shell-curl` 置顶）+ 库选项按钮（同语言多 client） | GenerateCodeItem/CodeViewToolbar, utils/codegenerator/targets.js | 选择语言/库，记住偏好 | 部分 | B11：语言与库列表同 getLanguages()（Shell-curl 置顶，共 37 项），全部 client 已实现；与 JS 的差异：apikey 放查询参数时 Rust 把它留在 URL 里（JS 的原文替换会把它丢掉），Ruby 只有 native（httpsnippet 3.0.10 是否有 faraday 无法核实），OAuth2 头固定写 `<access_token>`（不读已存 token），EdgeGrid 不在代码里签名 |
| RQ-157 | Generate Code `Interpolate Variables` 勾选 | GenerateCodeItem/CodeViewToolbar | 代码中展开变量值 | 已有 | B11：开启时用变量解析 URL、路径参数、请求头、查询参数、body 与认证字段（路径参数只替换启用且非空的，含 OData 形式 `Users(:id)`；URL 不以 http:// 或 https:// 开头时同 JS 补 http://）；关闭时 {{var}} 原样保留（URL 以变量开头且变量带 scheme 时不补 http://）；正文里的变量值按 JSON 转义（D12） |
| RQ-158 | Generate Code 代码视图 + `Copy to clipboard`；无效 URL 时 "Invalid URL: …" | GenerateCodeItem/CodeView | 查看/复制代码 | 已有 | B11：代码视图 + "Copy to clipboard"；开启插值时 URL 解析失败或仍含 {{…}} 显示 "Invalid URL: …" 与 "Please check the URL and try again"；URL 不成形时显示 "Error generating code snippet" |
| RQ-159 | Response Example 顶栏：名称/描述（"Enter example name"/"Enter example description"）、`Save`/`Cancel`、`Generate Code`、`Edit`、Try（"Open this example as a new request and send it"） | ResponseExample/ResponseExampleTopBar | 管理示例 | 缺失 | — |
| RQ-160 | Response Example 请求侧：URL 栏、"Query parameters"/"Path parameters"、Headers、Body（各模式）、描述 "Enter example description..."（编辑模式可改） | ResponseExample/ResponseExampleRequestPane/* | 示例请求内容 | 缺失 | — |
| RQ-161 | Response Example 响应侧：状态码选择 "Select status"、`Headers`、内容、`Try Result` | ResponseExample/ResponseExampleResponsePane/* | 示例响应内容 | 缺失 | — |
| RQ-162 | Create Example 弹窗（Name / Description） | ResponseExample/CreateExampleModal | 从响应保存为示例 | 缺失 | 触发入口在响应面板 |

## Notes

- egui 难点：CodeMirror 级编辑器能力（变量着色、`{{` 补全、悬停浮层、折叠、lint、搜索替换、多光标视图状态）需要自建基于 `LayoutJob` 的编辑器或引入 `egui_code_editor` 类组件；建议先做一个共享的 `VarTextEdit`（单行/多行，着色+补全+悬停），再复用到 URL、表格、Auth 字段（覆盖 RQ-046/047/048/143/144/153）。
- 表格拖拽排序、列宽拖动、可排序列头在 egui 需手写命中测试；可用 `egui_dnd` 但项目“不装新依赖”需先确认。
- Docs 富文本（TipTap/ProseMirror 级别）在 egui 几乎无法等价复刻；建议需求方决定：仅做 Markdown 源码编辑 + 预览（`egui_commonmark`），放弃 Rich Text 模式与表格菜单。
- Generate Code 依赖 httpsnippet 的几十种 target；需决定只实现常用子集（curl / fetch / axios / Python requests / Go / …）还是在 `bruno-script` 的 JS 运行时里直接跑 httpsnippet。
- Digest / NTLM / AWS SigV4 / WSSE / EdgeGrid 不仅是 UI，engine 与 `bruno-http` 也未实现（`engine.rs` 会报 "Unsupported authorization"）；NTLM 需要额外协议握手，工作量大。B8：已实现（见 RQ-093 ~ RQ-097），NTLM 连接复用与 AWS profile 的限制见各行。
- 语义差异需用户拍板：Rust Cancel 会真正中止（JS HTTP 的 cancel 在本 fork 为空函数）；Rust 关闭确认只有 Discard、无 Save；JS 右键 `Close` 会静默保存；Rust "Keep Authorization on same-origin redirects" 与 JS 跨源转发语义相反。
- Rust 独有、JS 没有的设计：上传文件需在本标签授权（`Revoke` / "Not authorized"）、OAuth2 需先 `Review OAuth 2.0 settings`、GraphQL 作为 body 模式（JS 为独立请求类型）、Method 菜单中的 "GraphQL"。复刻时是否保留需决定。
- 数据模型缺口：`bruno_files::Request` 无 `docs`、`tags`、`examples`、vars 的 `dataType`、custom method 以外的 settings（App），需先扩展 files crate 的读写。
- 不在请求侧使用：ReorderTable（当前无引用）、TagPicker（Runner 的 IncludeExcludeTags）、CodeSnippet（响应错误详情），已从本清单排除。
- JS 标签右键菜单没有 Rename（任务描述提到），重命名在侧边栏，见 RQ-020。
