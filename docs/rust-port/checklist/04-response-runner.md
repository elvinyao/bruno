# 04 · ResponsePane / RunnerResults / Devtools / Cookies / ResponseExample / Errors 对照清单

参照：`packages/bruno-app/src/components`（JS/React）。Rust 侧：`native/src`（egui）。
Rust 现状只取三个值：已有 / 部分 / 缺失。JS 路径相对于 `components/`，Rust 路径相对于 `native/src/`。

| ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注 |
|---|---|---|---|---|---|
| RS-001 | 响应面板 · Tab "Response" | ResponsePane/index.js | 显示响应体（QueryResult）；流式响应时改为消息列表 | 已有 | B3：tab 改名 "Response"；SSE 仍走 sse.rs 消息列表 |
| RS-002 | 响应面板 · Tab "Headers" + 数量上标 | ResponsePane/index.js | 显示响应头表；标签右上角显示头部数量 | 已有 | B3："Headers" 右上角显示头部数量 |
| RS-003 | 响应面板 · Tab "Timeline" | ResponsePane/index.js、Timeline/index.js | 显示本请求的主请求 / OAuth2 / 脚本 sendRequest 时间线 | 部分 | B6b：每个请求 tab 都有 Timeline tab：主请求 + OAuth2 条目，按时间倒序，Clear Timeline；失败/取消的发送也记入（REQUEST_CANCELLED）；每 tab 最多 100 条、正文合计 32 MiB（更早条目只留元数据）；无脚本 sendRequest 条目（脚本不能发请求，同 RS-087） |
| RS-004 | 响应面板 · Tab "Tests" + 计数上标 | TestResultsLabel/index.js | 无结果时显示 "Tests"；有失败显示失败数（红），否则显示总数（绿） | 已有 | B3："Tests" 上标：有失败显示失败数（红），否则总数（绿）；脚本错误另显示红色 "Failed" |
| RS-005 | 响应面板 · Tab 宽度不足时折叠 | ui/ResponsiveTabs | 窄宽度时右侧操作区折叠，tab 收进溢出菜单 | 部分 | B3：宽度不足 430px 时右侧操作收进 "More actions" 菜单；tab 本身不收进溢出菜单 |
| RS-006 | 响应面板 · 每个请求 tab 记住所选子 tab/格式/过滤器 | ResponsePane/index.js（redux tabs） | 切换请求 tab 时保留 responsePaneTab、responseFormat、responseViewTab、filter | 已有 | B3：新响应调用 `Viewer::on_reply`，保留子 tab/格式/预览/过滤器；Content-Type 变化或格式不在选项中时重新选择 |
| RS-007 | 状态徽标 StatusCode | StatusCode/index.js | 显示 "{code} {phrase}"，2xx 绿、3xx–5xx 红；流式时追加 " - STREAMING" | 已有 | B3："{code} {phrase}"，2xx 绿、3xx–5xx 红（按清单；JS 实际 3xx/4xx 无色）；SSE 头部追加 " - STREAMING" |
| RS-008 | 耗时徽标 ResponseTime | ResponseTime/index.js | 用 formatDuration 显示（ms/s 自适应） | 已有 | B3：formatDuration（<1s 为 ms，否则两位小数 s） |
| RS-009 | 大小徽标 ResponseSize | ResponseSize/index.js | formatSize 两位小数（B/KB/MB），悬停显示精确字节数 "nB" | 已有 | B3：formatSize 两位小数，悬停显示 "{n}B" |
| RS-010 | 流式计时 ResponseStopWatch | ResponseStopWatch/index.js | 流式进行中每 100ms 刷新 "{s.s}s" | 已有 | B3：sse.rs 头部 "{s.s}s" + 状态徽标 + formatSize + 事件数 |
| RS-011 | 空状态 Placeholder | Placeholder/index.js | 大号发送图标 + "Send Request" / "New Request" / "Edit Environments" 及快捷键（随键位偏好与 OS 变化） | 已有 | B9：快捷键文本按键位偏好与 OS 显示 |
| RS-012 | 发送中遮罩 Overlay · 计时 + 旋转图标 | Overlay/index.js | 显示 StopWatch 计时和旋转刷新图标 | 已有 | B3：发送中显示 StopWatch 计时 + spinner |
| RS-013 | 发送中遮罩 · "Cancel Request" 按钮 | Overlay/index.js | 取消进行中的请求 | 已有 | B3：发送中面板 "Cancel Request" 按钮（请求栏 Cancel 保留）；请求已结束时按下不再重新发送 |
| RS-014 | StopWatch 组件 | StopWatch/index.js | 前 250ms 显示 "Loading..."，之后每 100ms 显示 "{s.s}s" | 已有 | B3：`stopwatch`：<250ms "Loading..."，之后每 100ms "{s.s}s" |
| RS-015 | 跳过请求视图 SkippedRequest | SkippedRequest/index.js | 被跳过的请求显示禁用图标和 "Request skipped" | 部分 | B21 第 2 部分：pre-request 脚本调用 bru.runner.skipRequest() 时 Runner 不发送该请求，标为 Skipped，状态 "skipped - request skipped via pre-request script"，点击后显示 SkippedRequest（禁用图标 + "Request skipped"），pre-request 测试行照常列出；同一脚本也调用 stopExecution 时以跳过为准（同 JS）；单独发送时无效果；未做：bru.runner.setNextRequest（调用会报脚本错误），被跳过的项没有时间线（JS 有）；见 D40① |
| RS-016 | 请求错误显示 | QueryResult/index.js | 红色显示错误，去掉 "Error invoking remote method 'send-http-request':" 前缀；有脚本错误时隐藏 | 已有 | B3：`request_error` 去掉 IPC 前缀，红字可选中 |
| RS-017 | 自签名证书提示 | QueryResult/index.js | 错误含 self signed certificate 时提示 "You can disable SSL verification in the Preferences…" | 部分 | B15：错误含 "self signed certificate" 时显示 "You can disable SSL verification in the Preferences. / To open the Preferences, click on the gear icon in the bottom left corner."（B9 已有该偏好，左下角齿轮）；rustls 把自签名证书报为 UnknownIssuer，也显示此提示（JS 对 unable to get local issuer 不显示）R3 复核：rustls 的 UnknownIssuer（含 unable to get local issuer）也显示此提示，JS 不显示 |
| RS-018 | 格式下拉按钮 QueryResultTypeSelector | QueryResultTypeSelector/index.jsx | 右上角显示格式图标 + 名称 + 下拉箭头；不在编辑/预览 tab 时第一次点击只切回编辑器 | 部分 | B3：格式按钮（图标 + 名称 + ▾）弹出菜单；只在 Response tab 显示，故无"先切回编辑器"逻辑。R3 复核：只在 Response tab 显示（JS 在其他 tab 也显示，选择后切回 Response） |
| RS-019 | 格式选项 "JSON" | QueryResult/index.js | 美化 JSON，使用 JSON 高亮 | 已有 | B3：保序美化 + 按 token 的 JSON 高亮 |
| RS-020 | 格式选项 "HTML" | QueryResult/index.js | 按 HTML/XML 模式显示 | 已有 | B3：HTML 格式化（自闭合 " />"）+ 标签/属性高亮 |
| RS-021 | 格式选项 "XML" | QueryResult/index.js | 格式化 XML 并高亮 | 已有 | B3：XML 格式化（4 空格）+ 高亮；不合法时原样显示 |
| RS-022 | 格式选项 "JavaScript" | QueryResult/index.js | 按 JS 模式高亮 | 部分 | B3：JS 高亮；未像 JS 用 prettier 美化（无依赖） |
| RS-023 | 格式选项 "Raw" | QueryResult/index.js | 原样纯文本 | 已有 | B3：Raw 原样显示（JSON 也可切回原文） |
| RS-024 | 格式选项 "Hex" | QueryResult/index.js | 以十六进制 dump 显示 | 已有 | B3：formatHexView 一致 |
| RS-025 | 格式选项 "Base64" | QueryResult/index.js | 以 Base64 显示原始字节 | 已有 | B3：Base64 显示原始字节 |
| RS-026 | 二进制类型限制格式选项 | QueryResult/index.js `useResponsePreviewFormatOptions` | image/video/audio/pdf/zip（SVG 除外）只提供 Raw/Hex/Base64 | 已有 | B3：魔数优先，image/video/audio/pdf/zip（SVG 除外）只给 Raw/Hex/Base64 |
| RS-027 | 默认格式自动识别 | utils/response `getDefaultResponseFormat` | 按 Content-Type 与魔数选择初始格式和编辑/预览 tab；Content-Type 变化时重新选择 | 已有 | B3：getContentType + getDefaultResponseFormat + 魔数检测；空/未知二进制为 Raw |
| RS-028 | "Preview" 开关（格式下拉头部） | QueryResultTypeSelector/index.jsx | ToggleSwitch，提示 "Turn on Preview Mode" / "Turn off Preview Mode"；在编辑器和预览之间切换 | 已有 | B3：菜单头部 "Preview" 开关，提示 "Turn on/off Preview Mode" |
| RS-029 | 预览模式时的眼睛图标前缀 | QueryResultTypeSelector/index.jsx | 预览时按钮前缀改为眼睛图标 | 已有 | B3：预览时按钮前缀为眼睛图标 |
| RS-030 | 预览 · HTML/JS 网页渲染 | QueryResultPreview/HtmlPreview.js | webview 渲染，注入 `<base href>` 为请求 URL；拖动分隔条时禁用指针 | 部分 | B3：决定 D3：显示 "Open in browser"，写入带 `<base href>` 的临时 HTML 用系统浏览器打开；临时文件放在本次会话的私有目录（0700/0600），清除响应、请求失败或退出时删除 |
| RS-031 | 预览 · JSON 树 | QueryResultPreview/JsonPreview.js | ReactJson 默认折叠到第 1 层，显示对象大小，每个节点可复制，点 http URL 值会打开新请求 | 部分 | B3：自绘可折叠 JSON 树（根展开、其余折叠、显示大小、悬停复制，虚拟滚动；大文本后台解析）；URL 值不建新请求 |
| RS-032 | 预览 · JSON 解析失败横幅 | QueryResultPreview/JsonPreview.js | ErrorBanner "Cannot preview as JSON" + 原因 | 已有 | B3："Cannot preview as JSON" 横幅 + 原因 |
| RS-033 | 预览 · XML 树 | QueryResultPreview/XmlPreview | 结构化 XML 预览，链接可点 | 已有 | B3：xmlToObject 同构树（_attr/_text/数组，CDATA 丢弃同 JS，空根显示解析失败），解析失败横幅 "Cannot preview as XML"；嵌套超过 256 层按解析失败处理；大文本后台解析 |
| RS-034 | 预览 · 文本（链接化） | QueryResultPreview/TextPreview.js | 等宽换行文本，http(s) URL 下划线可点，大文本分块渲染 | 部分 | B3：文本预览按宽度折成等高行、虚拟滚动（只排版可见行，大文本后台准备），http(s) 链接一次扫描、下划线可点（保留成对的右括号）；按字符折行，不按单词。R3 复核：按字符折行，不按单词 |
| RS-035 | 预览 · 图片 | QueryResultPreview/index.js | 按 data URL 显示图片 | 部分 | B3：无图片解码 crate，显示 "No Preview Available" + "Open in default app" |
| RS-036 | 预览 · PDF | QueryResultPreview/index.js | react-pdf 逐页渲染 | 部分 | B3：决定 D3：显示 mime + "Open in default app"（临时文件，不经 shell；同 RS-030 的会话目录与删除） |
| RS-037 | 预览 · 音频 | QueryResultPreview/index.js | `<audio controls>` 播放器 | 部分 | B3：决定 D3：同 RS-036 |
| RS-038 | 预览 · 视频 | QueryResultPreview/VideoPreview.js | ReactPlayer 播放（静音、带控件），加载中显示 "Loading video..." | 部分 | B3：决定 D3：同 RS-036 |
| RS-039 | 预览 · 无可用预览 | QueryResultPreview/index.js | "No Preview Available" / "Sorry, no preview is available for this content type." | 已有 | B3："No Preview Available" / "Sorry, no preview is available for this content type." |
| RS-040 | 响应中链接点击 | QueryResultPreview/index.js `resolveLinkClickHandler` | 点编辑器或预览里的 URL，按同类型（HTTP/GraphQL）新建请求 | 部分 | B3：预览中的链接用系统浏览器打开，不新建请求；编辑器视图中不可点 |
| RS-041 | 只读代码编辑器（高亮/行号/折叠） | CodeEditor（readOnly） | CodeMirror 按模式高亮、显示行号、代码折叠，字体与字号读偏好 | 部分 | B9：token 颜色随主题（B3 已有行号、token 高亮、虚拟滚动）；无代码折叠；响应体行高固定，不随代码字体/字号变化 |
| RS-042 | 响应体内搜索 | CodeEditor + CodeMirrorSearch | Ctrl/Cmd+F 打开搜索框，高亮匹配，上一个/下一个 | 部分 | response.rs 常驻 "Find in response" 输入框、"<"/">" 按钮、"{i}/{n}"、"No match"，Enter 跳到下一个，后台线程搜索 |
| RS-043 | 响应编辑器内 Ctrl/Cmd+Enter 重发 | QueryResultPreview/index.js `onRun` | 焦点在响应编辑器时重新发送请求 | 已有 | B3：全局 Ctrl/Cmd+Enter 重发（不限焦点） |
| RS-044 | 响应编辑器内 Ctrl/Cmd+S 保存请求 | QueryResultPreview/index.js `onSave` | 焦点在响应编辑器时保存请求 | 部分 | 有全局 Ctrl/Cmd+S（仅在 dirty 时） |
| RS-045 | 响应体滚动位置记忆 | QueryResultPreview/index.js `usePersistedState` | 每个请求记住响应体滚动位置 | 已有 | B3：每个请求 tab 独立滚动状态（按格式分别记忆） |
| RS-046 | 响应过滤器开关图标 | QueryResult/QueryResultFilter | 右下角漏斗图标，展开后变成 X；悬停提示 "Filter with JSONPath"；仅 JSON + 编辑器模式可见 | 已有 | B3：漏斗图标 "Filter with JSONPath"，展开后为 X "Close filter"；JSON 编辑器模式可见 |
| RS-047 | 响应过滤器输入框 | QueryResult/QueryResultFilter | 占位符 "$.store.books..author"，实时按 JSONPath 过滤（formatResponse 的 filter）；关闭时清空。代码里有 XPath（"/store/books//author"）分支，但只在 JSON 模式启用，实际走不到 | 已有 | B3：实时 JSONPath（自写子集：. [] * .. 切片 并集 ?() 过滤 .length），无匹配为 []，非法路径显示全文；关闭时清空；XPath 分支未做（JS 也走不到）；同一时间只跑一个后台过滤，解析结果按响应缓存；负索引不匹配、[0:0] 为全部、数字与键序按 JSON.stringify，同 jsonpath-plus |
| RS-048 | 大响应警告面板 | LargeResponseWarning/index.js | 超过偏好 maxPreviewSizeMB 时显示 "Large Response Warning"、当前大小和 "Preferences" 链接 | 已有 | B9：上限取 Preferences > General > Max Preview Size，附 "You can configure this limit in Preferences." 链接 |
| RS-049 | 大响应 · "View" 按钮 | LargeResponseWarning/index.js | 强制显示内容；只能下载时禁用 | 已有 | B3："View" 强制显示 |
| RS-050 | 大响应 · "Download" 按钮 | LargeResponseWarning/index.js | 另存为文件，提示 "Response downloaded to file" | 已有 | B3："Download" 另存为，toast "Response downloaded to file" |
| RS-051 | 大响应 · "Copy" 按钮 | LargeResponseWarning/index.js | 复制响应，提示 "Response copied to clipboard" | 已有 | B3："Copy"，大文本在后台生成后再复制，toast "Response copied to clipboard" |
| RS-052 | 大响应 · "Preferences" 链接 | LargeResponseWarning/index.js | 打开偏好设置 General tab | 已有 | B9："Preferences" 链接打开偏好设置 General |
| RS-053 | 只能下载模式（body 被保留在磁盘） | LargeResponseWarning/index.js `isDownloadOnly` | isBodyHeldBack 或超过硬上限时禁用 View/Copy，只能下载 | 部分 | Rust 截断到 16 MiB 并在日志写 "Response truncated at 16 MiB. Scripts and tests skipped." |
| RS-054 | "More actions" 三点菜单 | ResponsePaneActions/index.js | 窄宽度时把操作收进菜单："Copy response"、"Save response"、"Download response"、"Clear response"、"Change layout"（带快捷键）；GraphQL 无 "Save response" | 已有 | B3：窄宽度 "More actions" 菜单：Copy response、Save response（B16，仅已保存的 HTTP 请求，≥5MB 时禁用）、Download response、Clear response、Change layout（Cmd/Ctrl+J）；GraphQL 无 "Save response" |
| RS-055 | 复制响应按钮 | ResponseCopy/index.js | 提示 "Copy response to clipboard"；按当前格式/预览复制；图标 2 秒变勾；toast "Response copied to clipboard" / "Failed to copy response"；无数据时禁用 | 已有 | B3：提示 "Copy response to clipboard"，按格式/预览复制，图标 2 秒变勾，toast；大文本后台生成（期间显示转圈）；无数据禁用 |
| RS-056 | 存为示例按钮（书签） | ResponseBookmark/index.js | 提示 "Save current response as example"；≥5MB 或流式时禁用并给出原因；打开 "Save Response as Example" 弹窗；仅 HTTP 请求 | 已有 | B16：书签按钮位于复制与下载之间，提示 "Save current response as example"，≥5MB 时禁用并提示 "Response size exceeds 5MB limit. Cannot save as example."；无有效响应时 toast "No valid response to save as example"；仅 HTTP；只给已保存的请求（示例写在请求文件里，D28）；流式（SSE）响应走流视图，不显示书签 |
| RS-057 | 下载响应按钮 | ResponseDownload/index.js | 提示 "Save response to file"，系统另存为对话框，toast "Response downloaded to file"；无数据或流式时禁用 | 已有 | B3：提示 "Save response to file"，rfd 另存为，默认名按 content-disposition（filename*= 优先、带引号的名字、只取文件名部分）/URL/扩展名，toast；无数据禁用 |
| RS-058 | 清除响应按钮 | ResponseClear/index.js | 提示 "Clear response"，清空当前响应 | 已有 | B3："Clear response" 清空当前响应及预览缓存、临时文件 |
| RS-059 | 布局切换按钮 | ResponseLayoutToggle/index.js | 提示 "Switch to vertical layout" / "Switch to horizontal layout"，切换响应面板方向并存入偏好 | 已有 | B3：响应面板上布局按钮，提示 "Switch to vertical/horizontal layout"；标题栏按钮保留 |
| RS-060 | 快捷键 Cmd/Ctrl+J 切换布局 | providers/Hotkeys/keyMappings.js `changeLayout` | 切换响应面板方向 | 已有 | B3：Cmd/Ctrl+J 切换布局 |
| RS-061 | "Clear Timeline" 链接 | ClearTimeline/index.js | 在 Timeline tab 时替代操作按钮，清空本请求时间线和已存条目 | 已有 | B6：timeline.rs，仅主面板 Timeline tab 上替代操作按钮，清空本标签页条目；Rust 不持久化条目，无"已存条目"可清 |
| RS-062 | 响应文本右键 "设为变量" | ResponsePane/index.js `setAsVariable.openFromDomSelection` | 选中文本后右键，把选中内容设为变量 | 部分 | B21 第 2 部分：响应编辑器视图（文本格式）可拖选、双击选词、三击选行、Ctrl/Cmd+C 复制，选区上右键出现 "Set as variable"，浮层与编辑器中的相同（RQ-154），只写变量、不改响应；大响应只绘制可见行；差异：预览树、Headers、Timeline、Tests 中的文字不提供，Runner 结果不提供（D40②） |
| RS-063 | Headers 表格 "Name"/"Value" 表头 | ResponseHeaders/index.js | 两列表格，带表头 | 已有 | B3："Name"/"Value" 表头 |
| RS-064 | Headers 滚动位置记忆 | ResponseHeaders/index.js | 每个请求记住滚动位置 | 已有 | B3：每个请求 tab 独立滚动状态 |
| RS-065 | Tests · 空状态 | TestResults/index.js | "No tests found" | 已有 | B3："No tests found"；console 输出放在可折叠 "Console (n)" 组 |
| RS-066 | Tests · "Pre-Request Tests" 分组 | TestResults/index.js | 标题 "{title} ({n}), Passed: x, Failed: y"，可折叠 | 已有 | B3：结构化结果，"{title} ({n}), Passed: x, Failed: y"，可折叠 |
| RS-067 | Tests · "Post-Response Tests" 分组 | TestResults/index.js | 同上 | 已有 | B3：同 RS-066 |
| RS-068 | Tests · "Tests" 分组 | TestResults/index.js | 同上 | 已有 | B3：同 RS-066 |
| RS-069 | Tests · "Assertions" 分组 | TestResults/index.js | 每项显示 "lhs: rhs" | 已有 | B3：断言名改为 "lhs: rhs" |
| RS-070 | Tests · 单条结果行 | TestResults/index.js | 通过/失败图标 + 描述，失败时下方红字显示错误 | 已有 | B3：通过/失败图标 + 描述，失败时下方红字错误 |
| RS-071 | Tests · 分组折叠箭头与自动展开 | TestResults/index.js | 有结果的分组默认展开，点击切换；滚动位置记忆 | 已有 | B3：有结果的分组默认展开，点击切换；滚动按 tab 记忆 |
| RS-072 | 错误卡片 ResponseErrorsCard | ResponseErrorsCard/index.js | Response tab 顶部显示脚本/请求错误；1 条显示其标题，多条显示 "{n} errors" | 已有 | B6：alerts.rs，Response tab 顶部；与 JS 一样只列脚本错误（Pre-Request/Post-Response/Test Script Error），单条显示标题，多条 "{n} errors"；有脚本错误时隐藏红色请求错误文本 |
| RS-073 | 错误卡片 · "Copy error" | CopyErrorButton/index.js | 复制错误文本，图标 1.5 秒变勾 | 已有 | B6：Copy error，勾号 1.5 秒 |
| RS-074 | 错误卡片 · "Expand all" / "Collapse all" | ResponseErrorsCard/index.js | 多条错误时全部展开/折叠 | 已有 | B6：多条时 Expand all / Collapse all |
| RS-075 | 错误卡片 · "Expand to full pane" / "Restore height" | ResponseErrorsCard/index.js | 卡片占满响应面板 / 恢复高度 | 已有 | B6：Expand to full pane / Restore height，满屏时隐藏响应内容 |
| RS-076 | 错误卡片 · "Close" | ResponseErrorsCard/index.js | 关闭卡片，之后出现错误图标 | 已有 | B6：Close；关闭状态按每次发送重置，之后显示错误图标 |
| RS-077 | 错误卡片 · 可折叠错误行 | CollapsibleError/index.js | 箭头 + 标签 + 折叠时的单行预览 | 已有 | B6：箭头 + 标签 + 折叠时首行预览 + 复制 |
| RS-078 | 错误详情 · 来源文件跳转 | ErrorDetails/index.js | 显示来源标签与 "文件:行"，提示 "Open {location}"，点击跳到对应脚本 tab | 部分 | B21 第 2 部分：请求自身脚本抛错时错误卡片显示来源 "Request" 与 "文件:行"（相对集合、/ 分隔），点击跳到对应脚本标签（提示 "Open {location}"）；集合、文件夹脚本没有位置，gRPC 与 Runner 中不可点击（D40③） |
| RS-079 | 错误详情 · 代码片段 | ErrorDetails/index.js + CodeSnippet | 高亮出错行附近代码 | 部分 | B21 第 2 部分：出错行前后各 3 行代码片段，行号按脚本编辑器计，出错行以 "> " 标出并红色；只限请求自身脚本（D40③） |
| RS-080 | 错误详情 · "Show/Hide {stack trace}" | ErrorDetails/index.js | 展开或收起堆栈/详情 | 部分 | B21 第 2 部分："Show stack trace" / "Hide stack trace" 展开 QuickJS 堆栈；帧里的位置为 "文件:脚本内行:列"（JS 换算为文件行号）；"Copy error" 复制 File / 类型: 消息 / Stack trace 三段（同 clipboardText）（D40③） |
| RS-081 | 错误图标 ResponseErrorsIcon | ResponseErrorsIcon/index.js | 卡片关闭后在右上角显示警告图标 + 数量，提示 "Show error(s)"，点击重新打开卡片 | 已有 | B6：警告图标 + 红色数量，提示 "Show error(s)"，标签 "Show {n} errors"；不在 Response tab 时卡片视为关闭，点击切回 Response 并重开 |
| RS-082 | 未解析变量提示条 | UnresolvedVariablesInfo/index.js | "This request uses variables that could not be resolved: a, b." | 部分 | B6/B6b：按 Bruno 插值顺序收集 URL（路径参数在编码前）/参数/头/GraphQL 查询与变量/正文/认证（含 OAuth1 字段）中无法解析的变量名，以及脚本 bru.getVar/getEnvVar/getProcessEnv 等读取不到的名字，去重；按 /{{([^}]+)}}/ 识别，{{}} 不算；名字合计 ≤40 字符时内联显示；Clear response 清除提示；不含 OAuth2 配置字段；{{$random…}} 动态变量未实现（会列出）；B7：已知动态变量 {{$…}} 不再列为未解析，未知 $名称仍列出。R3 复核：不检查 OAuth2 配置字段中的变量 |
| RS-083 | 未解析变量 · "{n} variables" 弹层 | UnresolvedVariablesInfo/index.js | 名字过长时折叠为计数按钮，悬停弹出 "Unresolved variables" 列表 | 已有 | B6：超长时显示 "{n} variables"，悬停弹出 "Unresolved variables" 列表 |
| RS-084 | 未解析变量 · 复制名称 | UnresolvedVariablesInfo/index.js | 复制按钮，提示 "Copy variable names" → "Copied" | 已有 | B6：Copy variable names → Copied |
| RS-085 | 未解析变量 · 关闭 | UnresolvedVariablesInfo/index.js | X 按钮，关闭提示条 | 已有 | B6：X "Dismiss unresolved variables info"，下次发送重新出现 |
| RS-086 | HTTP 流式响应消息列表 | WsResponsePane/WSMessagesList（order=-1） | SSE/流式响应以消息列表显示，可展开 | 部分 | sse.rs：实时列表（序号 + id/event/data）、"SSE • Live/Stopped"、"Copy events"、最多 2048 条 |
| RS-087 | Timeline · 过滤芯片 | Timeline/index.js、entryMeta.js | "All"、"Request"、"Pre-Request"、"Post-Response"、"OAuth" 带计数，只有存在非主请求条目时显示 | 部分 | B6：All/Request/Pre-Request/Post-Response/OAuth 带计数，仅有非主请求条目时显示，计数为 0 的芯片隐藏；Rust 脚本不能 bru.sendRequest/runRequest，Pre-Request/Post-Response 不会出现 |
| RS-088 | Timeline · 条目行 | TimelineItem/index.js | 箭头、状态码、方法、URL、徽章（request/sendRequest/runRequest/oauth2.0）、相对时间；点击或 Enter/Space 展开；展开状态记忆 | 部分 | B6：箭头、彩色状态码、方法、URL、徽章、相对时间（Intl numeric:auto 规则，每秒刷新），点击/Enter/Space 展开，展开状态按标签页保留；悬停时间为 UTC ISO（JS 为本地 toLocaleString）；sendRequest/runRequest 徽章不会出现；每标签页保留最近 100 条。R3 复核：悬停时间为 UTC ISO（JS 为本地 toLocaleString）；不出现 sendRequest/runRequest 徽章 |
| RS-089 | Timeline · 详情头部与来源链接 | TimelineItem/index.js | 方法 + URL；脚本条目显示源文件 "Open {file}" ↗，跳到集合/文件夹/请求的脚本或测试 tab | 部分 | B6：方法 + URL 头部已有；无脚本请求条目，故无 "Open {file}" 来源链接 |
| RS-090 | Timeline · 详情 tab "Request"/"Response"/"Network" | TimelineItem/index.js | 切换详情内容；有网络日志时才出现 "Network" | 已有 | B6：Request/Response/Network，有日志时才出现 Network（OAuth 条目无网络日志） |
| RS-091 | Timeline · "Headers (n)" 折叠块 | Timeline/TimelineItem/Common/Headers | 请求/响应头表格，空时显示 "No Headers" | 已有 | B6：Headers (n) 折叠块，空时 "No Headers" |
| RS-092 | Timeline · "Body" 折叠块 | Timeline/TimelineItem/Common/Body | 内嵌 QueryResponse（响应侧带格式选择器），空时显示 "No Body" | 已有 | B6：Body 折叠块，响应侧带格式选择器，最多 384px 高；条目最多保留 2 MiB 正文，超出注明 "Showing the first …"；空时 "No Body" |
| RS-093 | Timeline · 响应元信息 | Timeline/TimelineItem/Response | 带颜色的状态码 + 状态文本、"{n}ms"、大小 | 已有 | B6：彩色状态码 + 状态文本、"{n}ms"、大小 |
| RS-094 | Timeline · 网络日志 | Timeline/TimelineItem/Network | request/response/tls/info/timing/error 分色日志，带分隔线 | 部分 | B6：bruno_http 记录每跳 Preparing/Current time/请求行/请求体/Proxy mode（不含凭据）/请求头（含默认 accept 与 Cookie）/响应行与头/耗时/重定向（相对地址解析、改 GET、D9 跨源剥离的头名）/错误；reqwest 不暴露 DNS/TCP/TLS 阶段与证书，无 tls 行；Host/Content-Length/Accept-Encoding 等由 hyper 自动加的头不列出；B6b：代理关闭时写 "Proxy mode: off (Collection-level / App-level proxy is disabled)"，URL 在 bypass 列表时与 JS 一样仍写 "Proxy mode: on | …"；请求体日志行最多 64 KiB 并注明总字节数 |
| RS-095 | WS 响应 tab "Messages"/"Headers"/"Timeline" | WsResponsePane/index.js | WebSocket 消息、握手响应头、时间线 | 已有 | P0 复核：WS 响应 `Messages` / `Headers`（握手响应头，No headers received）/ `Timeline` 页签，同 PR-191~193 |
| RS-096 | WS 消息行 | WSMessagesList/index.js | 类型图标、内容、ISO 时间戳、展开箭头；新消息高亮 2.5 秒 | 已有 | P0：类型图标（↙ 收、↗ 发、ⓘ、!）、内容、ISO 时间戳、展开箭头，新消息高亮 2.5 秒（messages.rs NEW_FOR），点击行内展开；同 PR-194~198 |
| RS-097 | WS 消息展开 · "hexdump"/数据类型切换 | WSMessagesList/index.js | 在 hexdump 与 JSON/text 视图间切换 | 部分 | 与 PR-197 重复：B13 已做 hexdump 与 json / raw 切换，差异见 PR-197 |
| RS-098 | WS/gRPC · 清除响应、布局切换、Clear Timeline | WsResponsePane、GrpcResponsePane | 右上角 ResponseClear、ResponseLayoutToggle、ClearTimeline | 部分 | WS 事件区有 "Clear"；gRPC 无清除 |
| RS-099 | gRPC 响应 tab "Response"/"Metadata"/"Trailers"/"Timeline"/"Tests" | GrpcResponsePane/index.js | 分 tab 显示消息、元数据、Trailers、时间线、测试 | 已有 | P0 复核：gRPC 响应 `Response` / `Metadata` / `Trailers` / `Tests` / `Timeline` 页签（grpc/response.rs），测试分组见 PR-147；Rust 另有 Copy（PR-152） |
| RS-100 | gRPC 消息列表 "Latest" 徽章 / 错误横幅关闭 | GrpcQueryResult、GrpcError | 消息可展开，最新一条带 "Latest"；错误横幅可关闭 | 部分 | 状态行红/绿显示；无徽章与关闭 |
| RS-101 | gRPC 状态码徽标 | GrpcStatusCode/index.js | 显示 gRPC 码 + 短语 | 已有 | P0 复核：`0 OK`、`3 Invalid Argument` 等（grpcStatusCodePhraseMap），PENDING/STREAMING 着色，同 PR-148 |
| RS-102 | 运行器入口 / 页面形态 | RequestTabPanel → RunnerResults/index.jsx | 运行器作为集合的一个 tab 页打开 | 已有 | B6：Page::Runner 集合 tab "Runner"（可关闭，Cmd+W）；集合 "Run"/工具栏图标打开；文件夹 "Run" 打开 RS-142 弹窗；runner/page.rs |
| RS-103 | 运行器 · 标题与请求统计 | RunnerResults/index.jsx | "Runner" + "You have {n} request(s) in this collection."；加载中显示 "(Loading...)" 和 "Requests in this collection are still loading." | 已有 | B6：Run 图标 + "Runner"，"You have {n} request(s) in this collection."；扫描中显示 "(Loading...)" 与红字提示 |
| RS-104 | 运行器 · "Delay between requests (ms)" | RunnerResults/index.jsx | "Timings" 段，数字输入，占位符 "e.g. 5"；会保存到运行配置 | 已有 | B6："Timings" + "Delay between requests (ms)"，占位 "e.g. 5"；按集合保存在会话内存（同 JS redux） |
| RS-105 | 运行器 · "Filters" 段 Include/Exclude Tags | IncludeExcludeTags/index.jsx、RunnerTags | 两列 "Include Tags" / "Exclude Tags"，按标签过滤请求 | 已有 | B6："Filters" 两列 "Include Tags"/"Exclude Tags"（runner/tagpicker.rs）；与文件夹弹窗共用集合的 runnerTags |
| RS-106 | TagPicker 输入与建议 | TagPicker/index.jsx | 占位符 "e.g. Production ready" / "e.g. Work in progress"；下拉建议可用上下键选择，Enter 添加 | 已有 | B6：占位符同 JS；建议来自集合全部标签（排除已在两列中的），上下键高亮，Enter 添加高亮项或输入，Esc 关闭，点击建议添加 |
| RS-107 | TagPicker 校验信息 | IncludeExcludeTags/index.jsx | "Tag does not exist"、"Tag is already in the include list"、"Tag is already in the exclude list" | 已有 | B6：先 TagPicker 字符/重复检查，再 "Tag does not exist"/"…include list"/"…exclude list"；列表保持排序 |
| RS-108 | TagPicker 标签芯片删除 | TagPicker/index.jsx | 标签图标 + 名称 + X（"Remove {tag}"） | 已有 | B6：标签图标（绘制）+ 名称 + X，悬停 "Remove {tag}" |
| RS-109 | 运行器 · "Run {n} Request(s)" 按钮 | RunnerResults/index.jsx | 按选中项、延迟和标签运行；未选中或加载中时禁用 | 已有 | B6："Run {n} Request(s)"，按配置顺序、延迟、标签运行；0 个或加载中禁用 |
| RS-110 | 运行器 · 运行前 "Reset" | RunnerResults/index.jsx | 重置运行器状态和延迟 | 已有 | B6："Reset" 清空结果、标签、选中/顺序和延迟，配置回到未设置（同 resetCollectionRunner 的 runnerConfiguration = null）；结果过滤保持不变 |
| RS-111 | 运行配置 · "{x} of {y} selected" | RunConfigurationPanel/index.jsx | 显示已选/可选数量 | 已有 | B6："{x} of {y} selected"，y 为未被禁用的请求数 |
| RS-112 | 运行配置 · "Select All" / "Deselect All" | RunConfigurationPanel/index.jsx | 全选或全不选可运行的请求 | 已有 | B6："Select All"/"Deselect All"（全选时显示后者，并清除标签待恢复记录） |
| RS-113 | 运行配置 · "Reset"（"Reset selection and order"） | RunConfigurationPanel/index.jsx | 恢复默认顺序，并选中所有可运行请求 | 已有 | B6："Reset"，悬停 "Reset selection and order"：树顺序 + 全选可运行项 |
| RS-114 | 运行配置 · 拖拽排序 | RunConfigurationPanel/index.jsx | 拖动手柄调整运行顺序，上/下插入线；顺序会保存 | 已有 | B6：整行拖动（禁用项不可拖），上/下 2px 插入线，落点算法同 JS；顺序保存且选中项跟随顺序 |
| RS-115 | 运行配置 · 请求勾选框 | RunConfigurationPanel/index.jsx | 点击勾选；首次打开默认全选可运行项 | 已有 | B6：自绘勾选框，点击勾选；配置未被改动（勾选、拖动、全选、重置或运行）前，每次扫描都按树顺序全选可运行项（同 JS runnerConfiguration 为 null 时） |
| RS-116 | 运行配置 · 方法徽章 | RunConfigurationPanel/index.jsx | GET/POST…（长方法名截断为 3 字），GQL/WS/GRPC 着色 | 已有 | B6：GET/POST… 方法色，>5 字截为 3 字；GQL/WS/GRPC 各自着色 |
| RS-117 | 运行配置 · 名称 + 文件夹路径 | RunConfigurationPanel/index.jsx | 请求名，右侧灰色显示所在文件夹 | 已有 | B6：请求名 + 右侧灰色文件夹路径（/ 分隔），超宽裁剪 |
| RS-118 | 运行配置 · 不可运行项置灰 | RunConfigurationPanel/index.jsx | WS/gRPC 及被标签排除的请求禁用 | 已有 | B6：WS/gRPC 与被标签过滤的请求 40% 透明且不可选；标签变化时自动取消/恢复勾选（pendingReselect 同 JS） |
| RS-119 | 运行配置 · 加载/空状态 | RunConfigurationPanel/index.jsx | "Loading requests..." / "No requests found in this collection" | 已有 | B6："Loading requests..."（扫描中且无请求）/ "No requests found in this collection" |
| RS-120 | 运行配置持久化 | RunnerResults/index.jsx `updateRunnerConfiguration` | 按集合保存选中项、顺序和延迟，"Run Again" 复用 | 已有 | B6：JS 只存于 redux（不落盘），Rust 同样按集合保存在会话内存；B14：每个已打开集合各有 Runner，切换集合不取消运行；移除的集合的 Runner 放入 App.runners（最近 3 个保留结果，更早的只保留配置），重新打开后恢复；"Run Again" 复用；重新打开 Runner 页保留选择（D11） |
| RS-121 | 结果 · "Filter by:" 按钮组 | RunnerFilter/index.jsx | "All"/"Passed"/"Failed"/"Skipped" 带计数，同时过滤条目和条目内的测试行 | 已有 | B6："Filter by:" 分段按钮 All/Passed/Failed/Skipped + 计数；同时过滤条目与条目内测试行（Passed 只显示通过行，Failed 只显示失败行）；post-response/tests 脚本抛错的请求计入 Failed；等待中的请求不计入 Passed（D11） |
| RS-122 | 结果 · 窄宽度过滤下拉 | RunnerFilter/index.jsx | 折叠为下拉（勾选标记 + 计数） | 已有 | B6：工具栏宽度 < 560px 时改为下拉（勾选标记 + 计数） |
| RS-123 | 结果 · "Cancel Execution" | RunnerResults/index.jsx | 运行中显示红色停止按钮，取消执行 | 已有 | B6：运行中红色 "Cancel Execution"（停止方块图标）；立即中止任务，进行中请求记为 error "canceled"，等待延迟的记为 skipped "Runner execution cancelled"；取消后不再接收任务的消息 |
| RS-124 | 结果 · "Run Again" | RunnerResults/index.jsx | 结束后按保存的配置重跑 | 已有 | B6："Run Again" 按上次运行的范围、延迟和（Runner tab 运行时）当前配置重跑，标签用当前值；JS 总是递归运行并用 Runner 页的延迟（D11） |
| RS-125 | 结果 · 运行后 "Reset" | RunnerResults/index.jsx | 清空结果，回到配置页 | 已有 | B6：运行结束后 "Reset"，回到配置页并重置标签/配置/延迟；结果过滤保持不变（同 JS activeFilter） |
| RS-126 | 结果 · 标签摘要 "Tags:" | RunnerResults/index.jsx | 显示本次 include（绿）/ exclude（灰）标签 | 已有 | B6："Tags:" + include（绿）/ exclude（灰） |
| RS-127 | 结果 · 运行状态错误文本 | RunnerResults/index.jsx `runnerInfo.statusText` | 运行级错误红字显示 | 已有 | B21 第 2 部分：任一脚本（pre-request、post-response、tests，post-response 抛错前调用的也算）调用 bru.runner.stopExecution() 后，本请求结束即停止运行，结果上方红字 "collection run was terminated!"；pre-request 抛错时不停止（同 JS）；见 D40① |
| RS-128 | 结果 · 条目行图标与名称 | RunnerResults/index.jsx | 通过/失败/跳过图标，名称着色，运行中显示旋转图标 | 已有 | B6：自绘圆形勾/叉/斜线图标，失败红字、跳过灰字，等待/运行中名称后显示 spinner |
| RS-129 | 结果 · 状态链接 "{status} - {statusText}" | RunnerResults/index.jsx | 点击在右侧打开该请求的响应详情 | 已有 | B6："{status} - {statusText}" 蓝色链接，点击右侧打开详情；statusText 用服务器的原因短语，服务器没有给时用标准短语，都没有时只显示状态码；跳过项显示 "skipped - {原因}"（同 JS） |
| RS-130 | 结果 · "(request failed)" 链接 | RunnerResults/index.jsx | 请求失败时显示，点击打开详情 | 已有 | B6：红色 "(request failed)"，点击打开详情（显示请求错误） |
| RS-131 | 结果 · 条目内错误信息 | RunnerResults/index.jsx | status 为 error 时在条目下显示错误 | 已有 | B6：条目下红色错误信息（可选中复制） |
| RS-132 | 结果 · 条目内测试列表 | RunnerResults/index.jsx | pre/post/tests/assertions 每行勾/叉 + 描述 + 错误 | 已有 | B6：pre/post/tests/assertions 每行勾/叉 + 描述，失败行下方错误；post-response/tests 脚本抛错时追加失败行 "Post-Response Script Error"/"Test Script Error"（同 appendScriptErrorResult） |
| RS-133 | 结果 · 条目匹配标签 "Tags:" | RunnerResults/index.jsx | 显示命中 include 的标签 | 已有 | B6："Tags: …" 显示命中 include 的标签（排序） |
| RS-134 | 结果 · 自动滚到底 | RunnerResults/index.jsx | 新结果时自动滚动；用户上滚后停止 | 已有 | B6：结果列表 stick_to_bottom：在底部时自动滚动，上滚后停止 |
| RS-135 | 结果 · 右侧占位 | RunnerResults/index.jsx | 外链图标 + "Click on the status code to view the response" | 已有 | B6：外链图标 + "Click on the status code to view the response" |
| RS-136 | 结果详情 · 头部与关闭 | RunnerResults/index.jsx | 名称 + 状态图标 + X（"Close response view"） | 已有 | B6：名称 + 状态图标 + X（"Close response view"，悬停 "Close"） |
| RS-137 | 结果详情 · tab "Response"/"Headers"/"Timeline"/"Tests" + 状态/耗时/大小 | RunnerResults/ResponsePane/index.js | 与主响应面板相同的四个 tab 和徽标 | 部分 | B6：Viewer::for_runner：Response/Headers/Timeline/Tests + 状态/耗时/大小，无复制/下载/清除/布局操作；Timeline 内容见 RS-139（B6b：每个结果自己的主请求 + OAuth2 条目） |
| RS-138 | 结果详情 · Response（QueryResponse） | RunnerResults/ResponsePane/index.js | 带格式选择器和预览的响应体，禁用重发快捷键 | 已有 | B6：复用 B3 响应体（格式选择器、预览、过滤）；详情无重发快捷键 |
| RS-139 | 结果详情 · RunnerTimeline | ResponsePane/RunnerTimeline | 主请求 + OAuth2 + 脚本请求，按时间倒序 | 部分 | B6：每个结果单独记录主请求 + OAuth2 条目，按时间倒序，不显示相对时间、无过滤芯片；无脚本请求条目（同 RS-087） |
| RS-140 | 结果详情 · 错误卡片/图标/跳过视图 | RunnerResults/ResponsePane/index.js | 复用 ResponseAlertsSection、ResponseErrorsIcon、SkippedRequest | 已有 | B6：结果详情复用错误卡片/未解析变量提示/错误图标；出错结果也显示四个 tab；跳过结果仍为 SkippedRequest 视图 |
| RS-141 | 运行行为 · 失败后继续 | RunnerResults + runCollectionFolder | 测试失败后继续运行后续请求，可跳过（skipped） | 部分 | B6：按 D6 对齐 JS：请求错误或测试失败后继续；运行与会话共用 cookie，从会话当前的运行时变量开始，结束或取消时把改动写回；gRPC 记为 skipped（JS 原文），WS 同样记为 skipped "WebSocket request skipped"（JS 的 Runner 不跳过 WS，交给 HTTP 发送）；脚本控制（bru.runner.skipRequest/stopExecution、setNextRequest）与 prompt 变量跳过未实现（脚本引擎无此 API） |
| RS-142 | 文件夹运行弹窗 "Collection Runner" | Sidebar/.../RunCollectionItem/index.js | "Run"（"This will only run the requests in this folder."）与 "Recursive Run"（"This will run all the requests in this folder and all its subfolders."）说明 | 已有 | B6：runner/modal.rs "Collection Runner"：Run / Recursive Run（各自请求数，只计 HTTP/GraphQL，按标签过滤）与说明 |
| RS-143 | 文件夹运行 · 延迟与标签 | RunCollectionItem/index.js | "Delay between requests (ms)" 输入 + RunnerTags | 已有 | B6：弹窗自己的延迟输入（初始为空）+ Include/Exclude Tags（共享集合标签） |
| RS-144 | 文件夹运行 · 按钮 | RunCollectionItem/index.js | "Cancel"、"Recursive Run"、"Run"；已有运行时改为 "View Run" | 已有 | B6："Cancel"、"Recursive Run"、"Run"（计数为 0 时禁用）；运行中改为 "View Run"；开始后打开 Runner tab |
| RS-145 | 文件夹运行 · 警告 | RunCollectionItem/index.js | "Requests in this folder are still loading."、"A Collection Run is already in progress." | 已有 | B6：两条警告（加载警告仅在集合扫描中出现） |
| RS-146 | Devtools · 显示/隐藏 | AppTitleBar/index.js | 标题栏按钮 "Show devtools" / "Hide devtools" | 已有 | B11：标题栏按钮 "Show devtools" / "Hide devtools" |
| RS-147 | Devtools · 高度拖拽 | Devtools/index.js | 顶部 2px 拖拽条，高度 150px 到窗口 70% | 已有 | B11：面板顶边可拖，默认 300px，150px 到窗口 70% |
| RS-148 | Devtools · Tab "Console" | Devtools/Console/index.js | 全局脚本控制台日志 | 已有 | B11：全局 Console：请求、Runner、gRPC、WebSocket 脚本的 console.log/info/warn/error/debug 都进来（runtime.js 记录级别与时间），最多 1000 行；脚本抛错、超时前写的行也照样进来（同 JS 的实时控制台） |
| RS-149 | Devtools · Tab "Network" | Devtools/Console/index.js | 工作区内所有请求的网络列表 | 部分 | B11：列出本次运行发出的全部 HTTP 请求（含 Runner 与 OAuth2 取 token），最多 500 条、正文合计 64 MiB；JS 另从工作区存储读历史，Rust 不持久化 |
| RS-150 | Devtools · Tab "Performance" | Devtools/Performance/index.js | 进程资源监控 | 部分 | B11：见 RS-168 |
| RS-151 | Devtools · Tab "Terminal" | Devtools/Console/TerminalTab | 内置终端 | 缺失 | B21 跳过：内置终端需 PTY 与终端模拟依赖（新 crate），按 D19 用系统终端 |
| RS-152 | Devtools · 关闭 "Close console" | Devtools/Console/index.js | X 按钮关闭 devtools | 已有 | B11：X 按钮（提示 "Close console"） |
| RS-153 | Console · 日志条目 | Devtools/Console/index.js | 时间戳 HH:MM:SS.mmm、类型图标（log/info/warn/error）；对象参数用 JSON 树显示（Map/Set 特殊展示） | 部分 | B11：时间戳 HH:MM:SS.mmm（本地时区）与 log/info/warn/error/debug 图标；对象参数仍是脚本引擎序列化的文本，没有可折叠 JSON 树；多行或超长内容悬停查看全文；Windows 上时间按 UTC 显示（现有依赖里没有可用的 Windows 本地时区接口） |
| RS-154 | Console · 空状态 | Devtools/Console/index.js | "No logs to display" / "Logs will appear here as your application runs" | 已有 | B11："No logs to display" / "Logs will appear here as your application runs" |
| RS-155 | Console · 自动滚动 | Devtools/Console/index.js | 有新日志时滚到底部 | 已有 | B11：有新日志时滚到底部（按最新一行判断，满 1000 行后仍会滚动） |
| RS-156 | Console · "Filter by Type" 下拉 | Devtools/Console/FilterDropdown | 触发器提示 "Filter logs by type"，显示 "All" 或 "x/y"；每种类型一个勾选框（带计数）；"Hide All"/"Show All" | 已有 | B11：提示 "Filter logs by type"，显示 "All" 或 "x/y"，每种类型带计数，"Hide All"/"Show All" |
| RS-157 | Console · 清空 "Clear all logs" | Devtools/Console/index.js | 垃圾桶按钮，清空日志 | 已有 | B11：垃圾桶 "Clear all logs" |
| RS-158 | Network · 请求表格列 | Devtools/Console/NetworkTab | "Method"/"Status"/"Domain"/"Path"/"Time"/"Duration"/"Size" | 已有 | B11：Method/Status/Domain/Path/Time/Duration/Size，格式同 formatDuration / formatSize |
| RS-159 | Network · 点击表头排序 | Devtools/Console/NetworkTab | 升序 → 降序 → 取消，带箭头，状态记忆 | 部分 | B11：升序 → 降序 → 取消，带箭头；排序只在本次运行内记住（JS 存 localStorage） |
| RS-160 | Network · 列宽拖拽 | Devtools/Console/NetworkTab | 调整列宽，最小 60px，记忆 | 部分 | B11：表头分隔线可拖，最小 60px；列宽不跨重启记住 |
| RS-161 | Network · "Filter by Method" 下拉 | Devtools/Console/index.js | 提示 "Filter requests by method"，按方法勾选，"Hide All"/"Show All" | 已有 | B11：提示 "Filter requests by method"，7 种方法与计数；同 JS，不在这 7 种里的方法（如 TRACE）不显示 |
| RS-162 | Network · "Clear all network requests" | Devtools/Console/index.js | 垃圾桶，清空网络请求和已存条目 | 已有 | B11：垃圾桶 "Clear all network requests"，同时关闭详情 |
| RS-163 | Network · 空状态 | Devtools/Console/NetworkTab | "No network requests" / "Requests will appear here as you make API calls" | 已有 | B11："No network requests" / "Requests will appear here as you make API calls" |
| RS-164 | Network · 请求详情面板 | Devtools/Console/RequestDetailsPanel | 点击行打开右侧 "Request Details (时间)"；可拖拽宽度并记忆；关闭 "Close details panel" | 部分 | B11：点击行打开右侧 "Request Details (本地时间)"，可拖宽 280px 到 70%，默认 400，宽度不跨重启记住；"Close details panel" |
| RS-165 | 请求详情 · tab "Request" | RequestDetailsPanel/index.js | "General"（"Request URL:"、"Request Method:"）、"Request Headers"（Name/Value 或 "No headers"）、"Request Body" | 已有 | B11：General（Request URL / Request Method）、Request Headers（实际发送的头）、Request Body |
| RS-166 | 请求详情 · tab "Response" | RequestDetailsPanel/index.js | "Response Headers"、"Response Body"（QueryResponse）或 "No response data" | 部分 | B11：Response Headers 表与 Response Body（按文本显示，截到 64 KiB）；JS 用响应查看器格式化 |
| RS-167 | 请求详情 · tab "Network" | RequestDetailsPanel/index.js | "Network Logs" 或 "No network logs available" | 已有 | B11：Network Logs 复用 Timeline 的网络日志视图；无日志时 "No network logs available" |
| RS-168 | Performance · "System Resources" 卡片 | Devtools/Performance/index.js | "CPU Usage"、"Memory Usage"、"Uptime"、"Process ID"，按阈值着色 | 部分 | B11："System Resources" 四张卡片（CPU Usage / Memory Usage / Uptime / Process ID，按阈值着色，每 2 秒刷新），只统计本进程：Linux 读 /proc，其它系统 CPU 与内存显示 0 |
| RS-169 | Performance · 进程选择器 | Devtools/Performance/index.js | "Cumulative (All Processes)" 或 "PID {n} - {title} ({type})" | 缺失 | B21 跳过：Rust 只有一个进程，没有可选的进程 |
| RS-170 | Terminal · 会话列表 | TerminalTab/index.js、SessionList.js | "Sessions" 列表，"Loading sessions..." / "No active sessions"，点击切换，可关闭会话 | 缺失 | B21 跳过：同 RS-151 |
| RS-171 | Terminal · "New Terminal Session" | TerminalTab/index.js | + 按钮新建 shell 会话 | 缺失 | B21 跳过：同 RS-151 |
| RS-172 | Terminal · 终端视图 | TerminalTab/index.js | xterm 交互终端；未选中时显示 "No terminal session selected" | 缺失 | B21 跳过：同 RS-151 |
| RS-173 | Cookies · 状态栏 "Cookies" 按钮 | StatusBar/index.js | 饼干图标 + "Cookies"（aria "Open Cookies"），打开 Cookie 管理弹窗 | 已有 | B11：状态栏 "Cookies"（提示 "Open Cookies"）打开管理弹窗；列出的是会话 cookie jar（与发送请求、Runner 共用）；保存 Network 设置仍会重置会话 |
| RS-174 | Cookies · 弹窗与 "Search by domain" | Cookies/index.js | 标题 "Cookies"，按域名搜索 | 已有 | B11：标题 "Cookies"，"Search by domain" 不区分大小写 |
| RS-175 | Cookies · 头部 "Add Cookie" | Cookies/index.js | 打开 "Add Cookie" 弹窗 | 已有 | B11：头部 "Add Cookie" 打开空表单 |
| RS-176 | Cookies · 空状态 | Cookies/index.js | "No cookies found" / "Add cookies to get started" + "Add Cookie"；搜索无结果时 "No search results" / "Try a different search term" | 已有 | B11：两种空状态文案同 JS |
| RS-177 | Cookies · 域名分组头 | Cookies/index.js | 域名 + "({n} cookie(s))"，右侧 + 添加 / 垃圾桶清空 | 部分 | B11：域名 + "(n cookie(s))"，右侧 + 预填域名添加、垃圾桶清空；第一个域名默认展开；域名按字母排序（JS 按存入顺序）R3 复核：域名按字母排序（JS 按存入顺序） |
| RS-178 | Cookies · Cookie 表格 | Cookies/index.js | 列 "Name"/"Value"/"Path"/"Expires"（无则 "Session"）/"Secure" ✓/"HTTP Only" ✓/"Actions"，单元格悬停显示全文 | 部分 | B11：七列同 JS，Expires 为本地时间（en-US toLocaleString 格式）或 "Session"，单元格截断并悬停显示全文；Windows 上 Expires 按 UTC 显示（现有依赖里没有可用的 Windows 本地时区接口） |
| RS-179 | Cookies · 行编辑 | Cookies/index.js | 铅笔图标，打开 "Modify Cookie" | 已有 | B11：铅笔按钮打开 "Modify Cookie" |
| RS-180 | Cookies · 行删除确认 | Cookies/index.js `DeleteCookieModal` | "Delete Cookie"、"Hold on.."、"Are you sure you want to delete the cookie {name}?"，"Close"/"Delete"；toast "Cookie deleted successfully" | 已有 | B11：确认框文案同 JS；删除后 toast "Cookie deleted successfully" |
| RS-181 | Cookies · 清空域名确认 | Cookies/index.js `ClearDomainCookiesModal` | "Clear Domain Cookies"、"Are you sure you want to clear all cookies for the domain {domain}?"，"Close"/"Clear All"；toast "Domain cookies cleared successfully" | 已有 | B11：确认框文案同 JS；toast "Domain cookies cleared successfully" |
| RS-182 | Cookie 编辑弹窗 · 标题与按钮 | Cookies/ModifyCookieModal | "Add Cookie" / "Modify Cookie"，"Cancel"/"Save"；toast "Cookie added successfully" / "Cookie modified successfully" | 已有 | B11："Add Cookie" / "Modify Cookie"，"Cancel"/"Save"，成功与失败 toast 同 JS |
| RS-183 | Cookie 编辑弹窗 · "Edit Raw" 开关 | Cookies/ModifyCookieModal | 切到 "Set-Cookie String" 文本框（占位符 "key=value; key2=value2"），与表单双向解析；无效时 "Please enter a valid cookie string" | 已有 | B11："Edit Raw" 切换到 "Set-Cookie String"（占位 "key=value; key2=value2"），按 tough-cookie 顺序生成字符串、切回时解析；无效时 toast "Please enter a valid cookie string" |
| RS-184 | Cookie 编辑弹窗 · 表单字段 | Cookies/ModifyCookieModal | "Domain*"、"Path"、"Key*"、"Value*"、"Expiration ({时区})"（datetime-local）、"Secure"、"HTTP Only"；字段校验错误 | 部分 | B11：Domain*/Path/Key*/Value*/Secure/HTTP Only 与校验文案同 JS；"Expiration ({时区})" 是 YYYY-MM-DDTHH:MM 文本框（egui 无 datetime-local 选择器），时区名读 TZ 或 /etc/localtime，Windows 按 UTC |
| RS-185 | Cookie 编辑弹窗 · 不可改字段提示 | Cookies/ModifyCookieModal | 编辑已有 cookie 时锁定 Key/Path/Domain，提示 "Key, Path, and Domain are immutable properties and cannot be modified for existing cookies" | 已有 | B11：编辑已有 cookie 时 Domain/Path/Key 不可改，Raw 模式旁 info 提示同 JS 文案 |
| RS-186 | 错误弹窗 IpcErrorModal | Errors/IpcErrorModal/index.js | 标题 "Error"，`<pre>` 显示错误；只能点 X 关闭（Esc 和点外部无效） | 部分 | app.rs 底部红色错误条 + "Dismiss" |
| RS-187 | 错误弹窗 SaveFileErrorModal | Errors/SaveFileErrorModal/index.js | 标题 "Save File Error"，其余同上 | 部分 | 错误条显示 "Save failed — {error}" |
| RS-188 | ErrorCapture 错误捕获 | ErrorCapture/index.js | React ErrorBoundary + 劫持 console.error，写入 debug errors（展示用的 Debug tab 已注释，无可见 UI） | 缺失 | B24 复查：仍跳过：JS 无可见 UI（Debug tab 已注释）；panic 由错误页处理（D49⑤） |
| RS-189 | Toast 通知 | react-hot-toast（多处） | 复制/下载/示例/cookie 等操作的成功与失败提示 | 已有 | B1 起 src/toast.rs 通用 toast（成功 / 错误），复制、下载、示例、cookie 等提示都走它；各处文案见对应行 |
| RS-190 | 请求右键 "Create Example" | Sidebar/.../CollectionItemRow/index.jsx | 打开 CreateExampleModal，从空白创建示例，创建后以编辑模式打开 | 已有 | B16：见 SH-104/SH-134 |
| RS-191 | CreateExampleModal | ResponseExample/CreateExampleModal | 标题 "Create Response Example"（存响应时为 "Save Response as Example"）；"Name" 必填（带错误）、"Description"；"Cancel"/"Create Example" | 已有 | B16：标题 "Create Response Example" / "Save Response as Example"；"Example Name" 必填（错误 "Example name is required"，输入后清除）、"Description"；"Cancel"/"Create Example"；名称与描述保存前 trim |
| RS-192 | 存为示例后自动打开 | ResponseBookmark/index.js | 保存请求文件后在新 tab 打开示例；toast "Example "{name}" created successfully" | 已有 | B16：写入示例后在新标签打开，toast "Example "{name}" created successfully"；只改写示例块（D28）。存为示例：正文类型按 getExampleBodyType（先按字节嗅探二进制媒体，再按 content-type），二进制存 base64，JSON 按两空格缩进美化，XML/HTML 保存原文（JS 会格式化）；状态文字取服务器原因短语或标准短语 |
| RS-193 | 侧边栏示例列表 | Sidebar/.../ExampleItem | 请求下可展开的示例子项，点击打开示例 tab | 已有 | B16：见 SH-094 |
| RS-194 | 示例右键 "Rename" | ExampleItem/index.js | "Rename Example" 弹窗；toast "Example renamed to "{name}"" | 已有 | B16：见 SH-111 |
| RS-195 | 示例右键 "Clone" | ExampleItem/index.js | 复制示例 | 已有 | B16：见 SH-111 |
| RS-196 | 示例右键 "Generate Code" | ExampleItem/index.js | 打开生成代码弹窗；无 URL 时提示 "URL is required" | 已有 | B16：弹窗标题 "Generate Code - {示例名}"，用示例的方法/URL/参数/头/正文，认证与设置取自请求（同 GenerateCodeItem isExample）；示例与请求都没有 URL 时 toast "URL is required" |
| RS-197 | 示例右键 "Delete" | ExampleItem/DeleteResponseExampleModal | "Delete Example" 确认，按钮 "Delete" | 已有 | B16：见 SH-111；"Are you sure you want to delete the example {name}?"，按钮 "Delete"（红） |
| RS-198 | 示例页顶栏 · 标题与描述 | ResponseExampleTopBar/index.js | "{请求名} / {示例名}"；描述截断为两行，"View More"/"View Less" | 已有 | B16：见 RQ-159 |
| RS-199 | 示例页顶栏 · "Generate Code" | ResponseExampleTopBar/index.js | 图标按钮，打开生成代码弹窗 | 已有 | B16：见 RQ-159 |
| RS-200 | 示例页顶栏 · "Edit Example" | ResponseExampleTopBar/index.js | 进入编辑模式 | 已有 | B16：见 RQ-159 |
| RS-201 | 示例页顶栏 · "Try" | ResponseExampleTopBar/index.js | 提示 "Open this example as a new request and send it"，发送中显示 loading；失败 toast | 部分 | B16：用示例的方法（空时同 tryResponseExample 用已保存请求的方法，不取请求标签未保存的改动）、URL、参数、头、正文新开未保存标签（认证 inherit）并立即发送；无 URL 时 toast "The example has no request URL to try"；缺：按钮无 loading 状态（请求在新标签中立即开始，D28） |
| RS-202 | 示例编辑模式 · 名称/描述输入 | ResponseExampleTopBar/index.js | 占位符 "Enter example name" / "Enter example description" | 已有 | B16：见 RQ-159 |
| RS-203 | 示例编辑模式 · "Cancel"/"Save" + Ctrl/Cmd+S | ResponseExampleTopBar、ResponseExample/index.js | 放弃或保存修改；有未保存改动时自动进入编辑模式 | 已有 | B16：Cancel 回到已存的示例并退出编辑；Save 与 Ctrl/Cmd+S（仅编辑时）只写示例块，读写在后台线程进行、请求保存进行中时拒绝；文件里该位置已不是标签打开的那个示例（被其他程序改动）时拒绝保存并 toast，标签随示例的新位置移动；重新打开有未保存改动的示例自动进入编辑模式；未保存的示例计入退出、关闭集合和切换工作区的确认 |
| RS-204 | 示例请求区 · URL 栏 | ResponseExampleRequestPane/ResponseExampleUrlBar | 方法 + URL，编辑模式可改 | 已有 | B16：见 RQ-160 |
| RS-205 | 示例请求区 · Params 表 + "Bulk Edit" | ResponseExampleRequestPane/ResponseExampleParams | 查询参数表，可切换批量编辑 | 已有 | B16：见 RQ-160 |
| RS-206 | 示例请求区 · Headers 表 + "Bulk Edit" | ResponseExampleRequestPane/ResponseExampleHeaders | 请求头表，可切换批量编辑 | 已有 | B16：见 RQ-160 |
| RS-207 | 示例请求区 · Body（模式标签 + "Prettify"） | ResponseExampleBody、ResponseExampleBodyMode、FormUrlEncoded/Multipart/File 子组件 | 按 body 模式显示编辑器或表格；multipart 有 "Select File"；"Prettify" 美化 | 已有 | B16：模式选择（编辑时可用）、json/xml 的 Prettify（编辑时）、multipart/file 用请求编辑器的上传表格（含 "Select File"） |
| RS-208 | 示例请求区 · 描述 | ResponseExampleRequestPane/ResponseExampleDescription | 示例描述的 Markdown 编辑/显示 | 已有 | B16：JS 的 ResponseExampleDescription 未被使用；描述在顶栏查看（两行截断）与编辑（纯文本） |
| RS-209 | 示例响应区 · tab "Response"/"Headers"/"Try Result" | ResponseExampleResponsePane/index.js | 期望响应体、响应头；"Try" 之后多出 "Try Result" | 已有 | B16：见 RQ-161（"Try Result" 只属于 Mock Server） |
| RS-210 | 示例响应区 · 状态下拉 | ResponseExampleStatusInput/index.js | `<select>`："Select status" + "{code} {phrase}"，按状态着色 | 已有 | B16：见 RQ-161；2xx 绿、3xx 黄、4xx 及以上红 |
| RS-211 | 示例响应区 · 响应体编辑器 | ResponseExampleResponseContent/index.js | 按示例 body 类型显示/编辑内容 | 部分 | B16：按示例正文 type 着色并可编辑（改动时 type 保留，默认 text）；缺 binary 正文的媒体预览 |
| RS-212 | 示例响应区 · 响应头表 | ResponseExampleResponseHeaders/index.js | "Key"/"Value" 列，"Bulk Edit" 切换 | 已有 | B16：查看时 "Key"/"Value" 只读表，编辑时可编辑表格 + "Bulk Edit" |

## Notes

- **JS 里没有的功能**：任务描述提到的 "iterations"（迭代次数）和 "export results/report"（导出报告）在当前 JS RunnerResults 中都不存在，所以没有列行。只有 delay、tags、选择和排序、过滤、Run Again、Reset。如果要做，需要用户确认是否超出 JS 对等范围。
- **egui 难点**：HTML 网页预览（RS-030）、PDF（RS-036）、音频和视频（RS-037/038）在 egui 里没有原生组件。需要用户决定：引入 webview/pdfium/媒体库，降级为"用系统默认程序打开"，或者直接不做。图片预览（RS-035）可以用 egui_extras 的 image loader。
- **JSON 树预览（RS-031）和 Console 对象树（RS-153）**：需要自己写可折叠树组件。大 JSON 要做惰性展开，避免卡顿。
- **JSONPath 过滤（RS-047）**：需要引入 JSONPath crate（比如 serde_json_path），而且要和 JS 用的 jsonpath-plus 语义对齐，否则同一个表达式结果不同。另外项目要求不联网安装，需确认依赖策略。
- **Timeline、Devtools Network、网络日志（RS-087~094、RS-149~167）**：bruno_http 目前不记录请求时间线和 TLS/连接日志，要先改 http crate 埋点，再做 UI。
- **Terminal tab（RS-170~172）**：需要 PTY 和终端仿真（如 portable-pty + vt100 渲染），工作量大。建议请用户决定是否纳入。Performance tab 需要进程采样（sysinfo crate）。
- **Cookie 管理（RS-173~185）**：Rust 引擎有 cookie jar，但不持久化、也不暴露给 UI。需要决定：持久化格式是否与 JS（electron 侧 cookie 存储）兼容；session 与 runner 分离 jar 的现有行为是否保留。 B11：管理弹窗读写会话 jar（bruno-http 改用 cookie_store 自己持有，行为同 reqwest 的 Jar）；cookie 不落盘：JS 用系统钥匙串加密后存本机，Rust 按 D10 的取舍没有写明文文件，是否持久化留待用户决定。
- **运行器行为差异（RS-141）**：Rust 遇到失败就停，JS 默认继续跑完。需要用户确认以哪个为准；如果对齐 JS，还要实现 skipped 状态。
- **运行器形态（RS-102）**：Rust 是模态框，JS 是集合 tab 页，带左右分栏和结果详情。要完全复刻，需要改为页面形态并复用响应面板组件。
- **Toast（RS-189）**：egui 没有内置 toast，需要实现简单的通知队列（或用 egui-notify），很多行的反馈文字依赖它。
- **响应示例（RS-056、RS-190~212）**：B16 已实现（bruno-files 的 example 模块读写 .bru `example` 块与 .yml `examples` 列表，按 bruno-lang 自带的 fixtures 与 jsonToExampleBru 实跑输出逐字节对照；示例页在 src/example_page.rs，应用逻辑在 src/app/examples.rs）。仍缺 binary 正文的媒体预览；差异见 D28。
- **WS/gRPC 响应面板（RS-095~101）**：这几行可能与 WS/gRPC 区域的清单重复，汇总时注意去重。
- **快捷键**：Rust 的快捷键是写死的，JS 的键位可以自定义（Placeholder 文本会跟着变）。是否支持自定义键位需要用户决定。
