# Fork 调研记录

> 调研日期：2026-12-06 · 本仓库基线：upstream `usebruno/bruno` 提交 `ae7ca56`（2026-12-05）
>
> 这份文档记录二次开发前的调研结论，供后续会话直接引用，不必重新调查。
> 每个功能动手前，在 `docs/fork/specs/` 写一份规格（完成标准 + 可运行的检查），再在新会话里实现。

## 1. 结论摘要

- 本仓库是 MIT 的开源版。**没有任何许可证校验、功能开关或 paywall**；官方付费功能在闭源构建里，不在这个仓库。
- 开源版里唯一和付费相关的代码是推广弹窗 `packages/bruno-app/src/components/Sidebar/GoldenEdition/`（带 PostHog 埋点）。
- 社区没有人把付费功能补齐。最接近的是 **Hanuman**（MIT，可移植代码）和 **narado**（AGPL，只能参考思路）。
- 上游开源版里已经有一批**写好但没有接线**的代码（见第 3 节），可以直接利用。

## 2. 许可证结论

| 项目 | 许可证 | 用法 |
|---|---|---|
| [toomanyitem/hanuman](https://github.com/toomanyitem/hanuman)（HEAD `3f2c5f4`，2026-10-26） | **MIT**。`license.md` 是 Bruno 的 MIT 原文；`NOTICE` 写明 `Copyright (c) 2026 toomanyitem`；所有包的 `package.json` 都标 MIT；README 的 "License & credits" 段也写 MIT | **可以移植代码**。移植时在仓库根目录 `NOTICE` 写明 "Portions © 2026 toomanyitem (Hanuman), MIT"，并保留 Bruno 的 `license.md` |
| [biprakanta/narado](https://github.com/biprakanta/narado)（HEAD `8425b33`，2026-11-18） | **AGPL-3.0-only**，另卖商业许可，贡献者签 CLA。只有来自 Bruno 原版的代码还是 MIT（`LICENSE-BRUNO.md`） | **只参考思路，不复制任何代码**。本地 clone 已经删除，避免误抄 |
| Bruno 官方付费版 | 闭源 | 不复制、不反编译，只依据公开文档 |

## 3. 上游开源版里已有、但没有接线的代码

| 代码 | 位置 | 现状 |
|---|---|---|
| Git 操作全集：stage/unstage/discard/commit、push/pull/fetch、分支、ahead/behind、冲突中止/继续、stash、文件历史、git graph、可视化 diff | `packages/bruno-electron/src/utils/git.js`（1902 行） | 只有 clone、远程 URL、远程分支、SSH key 这 4 个 IPC 在用（`ipc/git.js`）；其余函数**没有任何调用方** |
| Vault 客户端（node-vault 的替代实现） | `packages/bruno-requests/src/utils/node-vault.ts`，从包入口导出 `createVaultClient` | **没有调用方** |
| 环境的 `externalSecrets` 字段：`{ type, variables: [{ name, ...providerKeys }] }` | 类型 `bruno-schema-types/src/collection/environment.ts`；Yup `bruno-schema/src/collections/index.js`；`.bru` `bruno-lang/v2/src/{envToJson,jsonToEnv}.js`；`.yml` `bruno-filestore/src/formats/yml/{parse,stringify}Environment.ts` | 能完整读写文件，**运行时没有任何解析**。`bruno-converters` 没有处理这个字段 |
| Runner 的 `iterationData` 占位 | `packages/bruno-common/src/runner/types/index.ts`（`iterationData?: any; // todo - csv/json row data`） | 只是类型占位 |
| 环境继承 `extends`（`string \| string[]`） | `packages/bruno-common/src/utils/environment-inheritance.ts` | **已经在用**，见第 6 节 |

做 Secret Manager 时，`externalSecrets` 的格式要和官方保持一致，这样同一个集合在官方 Bruno 里也能打开。

## 4. Hanuman 移植地图

Hanuman 基于 upstream `dd0281d`（2026-10-19），比本仓库基线落后约 7 周。它自己的说明在其仓库的 `docs/UPSTREAM-SYNC.md` 和 `docs/superpowers/specs/2026-10-20-hanuman-design.md`（泰文）。

**路径要重新映射**：Hanuman 的 e2e 还在旧路径 `tests/`，本仓库已经迁到 `e2e/`：
`tests/<area>/` → `e2e/tests/<area>/`，`tests/utils/page/*` → `e2e/pages/*`。
另外，本仓库的约定是页面模块不经过 `e2e/pages/index.ts` 再导出（见 `docs/playwright-testing-guide.md`），Hanuman 的写法是经过 index 再导出，移植时要改。

### 4.1 Git 面板

新文件（可以整体复制）：
- `packages/bruno-electron/src/utils/git-panel/*`：auth、branches、changes、conflicts、remotes、repo、stash、status、sync，约 900 行，基于 `simple-git`，每个 repo 一次只跑一条命令
- `packages/bruno-electron/src/ipc/git-panel.js`：注册 `renderer:git-panel:*`，只接受当前打开的集合或 workspace 的路径
- `packages/bruno-electron/src/store/git-credentials.js`：每个 host 一个 token，用 `utils/encryption.js` 加密
- `packages/bruno-electron/tests/git-panel/*`：针对临时目录里真实 git repo 的测试
- `packages/bruno-app/src/components/GitPanel/*`：界面
- e2e：`tests/git-panel/*`、`tests/utils/page/git/git-panel.ts`（要改路径）

需要改的上游文件（只是接线点）：
- `bruno-electron/src/index.js`：在 `registerGitIpc` 之后调用 `registerGitPanelIpc()`
- `bruno-app/src/components/RequestTabPanel/index.js`：`focusedTab.type === 'git'` 分支
- `bruno-app/src/components/RequestTabs/RequestTab/index.js` 和 `SpecialTab.js`：`'git'` 特殊 tab
- `bruno-app/src/components/Sidebar/Collections/Collection/CollectionRow/index.jsx`：集合菜单加 **Git**
- `bruno-app/src/components/Sidebar/Sections/CollectionsSection/index.js`：**Git (workspace)** 菜单

安全细节，移植时不能丢：
- 不交互：设置 `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`
- `GIT_LITERAL_PATHSPECS=1`：文件名可能带 `[...]`
- 非零退出码一律当错误处理
- 报错信息里的 token 要脱敏
- 仓库本地 git config 里出现 proxy、sslverify、CA、resolve 这类设置时，拒绝带 token 访问

已决定：保留 Hanuman 自己的模块，不改用上游 `utils/git.js`，理由见 `docs/fork/specs/git-panel.md` 的设计决策。

### 4.2 数据驱动运行（CSV/JSON 每行一轮）

新文件：
- `bruno-common/src/runner/iteration-data/`：`parseIterationData`、`getIterationRow`、`resolveIterationCount`、runner 位置控制
- `bruno-common/src/runner/reports/`：JUnit 生成器（从 CLI 挪过来）、按 iteration 分组、离线 HTML 报告
- `bruno-js/src/iteration-data.js`：`bru.runner.iterationData` / `iteration` / `iterationCount`
- `bruno-electron/src/utils/{iteration-data,run-history}.js`、`store/iteration-data.js`、`ipc/data-driven.js`（`renderer:data-driven:*`）
- `bruno-app/src/components/RunnerResults/{IterationDataControls,RunHistory}/`、`hooks/{useIterationDataFile,useRunHistorySaver}/`
- 测试：`bruno-common/src/runner/iteration-data/index.spec.ts`、`bruno-js/tests/iteration-data.spec.js`、`bruno-electron/tests/iteration-data.spec.js`、`bruno-cli/tests/integration/run-iterations.spec.js`、converters 的 iteration-data 测试、e2e `tests/data-driven/*`

需要改的上游文件（这些文件上游最近也改过，必须**手工合并**，不能直接覆盖）：
- `bruno-js/src/bru.js`、`sandbox/quickjs/shims/bru.js`（QuickJS 桥接，漏了的话默认的安全模式下这些 API 会是 `undefined`）、`interpolate-string.js`、`runtime/{script,test,vars,assert}-runtime.js`
- `bruno-electron/src/ipc/network/index.js`（`iterationOptions`、`nextRunnerPosition`）、`ipc/network/interpolate-vars.js`
- `bruno-cli/src/commands/run.js`（`--iteration-data`、`--iteration-count`）、`runner/run-single-request.js`、`runner/interpolate-vars.js`、`reporters/{junit,html}.js`
- `bruno-converters` 里 Postman 互转（`pm.iterationData.*`、`pm.info.iteration*`）
- `bruno-app` 的 `slices/collections/{actions,index}.js`、`RunnerResults/index.jsx`、`providers/App/index.js`
- 新增依赖：`bruno-electron` 加 `xmlbuilder`；`bruno-common` 的 devDependency 加 `jsdom`

已知限制（沿用 Hanuman）：gRPC 和 WebSocket 不接收 CSV 里的值。

### 4.3 Hanuman 规划了、但没做的

Secret Manager、Socket.IO/MQTT、压测、完整 Mock Server、Monitor、离线 API 文档。可以参考它的设计文档第 6 节，但实现要我们自己写。

## 5. narado 的思路（只参考，不复制代码）

- 环境变量的值写成引用：`secret://<store>/<path>[#<field>]`，例如 `secret://vault/payments/staging#api_key`
- 只在**发送请求的那一刻**由主进程解析；保存环境时永远只写引用，真实值不落盘
- 解析结果只缓存在内存里，带 TTL（narado 默认 60 秒）；日志只记录引用、存储和结果，不记录值
- 取不到值时直接报错，不带空值把请求发出去
- narado 的已知风险：脚本可以读到解析后的值（比如 `bru.getEnvVar`），再通过请求发出去，打码拦不住

## 6. 环境变量现状（本仓库）

**数据来源和优先级**（从低到高，见 `bruno-electron/src/ipc/network/index.js` 的注释和 `interpolate-vars.js`）：
全局环境 < 集合变量 < 集合环境 < 文件夹变量 < 请求变量 < 运行时变量。
另外还有：`.env` 文件（通过 `{{process.env.X}}` 引用）、OAuth2 凭据、prompt 变量、本机加密的 secret 变量。

**选择与持久化**：
- 每个集合同时只能激活一个环境，记在 `collection.activeEnvironmentUid`
- 每个 workspace 同时只能激活一个全局环境
- 选择结果通过 UI 快照持久化（`middlewares/snapshot/serializeSnapshot.js`），不写进集合文件

**继承 `extends`**：
- 数据模型支持单个父环境或多个父环境（`string | string[]`）
- 解析发生在渲染进程：`resolveEnvironmentInheritance`（`@usebruno/common/utils`），然后把 `inheritedVariables` 随请求传给主进程，由 `getEnvVars` 合并（`bruno-electron/src/utils/collection.js`）
- CLI 走 `loadEnvironmentFromFile` 这条独立的路径（`bruno-cli/src/commands/run.js`）

**界面**：
- 选择器在 `bruno-app/src/components/Environments/EnvironmentSelector`，分 Collection 和 Global 两个 tab
- 编辑在 `EnvironmentSettings` 和 `WorkspaceHome/WorkspaceEnvironments`，一次只能编辑一个环境
- 环境可以设颜色；4.4.0 版加了多选和批量操作

**痛点假设**（采访前的猜测）：采访结论是认证类型不能随环境切换、只能整个集合一起切。先实现过一版“租户 + 凭据两级切换”（含 tab 级覆盖），**没有合并**，分支 `claude/pensive-pascal-dkkotm` 已于 2026-12-11 删除（最后提交 `f5dac0b1`）：用户确认不需要 tab 级覆盖后，改为更小的“可切换 .env 叠加”。那一版实现结果不对，2026-12-11 已整体撤回，原来的规格可在提交 `f713d1a8` 里找到。2026-12-12 按用户的说法重新做成“每个集合一次用一个 .env 文件，可切换”，见 `docs/fork/specs/active-dotenv.md`。
1. 只有一个维度，"阶段 × 身份/租户"只能建 N×M 个环境
2. 切换环境是整个集合一起切，没法按 tab 或按文件夹单独指定
3. 看不出 `{{x}}` 的最终值来自哪一层
4. 没有"变量 × 环境"的矩阵视图，看不出缺失和差异
5. secret 只有本机加密这一种

## 7. 其他社区项目（参考价值低）

| 项目 | 内容 |
|---|---|
| [AustralianRaven/rest-wolf](https://github.com/AustralianRaven/rest-wolf)（MIT） | 只加了 Azure Key Vault，作者不再维护 |
| [mithileshchellappan/max](https://github.com/mithileshchellappan/max) | 基于 Convex 的云端 workspace 和角色 |
| [phamr39/brunoman](https://github.com/phamr39/brunoman) | 导出 Postman、界面小改 |
| [rajesh-gsn/brunommerce](https://github.com/rajesh-gsn/brunommerce) | 电商、物流方向 |
| [Its-treason/bruno](https://github.com/Its-treason/bruno)（GPL-3.0） | 去遥测、换成 Monaco 编辑器 |
| [nuvemlabs/secrets-bridge](https://github.com/nuvemlabs/secrets-bridge) | 独立 CLI，从 Azure Key Vault 生成 `.bru` 环境文件 |

## 8. 路线与工作方式

| 顺序 | 功能 | 来源 | 可运行的检查 |
|---|---|---|---|
| 1 | 数据驱动运行 | 移植 Hanuman | 第 4.2 节的 jest 测试；e2e：3 行 CSV 跑出 3 轮，app 和 CLI 结果一致 |
| 2 | Git 面板 | 移植 Hanuman | `bruno-electron/tests/git-panel/*`（真实 bare repo）；e2e |
| 3 | 可切换 .env 文件（每个集合一次用一个，替换 `.env`） | 自己实现，2026-12-12 完成，规格见 `docs/fork/specs/active-dotenv.md`。取代 2026-12-11 撤回的叠加版（旧规格见提交 `f713d1a8`） | electron、app、CLI 的 jest 测试；e2e：Basic Auth 头随所选文件变化 |
| 4 | Secret Manager | 参考 narado 思路，自己实现 | 用假的 HTTP 层做单元测试；检查值不会落盘、不会出现在日志里 |
| 5 | 各平台安装包（未签名） | 自己实现，GitHub Actions，规格见 `docs/fork/specs/desktop-release.md` | 推一个 `v*` tag，6 个构建 job 都通过，release 里有 12 个安装包 |

明确不做：SSO/SCIM、许可证管理、私有集合仓库。这些都需要中心服务端。

每个功能的流程：

```
采访 → docs/fork/specs/<feature>.md（完成标准 + 检查命令）
     → 新会话，用 Plan Mode
     → 实现
     → 跑检查
     → 再开一个新会话，用 /code-review 对照规格审查
```
