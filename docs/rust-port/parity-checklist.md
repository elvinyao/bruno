# Bruno Native ↔ dotenv 版界面对照清单（总表）

目标：`native/`（Rust / egui 的 Bruno Native）复刻 `claude/switchable-dotenv-git-panel` 分支（下称 dotenv 版，JS/Electron）里的每一个按钮、标签页、输入框、菜单项和快捷键。

- 基准：dotenv 版 `f522d89`（`packages/` 与 rust-port 分支内容一致）
- Rust 起点：rust-port `67bcf2b`（Bruno Native 0.6.0）
- 盘点日期：2026-12-16，逐项读源码比对，不是估计

## 分区清单

每个文件是一张表：`ID | 区域/元素 | JS 来源 | 行为 | Rust 现状 | Rust 位置/备注`。状态只有三种：已有 / 部分 / 缺失。完成一项就把该行状态改掉，并在备注里写提交号。

| 分区 | 文件 | 行数 | 已有 | 部分 | 缺失 |
|---|---|---|---|---|---|
| 外壳、侧栏、菜单、快捷键 | [checklist/01-shell-sidebar.md](checklist/01-shell-sidebar.md) | 228 | 132 | 64 | 32 |
| HTTP 请求编辑 | [checklist/02-http-request.md](checklist/02-http-request.md) | 162 | 81 | 67 | 14 |
| GraphQL / gRPC / WebSocket / SSE | [checklist/03-protocols.md](checklist/03-protocols.md) | 213 | 157 | 56 | 0 |
| 响应面板、Runner、Devtools、Cookies | [checklist/04-response-runner.md](checklist/04-response-runner.md) | 212 | 152 | 48 | 12 |
| 环境、变量、.env | [checklist/05-environments.md](checklist/05-environments.md) | 180 | 145 | 35 | 0 |
| 集合设置、文件夹设置、偏好设置 | [checklist/06-settings.md](checklist/06-settings.md) | 254 | 182 | 46 | 26 |
| Git | [checklist/07-git.md](checklist/07-git.md) | 151 | 89 | 52 | 10 |
| 其他（导入导出、API Spec、Mock、AI 等） | [checklist/08-misc.md](checklist/08-misc.md) | 340 | 148 | 58 | 134 |
| **合计** | | **1740** | **1086** | **426** | **228** |

各分区文件末尾的 Notes 记录了 egui 难点和需要取舍的地方。

## 工作方式（多角色）

每批按同一流程走：

1. **PM**：从清单挑一组相关条目，写进下面的批次表，给出验收标准（对照 JS 行为）。
2. **Dev**：实现。不动 `main` 和 dotenv 分支，只提交到 `rust-port`，不 force push。
3. **QA**：为每个条目写单元/集成测试（egui 逻辑尽量抽成可测的纯函数或状态机），跑 `cargo test --workspace`，对照 JS 源码核对文案和行为。
4. **Review**：代码评审；有问题退回 Dev，改完再过 QA。
5. 通过后更新清单状态、本文件的进度记录，然后提交推送。

云端容器没有图形环境，无法截图或手动点界面；界面行为靠测试和代码对照验证。

## 批次计划

顺序先打基础（后面很多条目依赖的公共组件），再按使用频率推进。

| 批次 | 范围 | 主要条目 | 状态 |
|---|---|---|---|
| B0 | 清单与计划 | 本文件 + checklist/ | 完成 |
| B1 | 侧栏与标签页操作 | 公共 toast；侧栏集合/文件夹/请求右键菜单（New Request、New Folder、Clone、Rename、Delete、Show in Folder、Run、Settings、Copy path 等）及对应弹窗；请求标签右键菜单（Close、Close Others、Close to the Left/Right、Close Saved、Close All）；补齐 TRACE / CONNECT 方法 | 完成 |
| B2 | 请求数据模型补齐 | Docs 页签（Markdown 编辑/预览）、Tags、变量 dataType、请求 Settings 余项 | 完成 |
| B3 | 响应面板 | 格式/预览模式切换、JSON 美化、Headers/Timeline、保存/下载/清空、大响应提示、响应过滤 | 完成（Timeline、错误卡片、未解析变量移到后续批次） |
| B4 | 环境 | 改名、复制、颜色、Secret、导入/导出、全局环境 | 完成（Secret 值存储、变量侧栏与悬停提示待后续） |
| B5 | 集合设置 / 文件夹设置 | FolderSettings 全部页签、集合设置余项、Presets、Protobuf | 完成（Rich Text、AI、Share/Generate Docs、AWS/Digest/NTLM/WSSE/EdgeGrid 认证留到后续批次） |
| B6 | Runner 页面 | 页面形态、delay、tags 过滤、结果筛选、Run Again、Reset、详情面板 | 完成 |
| B7 | 共享代码编辑器 | 变量着色、`{{` 补全、悬停提示、查找替换、折叠、语法高亮 | B7a、B7b 完成；剩余（JS lint、悬停卡片编辑/跳转/添加到作用域、编辑器状态保存、多行单元格）在 B7c |
| B8 | 认证补齐 | Digest、NTLM、AWS SigV4、WSSE、EdgeGrid（UI + 引擎） | 完成（敏感字段提示见 RQ-116） |
| B9 | 偏好设置与主题 | Preferences 各页签、暗色/主题、快捷键页 | 完成（AI 页按 D2 不做；Cache 页 Rust 无对应缓存） |
| B10 | Git 补齐 | Stage/Unstage/Discard all、Clone、可视化 diff、强制删分支、焦点刷新 | 完成（SSH 回退、访问令牌留待后续） |
| B11 | 工具类 | Generate Code、Cookies 管理、Devtools 控制台/网络日志 | 完成（Cookies 只在本次运行中保留，是否存盘待用户决定；Terminal 页未做） |
| B12 | 导入导出 | Bruno/Postman/Insomnia/OpenAPI 导入，导出 | 完成（批量导入、Postman v3、cURL 导入留待后续） |
| B13 | 协议补齐 | GraphQL Docs/Query Builder、gRPC proto 管理、WS Settings 等 | 完成（gRPC/WS 的 Docs 页、OAuth2、多标签等少数项留待后续） |
| B14 | 多集合 / 工作区模型 | 侧栏同时挂多个集合、工作区管理、开始页 | 完成（导入导出工作区、移入工作区、删除工作区文件夹、欢迎弹窗等留待后续） |
| B15 | 剩余小项 | B15a：查找正则、明文密码提示等；B15b：工作区导入导出、工作区文档、删除到回收站、Move into Workspace、欢迎弹窗、打开集合弹窗拖放；B15c：新建集合（弹窗与侧栏行内创建）、示例集合、Choose folder 搜索、My computer 与 Locations、Install packages | B15a、B15b、B15c 完成（批量导入、Developer Mode 切换、整机搜索、编辑器 B7c 余项、gRPC/WS OAuth2、新建请求类型选择等留待后续） |

## 待用户决定

| # | 问题 | 当前默认做法 |
|---|---|---|
| D1 | Rust 一次只开一个集合，JS 侧栏同时挂多个集合和工作区（约 50 项依赖此） | 已被 D16 取代：B14a 起侧栏同时打开多个集合（每个集合各自的标签页、环境、Runner、Git、会话），工作区与开始页在 B14b |
| D2 | AI 助手、AI 侧栏、通知、GoldenEdition 依赖云端服务 | 暂不移植，清单保留并标注 |
| D3 | 需要网页内核的功能：集合 App、Swagger 预览、HTML/PDF 响应预览 | 改为用系统浏览器/默认程序打开 |
| D4 | 新增 Rust 依赖（如 JSONPath、语法高亮、表格组件） | 每批用到时先列出再加 |
| D5 | Rust 独有的安全/确认设计（上传文件授权、OAuth2 Review、Git 额外确认、子目录集合禁止 push 等） | 保留，不为对齐而删除 |
| D6 | Rust 遇到失败就停止 Runner，JS 默认跑完 | 对齐 JS |
| D8 | 有未保存改动时关闭标签：JS 静默保存，Rust 弹确认 | 保留 Rust 的确认（同 D5） |
| D9 | 跨源重定向：JS 只去掉 Authorization 等认证头，Rust 去掉全部自定义头（如 X-Api-Key） | 保留 Rust 的做法 |
| D10 | Secret 变量的值：JS 加密存本机，Rust 不存 | 保持现状：值只从 .env 或系统环境变量取（用户 2026-12-17 选定） |
| D7 | 代理/证书密码写入集合文件（JS 写明文到 bruno.json） | 保持 Rust 的本机覆盖做法 |
| D11 | Runner：Run Again 按上次运行的范围和延迟重跑；等待中的请求不计入 Passed；重新打开 Runner 页时保留选择（JS 会重新全选） | 保留 Rust 的做法 |
| D12 | Generate Code：JSON/GraphQL 正文里的变量值按 JSON 转义并保持原数值（JS 原样拼接，可能生成无效 JSON、或把大整数四舍五入） | 保留 Rust 的做法 |
| D13 | Cookies 只在本次运行中保留，不写入磁盘（JS 加密存盘） | 用户 2026-12-20 选定不保留 |
| D14 | 导出 ZIP 时不打包 .env 文件（JS 会一起打包） | 用户 2026-12-21 选定不打包；B15 起工作区导出 ZIP 同样不打包 .env / .env.*（并且不跟随符号链接） |
| D15 | gRPC 请求未指定 proto 文件时使用服务器反射（与 JS 一致），不再编译集合内全部 proto | 与 JS 一致 |
| D16 | 侧栏同时打开多个集合、工作区与开始页（B14） | 用户 2026-12-21 选定要做 |
| D17 | 正则查找用 Rust regex，不支持前瞻和反向引用（JS 支持）。Mock 规则的 matches/notMatches 先把 JS 正则（无 u 标志）转写：\d \w \b 只认 ASCII，\s 与 . 按 JS 的空白与行终止符，\p{L}、a{,3} 等按字面，[] / [^]、未知转义按原字符，(?i) 等内联标志按 JS 视为无效；仍不支持前瞻、后顾和反向引用（规则不成立），不区分大小写匹配依旧没有（JS 规则也不带标志） | Rust regex 不支持，保留 |
| D18 | Cookies 按集合分开保存（JS 所有集合共用一个 Cookie 罐） | 保留 Rust 的做法，用户可要求改为共用 |
| D19 | Open in Terminal：JS 打开内置 Devtools 终端，Rust 打开系统终端（macOS Terminal，Windows cmd，Linux $TERMINAL 或常见终端），文件夹只作工作目录传入，不经 shell；程序用完整路径（/usr/bin/open、%SystemRoot%\System32\cmd.exe），$TERMINAL 只接受绝对路径或在 PATH 的绝对目录中找到的程序名，相对路径不用 | 内置终端（RS-151）需新依赖，暂用系统终端 |
| D20 | 工作区列表、置顶、Recents 存在 Rust 的 preferences.json（JS 存 electron-store 与 sqlite）；默认工作区在 Rust 自己的配置目录（同 B4）；workspace.yml 与 JS 逐字节相同 | 保留 Rust 的做法 |
| D21 | 集合就是工作区文件夹本身时记为 "."（JS 记为空并丢掉该条） | 保留 Rust 的做法 |
| D22 | 删除工作区文件夹 / 删除集合：JS 工作区移到回收站、集合永久删除；Rust 两者都只移到回收站（Linux freedesktop 规范、macOS ~/.Trash，只在同一磁盘内移动，改名不覆盖已有项），跨盘或 Windows（无回收站接口、不新增依赖）在关闭任何东西之前就拒绝、文件夹保留，Windows 上 Delete 菜单项禁用；另外拒绝根目录、包含主目录或默认工作区的文件夹，以及有未保存内容的情况 | 保留 Rust 的做法（绝不永久删除用户文件夹） |
| D23 | Move into Workspace：JS 跨盘时复制后删除原文件夹，Rust 只在同一磁盘内改名、跨盘时拒绝并提示手动移动；集合就是工作区文件夹或包含它时不提供该菜单（JS 显示，移动时报错）；导入工作区 ZIP 先校验 workspace.yml 再写文件（JS 解压后才校验，失败时可能留下文件夹） | 保留 Rust 的做法 |
| D24 | 导出 ZIP 时跳过符号链接文件（JS 会读出链接指向的内容一起打包，可能带出集合外的文件） | 保留 Rust 的做法 |
| D25 | My computer：Rust 在应用内后台线程扫描（JS 用 utilityProcess 子进程），扫描范围同 buildScanLocations（默认位置、Documents/bruno、默认与已打开工作区、用户添加的目录），不提供 "Search my whole computer"，也不会出现 "Collection discovery isn’t available" 错误态；跳过的挂载点、云同步文件夹、包缓存与 32 层限制同 JS，但结果扫描完才显示，不检查仅云端占位文件，不读 Windows 注册表同步根 | 整机搜索与云端占位检查暂不做 |
| D26 | Install packages：Rust 没有脚本沙箱的 Developer Mode 设置，不显示 "Switch to Developer Mode" 按钮与安装后的 Safe Mode 提示；npm 只在用户点击 Install 后运行；运行中不能 Skip（JS 可让 npm 在后台继续），改为 Cancel，关闭弹窗或退出应用时结束 npm 及其子进程 | 保留，待有 Developer Mode 设置时补上 |
| D27 | Bulk Import：JS 转换失败的文件只记日志、该行一直没有状态图标；Rust 把它显示为失败行（"See error" 可看原因）并计入 "(x/n failed)" 与结束 toast；导入进行中不能关闭弹窗（同 Rust 单个导入，JS 可随时关闭，导入在后台继续）；导入的集合在全部结束后一次打开（JS 每个结束时打开），问题汇总 toast 也在全部结束后显示（JS 在转换后、写盘前）；WSDL 文件被跳过（Rust 无 WSDL 导入） | 保留 Rust 的做法：失败可见，避免关闭后后台写盘无人知晓 |
| D28 | 响应示例：①新建、改名、克隆、删除示例与示例页 Save 只改写文件里的示例块（.yml 为 `examples` 列表），请求标签里未保存的改动保持未保存、其文件基准随之更新；JS 用 saveRequest 把请求草稿一起写盘。②.bru 示例块里只含空白的行，JS 读取时保留块缩进（每存一次多两个空格），Rust 读取时同样去掉缩进，原样往返。③`mode:` 行决定正文模式，JS 让其后的每个正文块覆盖它（同时存有多种正文时读成最后一种）。④写不回的内容（值含换行、响应正文含 `'''` 等）拒绝保存并提示，JS 会写出读不回的文件；解析失败的示例原样保留、只读、可删除。⑤只有已保存的 HTTP 请求可存示例；Try 在新的未保存标签中立即发送，按钮无 loading。⑥.yml 中改动的标量按补丁器写成 JSON 引号（语义同 filestore），新增的 `examples` 追加在文件末尾。⑦存为示例时 XML/HTML 正文保存原文（JS 先格式化），二进制正文显示为 base64 文本、无媒体预览 | 保留 Rust 的做法：不丢未保存的请求改动、不写坏文件 |
| D29 | Mock Server：①文件、uid、v1 迁移与备份、端口检查、匹配规则、日志与 JS 相同，服务器同样只监听 127.0.0.1（JS 亦然，未暴露到局域网）；Rust 用自带的 HTTP/1.1 服务器（httparse，Cargo.lock 已有，不加 hyper server 特性以免新增 httpdate），按 Express 4 的行为作答（CORS、express.json 严格模式与 express.text、res.send 的 charset/ETag/304、X-Powered-By），不支持 HTTP/2；query 按 qs 6.15 解析（allowPrototypes，下标 <20 成数组、超出转对象、深度 5、1000 个参数，与 Node 输出逐条对照）；请求读取按 Node 22 实测：CRLF 行尾、只收 http.METHODS（小写或未知方法 400、CONNECT 直接断开）、请求目标只收可见 ASCII、头部计数（目标+名+值）满 16 KiB 或超过 1000 行 431、重复 Content-Length 与 CL+TE 400、chunked 须为最后一个编码、块大小溢出 400、块扩展超 16 KiB 413、trailer 计入头部上限、Expect: 100-continue 先答 100（其他 417）、headersTimeout 60 秒与 requestTimeout 300 秒后 408、空闲 keep-alive 5 秒；坏请求按 Node 回裸 400/408/413/431 并关闭连接；超过 10 MB（含 gzip/deflate 解压后）的正文按 Express 回 413 错误页（带 CORS）；没有合法 Content-Type 的正文不读、不限大小；不处理 Last-Modified 的 304；1xx 状态的 Mock 响应写出后立即关闭连接（Node 等 5 秒 keep-alive 超时）；错误页只有错误名与消息、没有调用栈。②没有 API Spec 功能：API Spec 来源可选但不能提交、Sync with Spec 禁用、Start 报 JS 的 "Selected API spec is not available…"。③Rust 没有标签栏：仪表盘与 Mock 响应页一次一个占据主区，右上 "×" 关闭（未保存时提示），重启后不恢复；退出应用时未保存的 Mock 响应计入未保存提示。④Open as New Request 在当前集合开未保存的新标签（JS 建临时请求文件）。⑤关闭集合或切换工作区不停止服务器（同 JS），切换期间别的工作区的服务器不在侧栏中显示（同 JS 只列当前工作区），但端口仍算被 Bruno 占用；切回后照常显示为运行中并可停止；切换时打开的 Mock 响应页（含未保存修改）随原工作区保留，切回后从侧栏再打开，退出时计入未保存提示；退出应用全部停止。⑥同步示例按文件名顺序遍历集合（JS 按集合排序）；路由表排序近似 localeCompare；Try 用 reqwest（不走代理） | 保留 Rust 的做法 |
| D30 | OpenAPI 同步：①配置格式与 JS 相同（bruno.json 的 openapi[0] / opencollection.yml 的 extensions.bruno.openapi，本地来源存为相对集合的 posix 路径，键顺序同 normalizeOpenApiSyncConfigs，specHash 为 JSON.stringify 的 md5），规范文件与 metadata.json 格式同 JS，但放在 Rust 自己的配置目录 specs/ 下，不与 JS 的 userData 共用（同 D20），两个应用各自记录上次同步的规范。②同步时只改请求文件中同步涉及的块（名称、方法、URL、参数、请求头、文档、当前 body 模式与 auth），其他块与非当前 body 模式的内容原样保留（JS 整个重写文件并丢掉非当前模式）；脚本、测试、断言、变量、设置照旧不动。③URL 获取不使用集合的代理、客户端证书与环境变量插值（JS 走集合的网络配置）。④YAML 规范的时间戳等标量按 serde_yaml 解析，个别值的 specHash 可能与 JS 的 js-yaml 不同（只会多报一次“有更新”）。⑤端点 diff 为按区逐行对比的简化视图；Spec Diff 为行级 Myers diff，超过 2000 处编辑整体视为变更；API Spec 标签为只读文本，没有 SpecViewer 的大纲面板。⑥“重置到规范”时恢复规范类型只看当前 auth 模式；扫描集合按文件名排序并跳过符号链接目录，gRPC/WebSocket 请求不参与同步。⑦API Spec 标签内容在打开或同步后读取，不监视规范文件。 | 保留 Rust 的做法 |
| D31 | 来源确认（JS 无此步）：①OpenAPI 同步：集合里写的本地规范路径必须是相对路径，且（跟随链接后）是集合内的普通文件，读取上限 100 MB；绝对、UNC、设备路径在碰磁盘前拒绝（"The spec file must be inside the collection…"）；只有在本应用里选过或输入过的文件（Connect、Connection Settings、导入时的 Check for Spec Updates）可在集合外，这一选择记在应用配置目录 specs/confirmed-sources.json，不写进集合。②集合自带的来源（URL 或文件）在本机确认一次前不获取：打开同步标签、Check for updates、API Spec 标签、轮询都只显示 "Fetch this collection's OpenAPI spec on this computer?" 与 "Allow and check"（JS 打开即获取、到期即轮询）；确认同样只记在本机。③规范 URL 最多跟随 5 次重定向，不从 https 降到 http，正文上限 100 MB。④gRPC：集合或请求里写的 proto 文件与 import 路径必须在集合内（跟随链接后），只有通过本应用 Browse 选过的可在集合外（记在 picked-proto-paths.json）；UNC 路径从不访问 | 保留：克隆来的集合不能让应用读集合外的文件或自动访问其写的 URL |
| D32 | Response 的 "Open in browser"：写出的 HTML 最前面加 CSP meta（script-src/object-src/frame-src/worker-src/form-action 均为 'none'），在用户浏览器里不运行响应中的脚本（JS 在 Electron webview 里预览） | 保留 |
| D33 | 写盘加固：①OpenAPI 同步改写已有文件时保留其中字面量的 OAuth2 密码/client secret（D5 只用于导入），合并结果为空时保留文件原值，写不出的项作为提示 toast 显示（JS 只记日志）。②集合中有未保存的请求标签（或 WS/gRPC 草稿）时，同步、Reset/Restore/Delete 等写操作暂不执行并提示保存（同 Git 的做法）。③每次扫描后，打开的标签以文件新内容为基准（请求未变时保留未保存改动，没有改动的标签重新读取）；保存时文件已被改动则询问 Reload / Overwrite / Cancel（JS 直接覆盖）。④ZIP 导入/导出对 .git 的判断不区分大小写，并包括 8.3 短名 GIT~1、末尾点/空格与 NTFS 流后缀。⑤Mock 文件与备份先写临时文件、fsync 后改名（链接被替换而不是写穿）；同步示例的扫描不跟随链接，跳过超过 16 MB 的文件，且在后台线程读取（读完前 Create/Sync 等待）。⑥preferences.json 写入前 fsync；读不出时另存为 preferences.json.bak 并提示，而不是直接用默认值覆盖。⑦同步生成的文件夹与文件名按 255 字节截断（JS 按字符） | 保留 Rust 的做法 |
| D34 | 保持与 JS 相同、不改：Mock 服务器的 CORS 为 *（前端开发调用 Mock 需要，且只监听 127.0.0.1，见 D29）；OAuth2 允许自定义 state（JS 同样，回调只接受与发出完全相同的 state） | 保持 JS 行为 |
| D35 | 关闭含从未保存请求的多个标签页时选 Save：JS 保存后也不关闭任何标签页；Rust 依次为每个从未保存的请求弹出选路径对话框（不卡界面），全部保存后关闭；任一对话框取消则不关闭任何标签页，已保存的保持打开且不再标为未保存 | 保留 Rust 的做法（少一次手动关闭），你可要求改回 JS 行为 |
| D36 | 侧栏（B19）：①拖放只在同一集合内移动或排序，拖到另一个集合的行上显示禁止光标并拒绝（JS 可跨集合移动，并在格式不同时转换文件）；搜索结果中不能拖动。②移动请求文件时先经原子写入复制到新位置再删除旧文件，文件夹整体改名；已打开的标签（含未保存改动）、WS/gRPC 页与文件夹设置页跟随新路径，不重读文件，扫描后按新文件重新定基（JS 关闭跨集合移动的标签）；文件夹设置页有未保存修改时拒绝移动该文件夹。③Ignore 时文件夹里有未保存的请求、WS/gRPC 页、示例或文件夹设置则拒绝并提示（JS 关闭标签、丢弃草稿）。④Clone Collection 不跟随链接；opencollection.yml 只改 info.name（以带引号的字符串写入），其余字节不变（JS 解析后重写整个文件）。⑤WS/gRPC 请求菜单的 Run 打开该请求页后连接（JS 在后台发送）。⑥只有请求标签有预览状态；响应存在标签上（JS 存在请求上），所以发送后预览标签转为常驻，带响应或正在发送的预览标签不被替换，重新打开的标签总是常驻；多选不包含示例行。⑦从别的文件夹拖来的项总写入排序后的 seq（JS 在它恰等于目标原 seq 时不写，文件留着旧 seq）；移动进行中，再次拖动、切换集合或工作区、退出都等待并提示（JS 无此限制） | 保留 Rust 的做法：不丢未保存的改动、不写出集合外的文件 |
| D37 | Secret（B20，按 D10）：Rust 的 "secret" = 值为 `{{process.env.NAME}}` 的环境/全局变量，值写在 .env（全局环境→工作区 .env，否则集合当前选中的 .env）。①敏感警告 "Mark as secret" 把值移入 .env 并改写变量，toast `"X" is moved to .env`（JS："X is moved to Secrets"）；②"Save as a secret variable" 表单的 "Save to" 只列环境/全局，名称默认空，保存 toast `Secret "X" created`；③悬停卡片 "Add to" 无 "Secret" 勾选；④环境表 secret 值不可显隐（无值）；⑤悬停卡片新变量按 Enter 保存；⑥.env 按变量名存值：目标 .env 已有同名且值不同的键时拒绝（toast / 表单错误 `"X" already exists in .env with a different value…`，不覆盖、不改名），值相同则直接复用；⑦写入在后台线程，先写 .env 再写环境文件，环境文件失败时把 .env 恢复原样（新建的 .env 删除）；⑧全局 secret 只写工作区 .env，没有工作区时拒绝（不写进某个集合的 .env）；⑨写入的 .env 未被 Git 忽略（`git check-ignore`）时 toast 警告；⑩dotenv 无法原样读回的值（如同时含 ' ` " 和 # 的值）拒绝写入，替换按 dotenv 解析出的整段赋值（多行引号值整体替换，保留 `export `、缩进、行尾注释和 BOM） | 保留；用户可要求改为 JS 的加密存本机（需 keyring，D10 已否决） |
| D38 | 变量侧栏与设置（B20）：①侧栏宽度、列宽、折叠状态只在本次运行内保留（JS 存 localStorage）；②无 "OAuth2" 分组；③全局环境的 "使用中" 判定只看当前集合；④System Proxy 面板只读环境变量与 Windows 注册表（Internet Settings、HKCU\Environment），不读 macOS scutil、Linux gsettings/KDE、netsh；Windows 上 "Last refreshed" 用 UTC；⑤PAC "Refetch" 清掉缓存，下次请求再下载（JS 立即重下）；⑥标准头名列表按 know-your-http-well 重建，未逐条核对；⑦JS 沙箱仍是 "Collection modules" 复选框，选择存本地偏好；⑧OAuth2 Implicit 用系统浏览器和本机回环回调（回环页把 URL fragment 转成查询再交给 Bruno Native），Callback URL 必须是 127.0.0.1/localhost 的 http 地址（JS 用自带窗口拦截任意回调地址） | 保留，用户可要求补齐 |
| D39 | B21：①Prompt 变量（{{?…}}）：不扫描客户端证书配置；变量值按名称顺序扫描（JS 按对象插入顺序），所以多个提示的先后可能不同；Runner、gRPC、WebSocket 不询问、原样保留（JS Runner 同样不问）。②Switch anyway 失败时显示 Rust 的 "Could not switch…"（JS 显示 Git 原始错误）；stash 后切换停止的提示在 Git 面板底部提示行，不是 toast。③SSH 回退：克隆用所选 key 并带 BatchMode=yes、StrictHostKeyChecking=yes、ConnectTimeout=30（未知主机与需口令的 key 要先在终端处理；JS 不加这些）；克隆仓库的 core.sshCommand 与 JS 相同，之后的 fetch/pull/push 发现 core.sshCommand 正是这种 key 命令时同样加上这三个选项（用户自己写的其他 core.sshCommand 原样交给 Git）；Windows 不提供（同 JS）。④打开集合弹窗的 Git 页：克隆进行中仍显示 Cancel（JS 隐藏底栏）；其他页在克隆时禁用，关闭弹窗或换页即停止克隆并删除半成品文件夹。⑤Set as variable：无 "Secret" 勾选（同 D37③）；"Add to" 列表里不能新建环境；覆盖判断只看名称当前生效的作用域；脚本编辑器里同样替换为 {{name}}（JS 替换为 bru.getRequestVar('name') 等访问器并处理字符串字面量），选区被 {{ }} 包着时不把外围括号并入（JS 并入）；写入请求变量时与 Bruno 相同：变量写进请求、替换选区后保存请求文件；响应正文暂不可用（RS-062，下一轮做） | 保留，用户可要求补齐 |

## 进度记录

| 日期 | 批次 | 提交 | 完成条目 | 测试 |
|---|---|---|---|---|
| 2026-12-16 | B0 | 4d985b3 | 清单 1740 项 | 基线 `cargo test --workspace` 全部通过 |
| 2026-12-17 | B1 | 21a00bb | 41 项：侧栏右键菜单与弹窗、标签右键菜单、未保存确认、toast、Cmd+Shift+W/T、TRACE/CONNECT | 350 通过、0 失败、2 忽略；clippy 0 警告；QA 新增 73 个测试，评审 11 条意见已全部处理 |
| 2026-12-17 | B2 | 9090f12 | 11 项改为已有、4 项部分：Docs 页签与 Markdown 预览、子标签计数/圆点、Tags、变量类型与排序、Expr 列、Forward Authorization on Redirect、可继承超时、Path 参数只读、密值显隐；.bru/.yml 读写 docs、tags、dataType | 441 通过、0 失败、3 忽略；clippy 0 警告；QA 新增 64 个测试，评审 7 条、QA 12 条意见处理完（D9 保留） |
| 2026-12-17 | B3 | 3834780 | 响应面板 62 项（已有 +48）：格式选择与预览开关、JSON/XML 树、语法着色、JSONPath 过滤、大响应提示、更多操作菜单、复制/下载/清空、Cmd/Ctrl+J 切换布局、取消请求、Tests 分组；HTML/PDF/音视频按 D3 用系统浏览器或默认程序打开 | 528 通过、0 失败、9 忽略（6 项为接受的差异）；clippy 0 警告；QA 新增 65 个测试，评审 2 个崩溃和 7 条应修意见全部修复 |
| 2026-12-17 | B4 | 1e9a133 | 环境 124 项（已有 29→128）：环境选择器搜索/颜色/空状态、设置页列表（搜索、行内新建与改名、多选、右键菜单、快捷键）、颜色选择器、继承、Variables/Secrets 页签、变量排序/列宽/类型、导入导出（Bruno/Postman）、.env 文件管理（表格/原文）、全局环境；Secret 值存储待用户决定 | 647 通过、0 失败、10 忽略；clippy 0 警告；QA 新增约 80 个测试，评审 5 条应修和 QA 21 处不一致已修复（CSS 颜色名为接受的差异） |
| 2026-12-17 | B5 | 17d9ee3 | 集合设置与文件夹设置：Overview、Docs、Headers（批量编辑、校验）、Vars（类型、Expr）、Auth（现有模式与继承来源）、Script/Tests、Presets、集合代理、客户端证书、HTTP/GraphQL 版本、Protobuf 文件与导入路径、文件夹设置全部页签（含未保存确认） | 727 通过、0 失败、10 忽略；clippy 0 警告；QA 新增 38 个测试，评审 1 个阻断问题与 8 条应修、QA 10 处问题全部修复 |
| 2026-12-18 | B6a | e09ffec | Runner 页面 39 项改为已有：运行配置面板（选择、拖动排序、全选/重置）、delay、Tags 包含/排除与 TagPicker、结果筛选与计数、Run Again、Reset、取消、详情面板、文件夹运行对话框；脚本报错计为失败；运行共享集合的运行时变量和 Cookie；D11 记录接受的差异 | 776 通过、0 失败、12 忽略；clippy 0 警告；QA 新增 31 个测试，评审 5 条应修与 QA 9 处问题全部修复（2 处按 D11 保留） |
| 2026-12-18 | B6b | 17b75ae | 18 项改为已有、4 项部分：响应与 Runner 的 Timeline（请求/响应头、重定向、代理信息、Body，按标签最多 100 条、32 MiB）、请求错误卡片（Node 风格错误码如 ECONNREFUSED、REQUEST_CANCELLED）、未解析变量提示（含脚本读取与 OAuth1 字段）；reqwest 拿不到 DNS/TCP/TLS 阶段，脚本错误无文件行号 | 841 通过、0 失败、13 忽略；clippy 0 警告；QA 新增 42 个测试，评审 1 个阻断（每帧整份复制）与 4 条应修、QA 10 处问题全部修复（动态变量 {{$random…}} 留到后续批次） |
| 2026-12-18 | B7a | e568970 | 共享代码编辑器：变量着色（有效/无效）、悬停卡片（显示并复制解析后的值）、`{{` 补全与 Ctrl+Space、查找替换（大小写、整词、全部替换）、行号；用于请求、脚本、测试、Docs、文件夹与集合设置；120 个动态变量 `{{$random…}}` 与 JS 列表一致；3 项改为已有、10 项改为部分 | 920 通过、0 失败、12 忽略；clippy 0 警告；QA 新增 47 个测试，评审 1 个阻断（中文文本悬停崩溃）与 6 条应修、QA 17 处问题全部修复 |
| 2026-12-19 | B7b | 17f3359 | 代码折叠（JSON/JS/GraphQL/XML，Ctrl/Cmd+Y/I）、Tab/Shift+Tab 缩进、Ctrl/Cmd+/ 注释切换（按 CodeMirror 行为）、JSON 语法检查、bru/req/res API 补全与说明面板；WS/gRPC 的 URL、消息、脚本、Headers/Metadata、Auth 字段改用共享编辑器（变量着色、悬停、补全）；8 项改为已有 | 979 通过、0 失败、12 忽略；clippy 0 警告；评审 2 个阻断（折叠后编辑崩溃）与 2 条应修全部修复；QA 新增 22 个测试（含随机编辑模糊测试），发现 4 处行为差异已修复 |
| 2026-12-19 | B8 | 5f3bdfc | 认证补齐：Digest（401 质询重试，MD5/SHA-256）、NTLM（v1/v2 握手，手写 MD4，同一连接完成）、AWS SigV4（含 Profile 静态凭据）、WSSE、Akamai EdgeGrid；请求、文件夹、集合三级与继承；.bru/.yml 读写；跨域重定向不再发送凭据（D9），Timeline 遮盖 NTLM 值；md-5、des、libc 从 Cargo.lock 已有版本改为直接依赖，未新增包；12 项改为已有 | 1081 通过、0 失败、12 忽略；clippy 0 警告；QA 新增 54 个测试，评审 4 条应修与 QA 8 处差异全部修复 |
| 2026-12-19 | B9 | 55e35be | 偏好设置窗口（General、Display/主题、Proxy、Keybindings 等页签，校验与保存同 JS）、22 套 JS 主题（由 tools/gen_palettes 从 JS 主题生成，颜色逐项一致）、跟随系统明暗、代码字体与字号、缩放、默认超时、自动保存、快捷键查看与编辑（冲突与保留键检查）；ab_glyph 从 Cargo.lock 已有版本改为直接依赖；63 项改为已有 | 1163 通过、0 失败、12 忽略；clippy 0 警告；QA 新增 28 个测试，评审 4 条应修与 QA 4 处问题全部修复（一个坏配置值不再清空整个文件，损坏字体不再导致启动崩溃） |
| 2026-12-20 | B10 | 83a78df | Git 面板：全部暂存/取消暂存/丢弃（只限集合目录，含符号链接，先恢复后删除同 JS）、Clone 对话框（URL 校验拒绝带凭据与危险传输方式、进度、取消、60 秒无响应超时）、请求可视化 diff、强制删除分支（确认框）、回到窗口时刷新；bruno-files、serde_json、serde_yaml_ng 改为 bruno-git 直接依赖，未新增包；44 项改为已有 | 1206 通过、0 失败、12 忽略；clippy 0 警告；QA 新增 25 个测试，评审 4 条应修与 QA 5 处问题全部修复 |
| 2026-12-20 | B11 | 145d663 | Generate Code（37 种语言，按 Bruno 构造 HAR、按 httpsnippet 3.0.10 输出；本机无 httpsnippet，未与真实输出逐字比对）、Cookies 管理（按域名列出、增改删、清空、搜索；只在本次运行中保留）、Devtools（Console 级别筛选与清空、脚本报错前的日志也保留、Network 列表与详情、Performance）；cookie、cookie_store 从 Cargo.lock 已有版本改为直接依赖；D12；33 项改为已有 | 1304 通过、0 失败、16 忽略；clippy 0 警告；QA 新增 35 个测试，评审 4 条应修（含 2 处输入导致崩溃）与 QA 11 处差异修复，4 处按 D12 保留 |
| 2026-12-21 | B12 | 6702621 | 导入：Bruno JSON、Postman v2.0/v2.1（含环境、pm.* 脚本按 JS 正则表转换）、Insomnia v4/v5、OpenAPI 3.x/Swagger 2（JSON/YAML），位置选择、粘贴导入；导出：Bruno/OpenCollection、Postman v2.1、ZIP；Generate Docs 用系统浏览器打开（D3）；1037 个 JS 转换结果对照用例，904+64 个一致，其余差异逐条记录；regex、mime_guess、flate2、crc32fast 从 Cargo.lock 已有版本改为直接依赖；D13；44 项改为已有 | 1367 通过、0 失败、16 忽略；clippy 0 警告；QA 新增约 80 个测试，评审 1 个阻断（大型 OpenAPI 悄悄丢请求）与 7 条应修、QA 6 处问题全部修复 |
| 2026-12-21 | B13a | 7ce8b8c | GraphQL：内省加载（沿用请求的认证/代理/证书）与从文件加载、Docs 浏览与搜索、Prettify（对照 prettier 3.8）；gRPC：方法搜索（fast-fuzzy 风格）、反射/proto 选择、示例消息（proto3 JSON 形式）、响应视图、复制 grpcurl；WS：Settings 页（超时、Keep Alive）与 .bru/.yml 读写；ZIP 导出不再打包 .env（D14）；D15；77 项改为已有 | 1443 通过、0 失败、16 忽略；clippy 0 警告；QA 新增 38 个测试，评审 6 条应修与 QA 19 处差异全部修复 |
| 2026-12-21 | B13b | 44b80c7 | cURL 粘贴与导入（移植 Bruno 解析，182 条真实命令对照）、GraphQL Query Builder、按 Schema 的补全/校验/悬停跳转、Schema 与 gRPC 方法缓存（按环境区分）、WS 消息展开与十六进制视图、SSE 事件展开、gRPC/WS Timeline、发送时自动连接、URL 变化时断开；46 项改为已有 | 1556 通过、0 失败、17 忽略；clippy 0 警告；QA 新增 50 个测试，评审 5 条应修（含长 cURL 粘贴卡死界面）与 QA 17 处差异修复，1 处因无法核对 hexy 保留忽略 |
| 2026-12-22 | B15a | 30d6e02 | 剩余小项：查找栏正则（按行匹配，同 CodeMirror）、明文密码提示（SensitiveFieldWarning）、断言运算符列与 .yml 描述读写、Body Prettify 与模式菜单（各模式保留各自正文）、从 URL 解析路径参数、自定义方法、Params 批量编辑、gRPC/WS Docs 页、自签名证书提示；D16、D17；26 项改为已有 | 1638 通过、0 失败、18 忽略；clippy 0 警告；QA 新增 40 个测试，评审 3 条应修与 QA 14 处差异修复，1 处按 D17 保留 |
| 2026-12-22 | B14a | d5c9af4 | 多集合：侧栏同时打开多个集合（展开/收起、搜索、排序、拖动排序、移除时处理未保存草稿、打开失败的集合可重试或移除），每个集合的标签、环境与 .env、运行时变量、Cookies、Runner、Git、设置页、WS/gRPC 互不干扰；后台集合继续接收响应、文件变化和自动保存；重启后恢复打开的集合，兼容旧的单集合配置；Git Clone 可一次打开多个集合；D1 由 D16 取代；D18 |  1690 通过、0 失败、18 忽略；clippy 0 警告；QA 新增 22 个测试（含随机切换测试），评审 7 条应修与 QA 6 处问题全部修复；每集合状态收进一个结构体，切换只需一次交换 |
| 2026-12-22 | B14b | 458a407 | 工作区：workspace.yml 读写与 JS 逐字节一致（只增删变动的集合，保留他人添加的条目），切换器、新建/改名/关闭/移除（有未保存内容时确认）、工作区概览、开始页、Open Collection 弹窗、最近打开与置顶、在终端中打开（D19）；全局环境与工作区 .env 跟随当前工作区，旧用户的全局环境自动迁移；Windows 路径前缀处理；D20、D21；修正 B14a 时 3 行缺列导致合计少算 3 项；44 项改为已有 | 1774 通过、0 失败、19 忽略；clippy 0 警告；QA 新增 39 个测试（含与 Bruno 自身 workspace-config.js 输出的逐字节对照），评审 2 个阻断与 5 条应修、QA 12 处问题修复，1 处按 D21 保留 |
| 2026-12-23 | B15b | 7d59ea5 | 工作区：导出 ZIP（与 JS 相同的无外层文件夹布局，D14 不含 .env）、导入 ZIP（Import Workspace 弹窗、拖放、导入集合页识别工作区 ZIP 后转交）、Overview 文档（查看/编辑/保存/放弃、空状态）、标题行 ⋯ 工作区操作菜单（含 Export、Delete）、删除工作区文件夹与删除集合（输入 delete 确认，只移到回收站，D22）、Move into Workspace（含草稿确认，D23）；WelcomeModal 四步（onboarding 标志同 JS 键名）；Open collection 弹窗拖放遮罩与提示条；19 项改为已有、3 项改为部分 | 1799 通过、0 失败、19 忽略；clippy 0 警告；fmt 通过；新增 25 个测试（wsops 14、app 11）；Cargo.lock 仍 577 个包，未新增依赖 |
| 2026-12-23 | B15c | b008017 | 新建集合：Create Collection 弹窗（Name、Location、Folder Name、Options › File Format，写盘与 renderer:create-collection 一致：bruno.json 同 JSON.stringify、opencollection.yml 按 yaml 包输出、DEFAULT_GITIGNORE、空目录复用/非空编号）、侧栏 + 与空状态的行内创建（"Untitled Collection" 自动编号、Enter/Escape/点击别处、Advanced options）、欢迎弹窗卡片、开始页与工作区概览入口；新用户示例集合（取自 bruno-electron/resources/data）；Choose folder 拖放区与多选目录后台搜索（移植 find-in-folders / walk / folder-results，拖入文件夹同样走搜索，提示动作 Import it / Open (as) workspace / Add to search locations）；My computer 页与 Locations 子页（D25）；Install packages 弹窗（只在点击后运行 node npm-cli.js，D26）；D25、D26；29 项改为已有、1 项改为部分 | 1946 通过、0 失败、26 忽略；clippy 0 警告；QA 新增约 40 个测试，评审 5 条应修全部修复（npm 超时或取消时结束整个进程组、zip 检查只读目录、跳过网络盘与云同步目录、读取登录 shell 的 PATH） |
| 2026-12-24 | B15d | 5b5028b | 批量导入（多文件转换、重名处理、失败行与 Error Details、结束时的问题提示与控制台日志）；gRPC/WS OAuth2（bru 与 yml，令牌放 header 或 query）、gRPC/WS 每条消息的测试结果；New Request 可选 gRPC 与 WebSocket，新建文件与 JS 字节一致；编辑器状态栏、表格拖动排序、Ctrl/Cmd+点击打开链接（跳过含 {{变量}} 的链接）；D27 | 2033 通过、0 失败、26 忽略；clippy 0 警告；QA 新增 39 个测试；评审无阻断，4 条应修与 QA 的 1 个严重问题（gRPC yml 改令牌位置存不了）全部修复；跳过 MS-098/320、EV-174/176/178、RQ-144/153 |
| 2026-12-25 | B16 | f60b161 | 响应示例：.bru/.yml examples 读写（只改示例块，其他字节不变）；侧边栏示例子行与菜单（重命名、复制、删除）；Create Example；示例标签页（标题、描述、请求与响应区、Edit Example、保存与取消、Try、Generate Code）；退出、关闭集合、切换工作区时提示未保存的示例；D28 | 2107 通过、0 失败、26 忽略；clippy 0 警告；QA 新增 34 个测试；评审 2 个阻断（损坏的示例被覆盖或误删、退出不提示）与 QA 的严重问题（超长 yml 示例后无法保存）全部修复；跳过 Mock Server 相关示例行 |
| 2026-12-26 | B17 | ec3f37c | Mock Server：侧栏分区与空状态、服务器行菜单（启停、重命名、复制、设置、删除）、仪表盘、设置（端口、主机、绑定集合、延迟）、按示例匹配并返回响应（方法、路径参数、查询、请求头规则，qs 解析与 JS 一致）、请求日志、端口占用等错误；只监听 127.0.0.1（与 JS 一致）；httparse 改为直接依赖（已在 Cargo.lock 中，包数不变）；D29 | 2238 通过、0 失败、26 忽略；clippy 0 警告；QA 新增 49 个测试；评审无阻断，7 条应修（超大或畸形请求可能崩溃或占满内存、切换工作区丢未保存的 Mock 响应等）与 23 处 JS 差异全部修复；API Spec 相关行未做 |
| 2026-12-27 | B18 + 评审修复 1 | 2b70246 | OpenAPI 同步（来源设置、检查更新、差异审阅、按项应用、规格标签页）；严格评审第 1 轮：OpenAPI 本地来源限制在集合内并读取设上限，首次读取或联网前需本机确认；同步不再清空已有 OAuth2 密码；ZIP 导入 .git 过滤不分大小写；Mock 示例扫描不跟随链接且移出界面线程；gRPC proto 路径限制在集合内；自身写文件后已打开的标签自动同步，保存冲突时可 Reload / Overwrite；Mock 文件和 preferences.json 原子写入；在浏览器打开的 HTML 预览禁止脚本；md-5 改为直接依赖（已在 Cargo.lock）；D30–D34 | 2328 通过、0 失败、26 忽略；clippy 0 警告；四路严格评审（架构、数据安全、安全、测试与清单）发现的 12 项安全与数据问题全部修复，各有回归测试 |
| 2026-12-27 | 评审修复 2+3 | 85e3d32 | 第 2 轮：所有写文件改走同一个原子写入模块（WS、gRPC 保存也有了 Windows 修复和过期处理），5 个 YAML 输出合成 1 个（与 js-yaml 一致），全局快捷键统一检查是否有弹窗，文件对话框、Mock 文件检查、下载、删除移出界面线程，锁中毒可恢复，集合切换的检查在发布版也生效，Import from URL 用带代理和证书设置的客户端；第 3 轮：Windows 发版改为 macOS、Windows、Linux 测试都通过后才做，CI 加 Linux 和 PR 触发、三个系统都编译发布版，固定 Rust 1.97.0；复核清单，71 行"已有"改为"部分"并写明差异；新增 native/README.md | 2359 通过、0 失败、26 忽略；clippy 0 警告 |
| 2026-12-27 | 冒烟测试 + CI 计时 | 56a9ae2 | 5 个驱动真实 App::update 的界面冒烟测试（发送并看响应、改 URL 后保存、切换环境、Runner、关闭未保存标签页的确认框）；修复：没有集合时启动、之后打开的集合环境选择器先显示 Global 而不是 Collection；计时上限按 BRUNO_TEST_TIME_SCALE 缩放（CI 为 4），两处固定睡眠改为等事件；Mock 服务器记录未答完的请求数。2367 个测试通过。 | 2367 通过、0 失败、26 忽略；clippy 0 警告 |
| 2026-12-27 | 新请求保存 + 发版条件 | e1653ff, 2460ce7 | 从未保存的请求在关闭标签页、Ctrl+S、移除集合、移动时选 Save，选路径对话框改到界面线程外，依次弹出，取消则不关闭（D35，RQ-019 改为部分）；Windows 版改为 Linux 和 Windows 测试通过即发布，macOS 照跑但不挡发布 | 2375 通过、0 失败、26 忽略；clippy 0 警告 |
| 2026-12-27 | B19 侧栏 | 8aef0e6 | 侧栏拖到 150 px 以下折叠、点击手柄展开、宽度 220–600 与折叠状态存入偏好、折叠手柄提示；搜索匹配数与命中高亮；空集合/空文件夹 "+ Add request"；预览标签（斜体，双击或编辑后常驻）；Clone Collection 弹窗与 Cmd/Ctrl+D；文件夹 Ignore（写 ignore 列表，扫描按其隐藏）；WS/gRPC 请求菜单 Run；Cmd/Ctrl/Shift 多选与批量菜单（Remove Selected、Collapse/Expand Selected、Delete）；拖放排序与移入文件夹（后台执行，打开的标签跟随新路径）、多选拖动、禁止光标；菜单顺序对齐 JS；D36；SH-069 跳过（不记录无效文件）；返修：排序与重新编号按 Bruno 算法并跳过 ignore 列表中的文件夹，Ignore 也检查 WS/gRPC/示例草稿，带响应的预览标签不被替换、发送后常驻，只有侧栏单击与新建/克隆请求以预览打开，移动进行中再拖动、切换集合或工作区、退出都等待，其他工作区里同一集合的标签跟随移动，打开取消时 Run 清除，对话框的 Escape 不再关闭侧栏搜索，高亮按 /giu 折叠大小写，“+ Add request”移到后台并使用未保存的预设 | 2429 通过、0 失败、26 忽略；clippy 0 警告（含 Windows/macOS 交叉检查）；QA 的 5 个 B19 忽略测试全部转为通过，返修新增 4 个测试 |
| 2026-12-28 | B20 环境与设置 | b90bd5d | 变量侧栏（Used in request / All variables、分组跳转、行内编辑与类型、Expand/显隐/复制/清空、ObjectView、未定义变量 "Add to"、运行期与 process.env 组）；悬停卡片名称跳转、行内改值、"Add to" 与行内新建环境；敏感字段警告与 "Mark as secret" / "Save as a secret variable"（D37：值写 .env，变量为 {{process.env.NAME}}）；环境表与集合/文件夹 Vars 拖拽重排；Overview 的 Share Collection / Generate Docs 行；请求/集合/文件夹 Headers 的标准头名与 MIME 补全；OAuth2 Implicit（系统浏览器 + 回环页，部分）；System Proxy 面板（环境变量 + Windows 注册表，Refresh、Last refreshed）与 PAC "Refetch"；JS 沙箱菜单标题并按集合保存选择（D38 记差异）；不做：Overview 加载进度/无效文件数/未加载请求卡片（扫描不解析整个文件）、Convert to YML（无 bru→yml 整体迁移）、Cache 页（无对应缓存）；返工：.env 写入按 dotenv 解析范围整段替换并读回校验，同名不同值拒绝（D37⑥–⑩），secret 与变量写入移到后台线程并在第二个文件失败时回滚 .env，全局 secret 无工作区时拒绝，.env 未被 Git 忽略时警告；拖拽排序整行移动（注释、注解、YAML 额外键随行）；Implicit 回调页清掉地址栏中的 token、忽略隐藏的 Token URL；敏感值在扫描/写入后重读；Esc 取消侧栏与悬停卡片编辑；表单与悬停编辑器挡住全局快捷键；`~b` 旁新增启用的 `b`；System Proxy 隐藏代理密码、用完整路径调 reg.exe；EV-082、EV-093 改为部分 | 1074 已有 / 417 部分 / 249 缺失 |
| 2026-12-28 | B21 Git、响应、Runner 与请求 | bf17af1 | Git：Switch anyway、stash 后切换失败的提示、子目录 Stash 提示、Git 快照核对、HTTPS 缺凭据时改用 SSH key 克隆（SSH 回退页）、打开集合弹窗 Git 页内嵌克隆表单与底栏；请求：发送前 Prompt 变量弹窗 "Input Required"、继承认证显示来源与只读字段、请求标签拖动排序、编辑器选中文本 "Set as variable"；GraphQL：Query 下方 Variables 折叠区与拖拽条；gRPC：响应错误卡片与图标；重复/过时行核对（RS-189、RQ-020、PR-021、RS-097）；跳过：Access tokens（D10）、内置终端（新依赖）、富文本 Docs、AI、App 视图（D3）、脚本错误位置（脚本引擎无此能力）；下一批：Runner skip/stopExecution（RS-015、RS-127）、响应文本 Set as variable（RS-062）；未做：面板折叠、请求状态页、File Mode、列宽拖动、继承请求头与默认头、OAuth2 附加参数；返工：Prompt 文字里的 `?` 不再截断 URL（路径参数、URL 编码时同样），路径参数中的 Prompt 也询问，被请求头覆盖的集合头不再询问；取消 Prompt 时保留上一次响应；SSH 回退克隆的仓库之后 fetch/pull/push 仍不交互；SSH 地址按 WHATWG URL 规范化，缺凭据原因在后面的行也能找到；Set as variable 真实右键可用、写入成功后才替换选区、请求作用域替换后保存、单行/多行输入框也提供、GraphQL/gRPC/WS 请求不提供；标签拖动改用 egui 拖放；gRPC 错误卡片按钩子分别标注；只有未跟踪文件时切分支不再确认；GT-135、GT-140 改为部分 | 已有 1086、部分 426、缺失 228 |
