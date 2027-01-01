# 499 个“部分”条目的补齐计划（partial-plan）

- 基准：rust-port `22b0b45`，JS 对照 dotenv 版 `f522d89`；来源 `docs/rust-port/checklist/0[1-8]*.md` 中状态为“部分”的全部 499 行
- 分类：**A** 可补齐（用现有 crate 能对齐 JS）；**B** 有意差异（已有 Dn 决定或安全取舍）；**C** 受阻（需新 crate、网页内核、AI、网络服务、富文本编辑器或不可用的平台接口）
- 频率（仅 A）：3 = 每次都用（请求编辑/发送/响应/环境/侧栏/标签/保存）；2 = 每周（Runner、集合/文件夹设置、导入导出、Git、代码生成、Cookies）；1 = 少用。工作量 S/M/L
- 判断依据是各行备注，备注不清或像是过期的，读了 native/src 或 JS 源码核对；标【复核】的行备注已过期，Dev 先核对，相符就改为“已有”

## 进度

- 2027-01-01 P0+P1：P0 的 20 行加 SH-057、GT-136、PR-102 核对完（17+3 行改“已有”，EV-149、ST-029、MS-107 仍为“部分”并改正备注），顺带 RQ-073（P2）改“已有”；列出的 12 行过期备注已更新；P1 的 26 行做完，19 行改“已有”，SH-053、SH-206、SH-049、SH-087、SH-137、SH-091、SH-030 仍为“部分”（原因见各行备注与 D53）

## 汇总

| 分类 | 行数 | 说明 |
|---|---|---|
| A 可补齐 | 263 | 其中 20 行为【复核】（备注过期，多半可直接改“已有”） |
| B 有意差异 | 223 | 其中 22 行是 Rust 独有或更严的做法，还没有 Dn（标“待补 Dn”，需用户定保留还是去掉） |
| C 受阻 | 13 | |
| 合计 | 499 | |

### 按清单文件

| 文件 | A | B | C | 合计 |
|---|---|---|---|---|
| 01-shell-sidebar.md | 38 | 36 | 4 | 78 |
| 02-http-request.md | 50 | 25 | 3 | 78 |
| 03-protocols.md | 41 | 13 | 2 | 56 |
| 04-response-runner.md | 38 | 12 | 3 | 53 |
| 05-environments.md | 17 | 18 | 0 | 35 |
| 06-settings.md | 23 | 31 | 0 | 54 |
| 07-git.md | 28 | 28 | 0 | 56 |
| 08-misc.md | 28 | 60 | 1 | 89 |
| 合计 | 263 | 223 | 13 | 499 |

### 批次（A 类）

| 批次 | 标题 | 行数 | 频率 3/2/1 | 工作量 S/M/L |
|---|---|---|---|---|
| P0 | 过期备注复核（多数可改 已有） | 20 | 3/5/12 | 20/0/0 |
| P1 | 侧栏、标签栏与布局 | 26 | 9/8/9 | 19/7/0 |
| P2 | 请求编辑器：表格、正文、URL 栏、脚本 | 31 | 2/17/12 | 21/10/0 |
| P3 | 环境变量、变量提示与认证表单 | 25 | 3/14/8 | 16/9/0 |
| P4 | 响应面板、Timeline、Cookies 与 Devtools | 31 | 0/10/21 | 22/9/0 |
| P5 | 设置页改为标签；偏好与外观小项 | 27 | 0/10/17 | 17/8/2 |
| P6 | Git 面板与克隆 | 28 | 0/28/0 | 23/5/0 |
| P7 | GraphQL、gRPC、WebSocket | 38 | 0/6/32 | 33/5/0 |
| P8 | 打开/导入/导出、Docs、Mock 与杂项 | 28 | 0/7/21 | 23/5/0 |
| P9 | 大项：bru.sendRequest、gRPC/WS 多标签、导入转换器 | 9 | 0/8/1 | 0/0/9 |
| 合计 | | 263 | | |

顺序：P0 先做（只核对、改状态，能很快把“部分”数降下来）；P1、P2 是每次都用的请求编辑与侧栏/标签；P3–P6 以每周使用为主；P7、P8 少用；P9 是几项 L 级大功能，可各自单独拆批。同一批内按界面模块排在一起，一个 Dev 可以连续做完。

依赖：P5 的 RQ-021（设置页、Runner 改为标签页）是 EV-027/103/140/150、ST-001、SH-181、SH-202、EV-025 的前提；P9 的 RS-003（脚本 bru.sendRequest/runRequest）是 RS-087/089 的前提；P3 的 RQ-115（OAuth2 令牌查看器）同时补上 ST-088、PR-130、PR-189（后两项在 P7 复用）；P2 的 RQ-144（多行单元格）同时覆盖 RQ-061、RQ-071、ST-056。

## 批次明细

### P0 过期备注复核（多数可改 已有）（20 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| SH-048 | 侧栏 | 2 | S | ✓ 完成：【复核】已打开 OpenCollectionModal，备注过期，复核后改 已有 |
| SH-121 | 新建请求 | 2 | S | ✓ 完成：【复核】New Request 弹窗已有 File Name 与 Show/Hide，复核后改 已有 |
| RQ-027 | 快捷键 | 3 | S | ✓ 完成：【复核】备注称差异已消除，复核后改 已有 |
| RQ-082 | GraphQL | 3 | S | ✓ 完成：【复核】细项在 03 清单，复核后改 已有 |
| PR-146 | gRPC | 1 | S | ✓ 完成：【复核】备注过期：Tests 分组 PR-147 已做，复核后可改 已有 |
| PR-191 | WebSocket | 1 | S | ✓ 完成：【复核】备注过期：已有 Messages/Headers/Timeline 页签 |
| PR-195 | WebSocket | 1 | S | ✓ 完成：【复核】备注过期：B13 已改 ISO 时间戳 |
| RS-095 | WebSocket | 1 | S | ✓ 完成：【复核】备注过期：WS 已有 Messages/Headers/Timeline |
| RS-096 | WebSocket | 1 | S | ✓ 完成：【复核】备注过期：已有手风琴与 2.5 秒高亮 |
| RS-099 | gRPC | 1 | S | ✓ 完成：【复核】备注过期：gRPC 已有 Response/Metadata/Trailers/Tests/Timeline |
| RS-101 | gRPC | 1 | S | ✓ 完成：【复核】已有 status_phrase，复核 |
| EV-149 | .env | 2 | S | ◐ 仍为部分：【复核】核对：与 JS 一致则改 已有 |
| EV-179 | 变量 | 2 | S | ✓ 完成：【复核】备注过期：SetAsVariablePopover 已在 B21 做（RQ-154） |
| ST-029 | Docs | 1 | S | ◐ 仍为部分：【复核】同 MS-107 |
| ST-188 | 偏好 | 1 | S | ✓ 完成：【复核】备注过期：B15 起已有新建集合，默认位置已用 |
| ST-220 | 快捷键 | 2 | S | ✓ 完成：【复核】备注过期：Save All in Workspace B14 已做 |
| ST-252 | 通用 | 1 | S | ✓ 完成：【复核】egui radio 等价，建议改 已有 |
| ST-253 | 通用 | 1 | S | ✓ 完成：【复核】CollapsingHeader 等价，建议改 已有 |
| MS-107 | Docs | 1 | S | ◐ 仍为部分：【复核】markdown.rs 已支持表格等，复核余差 |
| MS-329 | Body | 3 | S | ✓ 完成：【复核】备注过期：B15 已做分组下拉（余差见 RQ-073） |

### P1 侧栏、标签栏与布局（26 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| SH-060 | 侧栏 | 3 | S | ✓ 完成：搜索结果保留层级（核对是否已做） |
| SH-089 | 侧栏 | 3 | S | ✓ 完成：单击文件夹行展开并打开文件夹设置 |
| SH-091 | 侧栏 | 3 | S | ◐ 仍为部分：双击文件夹行（随 SH-089） |
| SH-058 | 侧栏 | 2 | S | ✓ 完成：匹配计数按名称与 URL（同 JS 索引） |
| SH-068 | 侧栏 | 2 | S | ✓ 完成：集合行加载中 spinner（替代全屏 spinner）、名称 tooltip |
| SH-044 | 侧栏 | 2 | M | ✓ 完成：Collections 分区可折叠、API Specs 分区手风琴 |
| SH-053 | 侧栏 | 2 | M | ◐ 仍为部分：Save all 一并保存文件夹/集合设置、环境、.env 草稿 |
| SH-206 | 快捷键 | 2 | M | ◐ 仍为部分：同 SH-053 |
| SH-042 | 侧栏 | 1 | S | ✓ 完成：快捷键以 keycap 样式显示 |
| SH-049 | 侧栏 | 1 | S | ◐ 仍为部分：More actions 去掉 Rust 独有三项（或记 Dn） |
| SH-056 | 侧栏 | 1 | S | ✓ 完成：Esc 关闭搜索框为 Rust 独有（去掉或记 Dn） |
| SH-087 | 侧栏 | 1 | M | ◐ 仍为部分：Remove 时可保存无文件的 WS/gRPC 与 .env 草稿 |
| SH-137 | 侧栏 | 1 | M | ◐ 仍为部分：同 SH-087 |
| SH-118 | 侧栏 | 1 | M | ✓ 完成：拖动预览带图标、多选集合整体拖动 |
| SH-138 | 侧栏 | 1 | S | ✓ 完成：Delete 在后台执行并显示 Deleting... |
| RQ-005 | 标签栏 | 3 | S | ✓ 完成：单个标签关闭确认用 JS 文案（Save 已有，备注过期） |
| RQ-006 | 标签栏 | 2 | S | ✓ 完成：再点激活标签在侧栏展开并滚动定位 |
| RQ-009 | 标签栏 | 3 | S | ✓ 完成：溢出左右箭头、自动滚到激活标签 |
| RQ-036 | 布局 | 3 | S | ✓ 完成：分割条双击复位 |
| RQ-037 | 布局 | 2 | S | ✓ 完成：布局方向写入偏好 |
| RQ-041 | 发送 | 3 | S | ✓ 完成：网络错误 toast（5 秒） |
| SH-221 | 快捷键 | 3 | S | ✓ 完成：Cmd+N 打开 New Request 弹窗 |
| RQ-034 | 快捷键 | 3 | S | ✓ 完成：同 SH-221 |
| SH-030 | 外壳 | 2 | M | ◐ 仍为部分：退出确认列出未保存项、可跳转、Save and Close |
| SH-025 | 外壳 | 1 | S | ✓ 完成：侧栏切换图标随折叠状态变化 |
| SH-027 | 外壳 | 1 | S | ✓ 完成：布局切换合为单个切换按钮 |

### P2 请求编辑器：表格、正文、URL 栏、脚本（31 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| RQ-061 | 表格 | 3 | M | Value 单元格多行编辑 |
| RQ-144 | 表格 | 3 | M | 表格单元格多行编辑、Ctrl+Enter 运行 |
| RQ-071 | 表格 | 2 | M | Description 多行编辑 |
| RQ-126 | 表格 | 2 | M | Assert 行拖拽排序 |
| RQ-070 | 表格 | 1 | S | 其他表格（Form 等）可排序列头 |
| ST-056 | 表格 | 2 | M | Vars 值多行编辑（随 RQ-144） |
| RQ-073 | Body | 1 | S | ✓ 完成：HTTP 请求 Raw 组不列 GraphQL |
| RQ-075 | Body | 2 | S | jsonlint 错误标在出错列 |
| RQ-076 | Body | 1 | S | SPARQL 语法模式 |
| RQ-078 | Body | 2 | S | Form URL Encoded 加 Description 列与排序 |
| RQ-079 | Body | 2 | M | Multipart 加 Description、排序、文本/文件可切换 |
| RQ-080 | Body | 2 | M | Multipart 文件 chips 与 N more files |
| RQ-081 | Body | 2 | S | Binary 表加 Description |
| MS-331 | Body | 2 | M | 同 RQ-080 |
| RQ-044 | URL 栏 | 1 | S | GraphQL 也显示 + Add Custom |
| RQ-046 | URL 栏 | 2 | S | {{ name }} 带空格标红、:pathParam 按值着色 |
| RQ-051 | URL 栏 | 1 | S | ↲ 用灰色小字 |
| RQ-052 | URL 栏 | 1 | S | 链接下划线、识别 www. 裸域名 |
| RQ-054 | URL 栏 | 1 | S | 路径中 ^ 不编码（同 Node 22） |
| RQ-059 | 请求子标签 | 2 | S | 脚本/测试错误红点 |
| RQ-060 | 请求子标签 | 2 | S | 按测量宽度溢出、激活项换入可见区 |
| RQ-123 | 脚本 | 2 | S | Pre/Post 子标签状态点与错误点 |
| RQ-128 | 脚本 | 2 | S | Tests 编辑器接入 API 补全、lint、折叠 |
| ST-098 | 脚本 | 2 | S | 同 RQ-128 |
| RQ-124 | 脚本 | 2 | M | 用 QuickJS 编译做语法 lint（近似 JSHint） |
| ST-095 | 脚本 | 2 | M | lint、滚动恢复（随 RQ-124/152） |
| RQ-143 | 编辑器 | 1 | S | 多行编辑器 secret 掩码与眼睛按钮 |
| RQ-145 | 编辑器 | 1 | S | 非正则查找按 Unicode 折叠大小写 |
| RQ-147 | 编辑器 | 1 | S | 折叠后闭合括号并入一行 {↔}；计数仅请求体 |
| RQ-150 | 编辑器 | 1 | S | 同 SH-217 |
| SH-217 | 编辑器 | 1 | S | Bulk Edit 对话框接入变量补全 |

### P3 环境变量、变量提示与认证表单（25 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| EV-086 | 环境 | 3 | M | 变量值用 codeedit 编辑器（高亮/补全/多行） |
| EV-018 | .env | 3 | S | 钥匙提示文案同 JS |
| EV-020 | .env | 3 | S | missing 提示文案同 JS |
| EV-133 | .env | 2 | S | .env 值用多行编辑器并带 {{ 补全 |
| EV-089 | 环境 | 1 | S | 窄列类型选择器图标模式 |
| EV-093 | 环境 | 1 | M | 敏感扫描含代理/证书口令、草稿、其他集合 |
| EV-104 | 环境 | 1 | S | 草稿跨导航保留（核对） |
| RQ-121 | 变量 | 1 | M | 明文警告浮层动作，扫描文件夹/集合认证与继承 |
| RQ-047 | 编辑器 | 2 | M | 补全按 . 分段逐级、作用域图标 |
| RQ-048 | 编辑器 | 2 | M | 悬停卡片行内编辑值、跳转定义、继承说明 |
| EV-172 | 编辑器 | 2 | M | 补全详情面板、分段提示（随 RQ-047） |
| EV-173 | 编辑器 | 1 | S | 悬停卡片作用域图标 |
| EV-175 | 编辑器 | 1 | S | "Inherited from X (read-only)" 说明 |
| RQ-152 | 编辑器 | 2 | M | 按标签保存/恢复光标、滚动、折叠 |
| RQ-097 | 认证 | 1 | S | EdgeGrid Base URL 显示为值、非数字静默存空、按字符截断 |
| RQ-099 | 认证 | 2 | S | OAuth1 字段用 JS 标签，RSA 时隐藏 Consumer Secret |
| RQ-101 | 认证 | 2 | S | OAuth1 Private Key 上传/清除按钮，按方法显隐 |
| RQ-102 | 认证 | 2 | S | OAuth1 Add Params To 用 JS 文案 |
| RQ-104 | 认证 | 2 | S | OAuth1 Advanced 折叠区 |
| RQ-105 | 认证 | 2 | S | Grant 下拉显示 JS 文案（Implicit 已有，备注过期） |
| RQ-106 | 认证 | 2 | S | 标签改为 Access Token URL 等 JS 文案 |
| RQ-115 | 认证 | 2 | M | OAuth2 令牌查看器（令牌、JWT 解码、过期、Copy） |
| ST-086 | 认证 | 1 | S | Implicit 隐藏 Auto-refresh、切换时只留该类型字段 |
| ST-088 | 认证 | 2 | M | 令牌查看器（随 RQ-115） |
| ST-089 | 认证 | 2 | S | OAuth1 表单（随 RQ-099~104） |

### P4 响应面板、Timeline、Cookies 与 Devtools（31 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| RS-005 | 响应 | 1 | S | 响应 tab 收进溢出菜单 |
| RS-018 | 响应 | 1 | S | 格式按钮在其他 tab 显示，选择后切回 |
| RS-031 | 响应 | 2 | S | JSON 树中 URL 值点击新建请求 |
| RS-034 | 响应 | 1 | S | 文本预览按单词折行 |
| RS-035 | 响应 | 1 | M | 用锁内 image crate 预览 PNG/JPEG |
| RS-040 | 响应 | 2 | S | 点击链接按同类型新建请求；编辑器视图可点 |
| RS-041 | 响应 | 2 | M | 只读编辑器代码折叠、行高随字体 |
| RS-042 | 响应 | 2 | S | Ctrl/Cmd+F 打开搜索框（非常驻） |
| RS-044 | 响应 | 1 | S | 响应编辑器焦点时 Ctrl+S（核对） |
| RS-053 | 响应 | 2 | M | 超限时只能下载模式（替代 16 MiB 截断） |
| RS-082 | 响应 | 1 | S | 未解析变量检查 OAuth2 配置字段 |
| RS-086 | 响应 | 1 | S | SSE 消息可展开（同 JS 列表） |
| ST-194 | 响应 | 2 | S | 响应体行高随字号（随 RS-041） |
| RS-088 | Timeline | 1 | S | 悬停时间按本地时区 |
| RS-177 | Cookies | 2 | S | 域名按存入顺序 |
| RS-178 | Cookies | 2 | S | Windows 本地时区（windows-sys 特性） |
| RS-184 | Cookies | 2 | M | 日期时间选择器、Windows 时区 |
| RS-149 | Devtools | 1 | M | 网络历史持久化 |
| RS-150 | Devtools | 1 | M | 同 RS-168 |
| RS-153 | Devtools | 1 | M | 对象参数 JSON 树、Windows 本地时区 |
| RS-159 | Devtools | 1 | S | 排序跨重启记住 |
| RS-160 | Devtools | 1 | S | 列宽跨重启记住 |
| RS-164 | Devtools | 1 | S | 详情面板宽度跨重启记住 |
| RS-166 | Devtools | 1 | S | 响应体用响应查看器格式化 |
| RS-168 | Devtools | 1 | M | macOS/Windows 进程 CPU/内存（libc/windows-sys） |
| RS-137 | Runner | 1 | S | 结果详情操作与 JS 对齐（核对） |
| RS-139 | Runner | 2 | M | 结果时间线相对时间与过滤芯片 |
| RS-186 | 通用 | 1 | S | IpcErrorModal 弹窗 |
| RS-187 | 通用 | 1 | S | Save File Error 弹窗 |
| MS-323 | 通用 | 1 | S | Error 模态框（随 RS-186） |
| MS-324 | 通用 | 1 | S | Save File Error 模态框（随 RS-187） |

### P5 设置页改为标签；偏好与外观小项（27 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| RQ-021 | 标签栏 | 2 | L | 集合/文件夹/环境设置、Runner 作为标签打开 |
| ST-001 | 集合设置 | 2 | L | 集合设置作为 collection-settings 标签（随 RQ-021；徽标入口已有） |
| EV-027 | 环境 | 2 | M | 集合 Environments 作为标签（随 RQ-021） |
| EV-103 | 环境 | 2 | M | 环境设置标签关闭时未保存确认（随 RQ-021） |
| EV-140 | .env | 2 | M | .env 关闭确认（随 RQ-021） |
| EV-150 | 环境 | 2 | M | 全局环境标签关闭确认（随 RQ-021） |
| SH-181 | 工作区 | 2 | S | 见 EV-142~150 |
| SH-202 | 快捷键 | 2 | S | Cmd+W 关闭设置类页面（随 RQ-021） |
| EV-025 | .env | 2 | M | Manage .env 打开集合 Environments 设置页 |
| RQ-024 | 集合头部 | 1 | S | 工作区行内改名 |
| ST-054 | 集合设置 | 1 | S | Vars 排序按集合持久化 |
| ST-160 | 文件夹设置 | 1 | S | Inherit 时只读显示继承字段 |
| ST-185 | 偏好 | 2 | M | 自动保存包括集合/文件夹设置与环境草稿 |
| ST-207 | 偏好 | 1 | S | PAC URL / File 切换 |
| ST-208 | 偏好 | 1 | S | PAC File 的 Select File 与描述 |
| ST-213 | 偏好 | 1 | M | Add Client Certificate 弹窗 |
| ST-223 | 快捷键 | 1 | S | 补全快捷键读键位表 |
| ST-224 | 快捷键 | 1 | S | Import Collection 打开导入（核对） |
| SH-227 | 菜单 | 1 | S | 菜单快捷键按 OS 显示 ⌘/Ctrl |
| SH-001 | 外壳 | 1 | M | 无边框自绘标题栏（macOS 红绿灯内嵌） |
| SH-033 | 状态栏 | 1 | S | 主题下拉 Esc/Enter/Tab 键盘导航 |
| SH-035 | 状态栏 | 1 | S | GitHub 图标按 JS 图形绘制 |
| SH-019 | 工作区菜单 | 1 | S | Pin/Unpin 改为图钉图标 |
| SH-180 | 工作区 | 1 | S | 文档编辑器记住滚动位置（模式开关按 D50） |
| SH-199 | 通用 | 1 | S | 表单字段 ? 帮助图标 |
| ST-250 | 通用 | 1 | S | ToggleSwitch 开关控件 |
| MS-340 | 通用 | 1 | S | 同 SH-199 |

### P6 Git 面板与克隆（28 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| GT-010 | Git | 2 | S | Git Not Found 文案与下载链接 |
| GT-012 | Git | 2 | S | 顶部 ErrorBanner + toast |
| GT-014 | Git | 2 | S | 成功 toast 文案同 JS |
| GT-015 | Git | 2 | M | 只在对应按钮转圈 |
| GT-020 | Git | 2 | S | ahead/behind 不受宽度限制 |
| GT-023 | Git | 2 | S | Pull 下拉在工具栏、不可用时禁用 |
| GT-032 | Git | 2 | S | 范围外冲突提示文案 |
| GT-033 | Git | 2 | S | Merge/Rebase 横幅与状态文字 |
| GT-034 | Git | 2 | S | 按钮文案 Commit merge / Continue rebase |
| GT-049 | Git | 2 | S | 路径相对集合、重命名 from → to |
| GT-056 | Git | 2 | M | Repository stashes 常驻区块 |
| GT-059 | Git | 2 | S | Stash 按钮文案 |
| GT-060 | Git | 2 | S | Stash 条目显示消息 |
| GT-072 | Git | 2 | M | Auth diff 列出文件中所有模式 |
| GT-077 | Git | 2 | S | Loading diff… 文案 |
| GT-079 | Git | 2 | S | 冲突按钮文案（确认框按 D5） |
| GT-080 | Git | 2 | S | 同 GT-079 |
| GT-081 | Git | 2 | M | 冲突内联编辑并 Save edits and mark resolved |
| GT-082 | Git | 2 | S | merge/rebase/stash 冲突说明 |
| GT-083 | Git | 2 | M | 内联冲突编辑器语法高亮、切换文件保留 |
| GT-084 | Git | 2 | S | 冲突过期文案 |
| GT-085 | Git | 2 | S | Loading conflict… 提示 |
| GT-089 | Git | 2 | S | 分支列表单独加载与错误 |
| GT-110 | Git | 2 | S | Remotes 底注文案同 JS |
| GT-122 | Git 克隆 | 2 | S | 已知仓库头（仓库名 + URL）代替输入框 |
| GT-127 | Git 克隆 | 2 | S | 失败时用 IpcErrorModal（随 RS-186） |
| GT-130 | Git 克隆 | 2 | S | 跳过路径警告文案同 JS |
| GT-139 | Git 克隆 | 2 | S | 路径缩写为 ~ |

### P7 GraphQL、gRPC、WebSocket（38 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| PR-006 | GraphQL | 1 | S | application/graphql 原文 body 处理同 JS |
| PR-009 | GraphQL | 1 | S | 粘贴 curl 保留原方法（随 PR-044） |
| PR-012 | GraphQL | 2 | S | Auth 页签状态圆点 |
| PR-020 | GraphQL | 1 | M | Prettify 按 80 列折行长参数 |
| PR-022 | GraphQL | 1 | S | 工具栏 More actions 三点菜单 |
| PR-029 | GraphQL | 1 | S | 跨行块字符串整体着色 |
| PR-030 | GraphQL | 2 | M | 模糊排序、片段名与变量名补全 |
| PR-044 | GraphQL | 1 | S | GraphQL 方法不限 GET/POST |
| PR-045 | GraphQL | 1 | S | GraphQL 请求隐藏 Params 页签 |
| PR-049 | GraphQL | 1 | S | 同类型再次出现时生成空选择集 |
| PR-066 | GraphQL | 1 | S | 100 条上限按类型检查 |
| PR-083 | gRPC | 1 | S | 四种方法类型图标 |
| PR-103 | gRPC | 1 | S | grpcurl 加 -cacert/-cert/-key |
| PR-109 | gRPC | 1 | S | 连接活跃彩条 |
| PR-113 | gRPC | 2 | S | Script 页签错误红点 |
| PR-123 | gRPC | 2 | M | 消息编辑器滚动位置持久（随 RQ-152） |
| PR-125 | gRPC | 1 | S | Metadata 批量编辑 |
| PR-129 | gRPC | 1 | S | API Key 放置选项同 JS |
| PR-130 | gRPC | 2 | M | 令牌查看器（随 RQ-115；Implicit/参数已有，备注过期） |
| PR-132 | gRPC | 1 | S | Inherit 显示来源名 |
| PR-134 | gRPC | 1 | S | 4 个钩子子页签、默认打开有代码者 |
| PR-144 | gRPC | 1 | S | Request 事件显示代理信息 |
| PR-154 | gRPC | 1 | S | 无响应占位页 |
| RS-098 | gRPC | 1 | S | gRPC 清除响应与布局切换 |
| RS-100 | gRPC | 1 | S | Latest 徽章、错误横幅关闭（核对） |
| PR-161 | WebSocket | 1 | S | 连接中 URL 可编辑 |
| PR-165 | WebSocket | 1 | S | 连接状态彩条 |
| PR-167 | WebSocket | 1 | S | 变量改动即时触发断开 |
| PR-176 | WebSocket | 1 | S | 新消息默认 json |
| PR-178 | WebSocket | 1 | S | 展开状态按请求持久化 |
| PR-181 | WebSocket | 1 | S | Send 按钮悬停时显示 |
| PR-186 | WebSocket | 1 | S | YAML 非数字 Timeout 写 0 |
| PR-189 | WebSocket | 2 | M | 令牌查看器（随 RQ-115） |
| PR-190 | WebSocket | 1 | S | Headers 批量编辑 |
| PR-196 | WebSocket | 1 | S | 展开内容超过 8 KiB 时完整显示 |
| PR-197 | WebSocket | 1 | S | 二进制按 UTF-8 解码显示、hexy 对照 |
| PR-203 | WebSocket | 1 | S | 耗时计算同 JS |
| RS-097 | WebSocket | 1 | S | 同 PR-197 |

### P8 打开/导入/导出、Docs、Mock 与杂项（28 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| SH-152 | 打开集合 | 2 | M | Import 与 Git 作为弹窗内页面而非跳转 |
| SH-154 | 打开集合 | 1 | S | yml 名 0b101 按字符串显示（QA 忽略测试） |
| SH-160 | 打开集合 | 1 | S | Note 的其余动作、忙碌遮罩 Cancel |
| MS-001 | 打开集合 | 2 | M | Import/Git 作为弹窗内分页（随 SH-152） |
| MS-010 | 打开集合 | 2 | M | 同 MS-001 |
| MS-035 | 打开集合 | 1 | S | Note 动作 Import it / Open as workspace / Add to search locations |
| MS-037 | 打开集合 | 1 | S | Opening… 遮罩带 Cancel |
| SH-198 | 导入 | 1 | S | Include failed request data 勾选、Report on GitHub |
| MS-051 | 导入 | 2 | M | Bruno JSON 导入 gRPC/WebSocket 请求 |
| MS-070 | 导入 | 1 | S | 复制失败提示（Developer Mode 段 B24 已做） |
| MS-075 | 导出 | 2 | S | 集合 Overview 的 Share 入口 |
| MS-094 | 导出 | 1 | S | 生成文档时集合丢失的 Close 状态 |
| ST-039 | Docs | 2 | S | 源码编辑器滚动恢复（备注"留 B7"过期） |
| MS-110 | Docs | 1 | S | 集合文档 Edit/Preview 按钮 |
| MS-113 | Docs | 1 | S | Markdown 源码语法着色 |
| MS-133 | Docs | 1 | S | 空文档占位同 JS |
| MS-252 | Mock | 1 | S | 后台启动与 Starting... 状态 |
| MS-255 | Mock | 1 | S | Clone 显示 Cloning... |
| MS-269 | Mock | 1 | S | 复制后 1.5 秒对勾 |
| MS-280 | Mock | 1 | S | Routes 列宽可拖动 |
| MS-148 | 删除 | 1 | S | 后台移到回收站并显示 Deleting...（随 SH-138） |
| MS-150 | 删除 | 1 | S | 同 MS-148 |
| MS-106 | 迁移 | 1 | S | Saving… 状态（保存移到后台） |
| MS-137 | 文件模式 | 1 | M | File Mode 可打开集合中的 js/json/text 文件 |
| SH-144 | 新建集合 | 1 | S | 同名文件报错、---doc 标量不加引号（2 个 QA 忽略测试） |
| SH-167 | 开始页 | 1 | S | 加 New API spec、New mock server |
| SH-169 | 欢迎 | 1 | S | 示例集合位置与导入失败处理（2 个 QA 忽略测试） |
| RQ-156 | 代码生成 | 2 | S | OAuth2 头读已存令牌（其余差异 Rust 更正确） |

### P9 大项：bru.sendRequest、gRPC/WS 多标签、导入转换器（9 行）

| ID | 区域 | 频率 | 工作量 | 缺的行为 |
|---|---|---|---|---|
| RS-003 | 脚本 | 2 | L | bru.sendRequest/runRequest 及其时间线条目 |
| RS-087 | 脚本 | 2 | L | 同 RS-003（Pre/Post-Response 芯片） |
| RS-089 | 脚本 | 2 | L | 同 RS-003（Open {file} 来源链接） |
| PR-155 | gRPC | 2 | L | 多个 gRPC 请求各占一个标签 |
| PR-205 | WebSocket | 2 | L | 多个 WS 请求各占一个标签 |
| PR-031 | GraphQL | 2 | L | 标出全部错误、补齐 graphql-js 校验规则 |
| MS-053 | 导入 | 2 | L | Postman 脚本按 AST 翻译、Postman v3 |
| MS-055 | 导入 | 2 | L | OpenAPI 高级 schema 组合，消除 71 个 fixture 差异 |
| MS-056 | 导入 | 1 | L | WSDL 导入（锁内 quick-xml） |

## B 有意差异（按决定归组）

| 依据 | 行数 | 行 |
|---|---|---|
| D2 | 1 | ST-242 |
| D3 | 4 | RS-030 RS-036 RS-037 RS-038 |
| D5 | 19 | RQ-089 RQ-114 ST-138 GT-017 GT-018 GT-025 GT-026 GT-031 GT-037 GT-039 GT-062 GT-093 GT-105 GT-108 GT-118 GT-120 MS-139 MS-140 MS-141 |
| D7 | 5 | ST-127 ST-136 ST-141 ST-205 ST-212 |
| D8 | 1 | RQ-015 |
| D10 | 6 | EV-076 EV-085 EV-087 EV-097 EV-144 EV-177 |
| D10/D37 | 1 | EV-082 |
| D14/D24 | 1 | MS-102 |
| D22 | 1 | SH-150* |
| D22/D45⑧ | 1 | MS-198 |
| D25 | 1 | SH-157 |
| D26 | 2 | SH-148 MS-071 |
| D27 | 2 | SH-146 MS-059 |
| D28⑤ | 1 | RS-201 |
| D28⑦ | 3 | RQ-161 RS-211 MS-301 |
| D29③ | 1 | MS-291 |
| D29④ | 1 | MS-289 |
| D29⑥ | 1 | MS-261 |
| D30⑤ | 3 | MS-213 MS-230 MS-243 |
| D31 | 3 | MS-223 MS-228 MS-245 |
| D31④ | 1 | PR-092 |
| D33 | 3 | MS-239 MS-240 MS-242 |
| D33② | 2 | MS-231 MS-232 |
| D33②/D5 | 1 | GT-055 |
| D35 | 1 | RQ-019 |
| D36 | 1 | SH-116 |
| D36③ | 1 | SH-106 |
| D36④ | 1 | SH-136 |
| D36⑤ | 1 | SH-102 |
| D36⑥ | 5 | SH-066 SH-090 SH-113 SH-114 RQ-007 |
| D37 | 8 | RQ-117 RQ-118 EV-094 EV-180 ST-059 ST-254* MS-334* MS-335 |
| D37③ | 1 | EV-178 |
| D38① | 2 | EV-153 EV-159 |
| D38②③ | 1 | EV-156 |
| D38④ | 2 | ST-200 ST-201 |
| D38⑤ | 1 | ST-209 |
| D38⑥ | 2 | RQ-083 ST-047 |
| D38⑦ | 3 | ST-245 ST-246 ST-247 |
| D38⑦/D26 | 1 | ST-243 |
| D38⑧ | 2 | RQ-107 ST-184 |
| D39① | 1 | RQ-040 |
| D39② | 2 | GT-100 GT-101 |
| D39③ | 2 | SH-147* GT-135 |
| D39④ | 3 | SH-159 GT-138 GT-140 |
| D39⑤ | 2 | RQ-154 MS-333 |
| D40① | 1 | RS-015 |
| D40①/D39① | 1 | RS-141 |
| D40② | 1 | RS-062 |
| D40③ | 5 | PR-135* PR-153 RS-078 RS-079 RS-080 |
| D40④ | 2 | RQ-069 EV-081 |
| D41 | 3 | RQ-085 RQ-086 RQ-087 |
| D42① | 1 | RQ-038 |
| D42② | 2 | RQ-023 RQ-039 |
| D42③ | 2 | RQ-042 MS-136 |
| D42④ | 1 | RQ-113 |
| D43 | 4 | GT-111 GT-112 GT-116 GT-117 |
| D44 | 2 | MS-100 MS-103 |
| D45② | 1 | MS-191 |
| D45③ | 1 | MS-207 |
| D45③/D3 | 1 | MS-210 |
| D45④ | 2 | MS-199 MS-206 |
| D45⑦ | 1 | MS-208 |
| D45⑨ | 1 | MS-212 |
| D46 | 1 | SH-158* |
| D47 | 1 | SH-069 |
| D47① | 1 | ST-026 |
| D47③ | 1 | ST-021 |
| D47④ | 1 | ST-027 |
| D48 | 2 | SH-194 MS-303 |
| D48③ | 2 | SH-211 ST-221* |
| D49 | 12 | SH-003 SH-006 SH-007 SH-008 SH-009 SH-010 SH-011 SH-012 SH-013 SH-014 SH-015 SH-029 |
| D50 | 29 | RQ-130 RQ-131 RQ-132 ST-034 ST-035 ST-036 ST-037 ST-038 MS-108 MS-109 MS-112 MS-115 MS-116 MS-117 MS-118 MS-119 MS-120 MS-121 MS-122 MS-123 MS-124 MS-125 MS-126 MS-127 MS-128 MS-129 MS-130 MS-131 MS-132 |
| D51① | 1 | MS-322* |
| D51①/D35 | 1 | SH-192 |
| D51② | 6 | SH-070 SH-120 SH-187 RQ-010* ST-116 MS-315 |
| D52 | 2 | SH-191 MS-072 |
| D52/D47⑥ | 1 | ST-020 |

带 * 的行备注已过期（所述功能后来已做），剩下的差异仍属该决定，建议顺手更新备注（✓ P0 已更新备注，仍为“部分”）：
- SH-147：备注过期：B21 已做 SSH 回退
- SH-150：备注过期：Create Mock Server 已由 D52 实现
- SH-158：备注过期：整机搜索 B22 已做
- RQ-010：备注过期：B23 已有 + 与右键菜单
- PR-135：备注过期：已是 codeedit 脚本编辑器；滚动记忆随 RQ-152
- ST-221：备注过期：Search Sidebar B23 已接
- ST-254：备注过期：一键替换已在 B20 做
- MS-322：备注过期：B23 已做 Unsaved Transient Requests
- MS-334：备注过期：B20 已做浮层动作

### 待补 Dn（Rust 独有或更严，没有决定记录）

这些不是缺功能，而是 Rust 多了 JS 没有的东西或更严的限制。建议 PM 合成一条新 Dn 请用户确认保留，之后按 B 处理；若用户要求对齐，再进 A。

| ID | 差异 |
|---|---|
| SH-057 | ✓ P0 改为已有：无后台索引，不需要旋转图标；建议改 已有 |
| PR-042 | Rust 独有操作选择器，需用户决定 |
| PR-043 | Rust 独有订阅传输 |
| PR-102 | ✓ P0 改为已有：缓存在磁盘而非 localStorage，等价；建议改 已有 |
| PR-133 | Rust 独有 Inline metadata 模式 |
| PR-147 | Rust 另有 tests 脚本组 |
| PR-152 | Rust 独有 Copy 按钮 |
| PR-173 | Rust 独有 Pre-request 页签 |
| PR-174 | Rust 独有握手锁定 |
| PR-204 | Rust 独有裁剪提示 |
| PR-212 | Rust 独有 Copy events/Latest N |
| EV-038 | Rust 独有 Deactivate 链接 |
| EV-074 | Rust 独有 Reload from disk |
| EV-141 | Rust 独有 .env 管理模态 |
| EV-170 | Rust 独有系统变量白名单 |
| ST-163 | Rust 额外 Save 按钮 |
| ST-202 | Rust 额外 SOCKS5H |
| GT-001 | Rust 额外主菜单/顶栏 Git 入口 |
| GT-065 | Rust 额外区域名与 Back |
| GT-095 | Rust 额外 Fetch 按钮 |
| GT-126 | Rust 额外 60 秒无响应超时 |
| GT-136 | ✓ P0 改为已有：弹窗中也可 Enter 提交，建议改 已有 |

## C 受阻

| ID | 受阻于 | 说明 |
|---|---|---|
| SH-018 | ICU | 完整 localeCompare 需 ICU 排序 crate |
| SH-050 | ICU | Intl.Collator 完整排序需 ICU crate |
| SH-096 | D3 | New App 依赖集合 App（网页内核） |
| SH-133 | npm | 代码输出需与 httpsnippet 逐字比对（无网络/npm） |
| RQ-058 | D3 | App 标签依赖集合 App（网页内核） |
| RQ-094 | crate | reqwest 连接池不能指定连接（NTLM 握手需底层 HTTP 客户端） |
| RQ-096 | crate | AWS SSO/assume-role/credential_process 需 AWS SDK |
| PR-081 | npm | 需与 fast-fuzzy 对照（无 npm）；可考虑改 已有 |
| PR-117 | faker | 随机值需 faker（无对应 crate） |
| RS-017 | rustls | rustls 不区分自签名与未知颁发者 |
| RS-022 | prettier | JavaScript 美化需 prettier |
| RS-094 | reqwest | reqwest 不暴露 DNS/TCP/TLS 阶段与证书 |
| MS-060 | npm | 需与 fast-fuzzy 对照（同 PR-081） |

注：PR-081、MS-060、SH-133 的实现已完成，只是无法与 npm 包（fast-fuzzy、httpsnippet）逐字对照；若接受“按算法实现、未对照”，可改为“已有”。

## 疑似标错

- 应为“已有”（核对后）：P0 的 20 行；另 SH-057（Rust 无后台索引，不需要旋转图标）、GT-136（弹窗里也能 Enter 提交，只是多了）、PR-102（磁盘缓存与 localStorage 等价）。
- 备注过期但仍为“部分”：RQ-005（单标签关闭已有 Save，只差文案）、RQ-010 / MS-322 / MS-329（B15/B23 已做）、RQ-105 / PR-130（Implicit 与 Additional Params 已有）、PR-135（已是 codeedit 脚本编辑器）、SH-147 / SH-150 / SH-158 / ST-221 / ST-254 / MS-334（功能后来已做，余差属 D39/D22/D46/D48/D37）、ST-039 / ST-095 / ST-056（“留 B7”已过期）。
- 没有发现应改为“缺失”的行。
