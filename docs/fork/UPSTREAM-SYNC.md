# 同步上游 usebruno/bruno

本仓库是 [usebruno/bruno](https://github.com/usebruno/bruno) 的长期 fork。同步上游用 **merge**，不用 rebase，避免改写已经推送的历史。

## 步骤

```bash
git remote add upstream https://github.com/usebruno/bruno.git   # 只需执行一次
git fetch upstream main
git checkout -b chore/upstream-sync-$(date +%Y%m%d)
git merge upstream/main
npm i --legacy-peer-deps && npm run setup
npm test --workspace=packages/bruno-app
npm test --workspace=packages/bruno-electron
```

## 解决冲突的原则

- 先接受上游的版本，再把下表里列出的接线点加回去
- fork 的功能尽量放在新文件里，这样冲突只会出现在接线点上

## 我们改过的上游文件（接线点）

2026-12-11 同步上游 0bda5934 时，上游自己把 `.claude/` 里的 e2e 路径改成了 `e2e/`（#10103），fork 原来改这些路径的几行就不再是接线点，已从表里删掉。

每个功能合并进来时，把它改过的上游文件补到这张表里。

| 文件 | 功能 | 改了什么 |
|---|---|---|
| `.claude/CLAUDE.md` | Claude 配置 | "This repository is a fork" 一节；"Detailed rules & references" 里列出 `software-design.md`、`ui-design.md`、`/adr`、`/state-machine-audit` |
| `.claude/README.md` | Claude 配置 | "What's inside" 表和 "Everyday use" 里加上 fork 的 rules 和 skills |
| `packages/bruno-electron/src/index.js` | Git 面板 | require 并调用 `registerGitPanelIpc()`，紧跟 `registerGitIpc` |
| `packages/bruno-app/src/components/RequestTabPanel/index.js` | Git 面板 | import `GitPanel`；`focusedTab.type === 'git'` 分支，放在 `openapi-sync` 之后 |
| `packages/bruno-app/src/components/RequestTabs/RequestTab/index.js` | Git 面板 | 特殊 tab 列表加 `'git'` |
| `packages/bruno-app/src/components/RequestTabs/RequestTab/SpecialTab.js` | Git 面板 | import `IconGitBranch`；`case 'git'` |
| `packages/bruno-app/src/components/Sidebar/Collections/Collection/CollectionRow/index.jsx` | Git 面板 | import `IconGitBranch`、`getGitPanelTab`；`openGitPanelTab`；菜单项 **Git**（id `git`） |
| `packages/bruno-app/src/components/Sidebar/Sections/CollectionsSection/index.js` | Git 面板 | import `IconGitBranch`、`addTab`、`getGitPanelTab`；非默认 workspace 的菜单项 **Git (workspace)**（id `workspace-git`） |
| `packages/bruno-app/src/utils/snapshot/index.js` | Git 面板 | import `getGitPanelTab`；`SINGLETON_TAB_TYPES` 加 `'git'`；按类型恢复 uid 时 `git` 用 `getGitPanelTab(collection.uid).uid` |
| `packages/bruno-app/src/utils/snapshot/index.spec.js` | Git 面板 | `deserializeTab` 里加一条用例：恢复 Git tab 的 uid |
| `packages/bruno-app/src/components/MockServer/MockConfirmModal/index.js` | Git 面板 | 新增 `footerLeft` 参数并传给 `Modal`（Git 面板的确认框复用它） |
| `packages/bruno-electron/src/index.js` | 安装包发布 | 用 app-protocol 的 APP_PROTOCOL 注册应用协议和 Linux desktop 文件 |
| `packages/bruno-electron/src/utils/deeplink.js` | 安装包发布 | 按应用协议识别启动参数和回调 |
| `packages/bruno-electron/src/utils/oauth2.js` | 安装包发布 | 系统浏览器默认回调由 app-protocol 决定，授权和换取令牌共用回调地址 |
| `packages/bruno-electron/src/ipc/network/authorize-user-in-system-browser.js` | 安装包发布 | Linux 打开系统浏览器前检查 fork 协议是否有桌面处理程序 |
| `packages/bruno-electron/src/preload.js` | 安装包发布 | 暴露 systemBrowserCallbackUrl 给渲染端 |
| `packages/bruno-app/src/components/RequestPane/Auth/OAuth2/{AuthorizationCode,Implicit}/index.js` | 安装包发布 | 展示当前应用的系统浏览器回调地址 |
| `scripts/build-electron.js` | 安装包发布 | `// Copy build` 注释加一句：到删 sourcemap 为止的步骤在 `scripts/fork/build-desktop.js` 里重复了一份，要一起改 |
| `packages/bruno-cli/src/runner/prepare-request.js` | CLI query 参数 API key 修复 | 不再用 `new URL` 解析未插值的 URL 加 key，改成记下 `apiKeyAuthValueForQueryParams` |
| `packages/bruno-cli/src/runner/interpolate-vars.js` | CLI query 参数 API key 修复 | 插值 `apiKeyAuthValueForQueryParams` 的 key 和 value |
| `packages/bruno-cli/src/runner/run-single-request.js` | CLI query 参数 API key 修复 | URL 插值、补上协议并完成可选编码后，把 API key 设进 query 参数 |
| `packages/bruno-electron/src/app/collection-watcher.js` | 可切换 .env 文件 | 关闭集合时把 UID 传给 dotenv watcher，回归测试在同目录的 collection-watcher.spec.js |
| `packages/bruno-cli/tests/runner/prepare-request.spec.js`、`interpolate-vars.spec.js` | CLI query 参数 API key 修复 | 对应的用例调整和新增用例 |
| `packages/bruno-electron/src/store/process-env.js` | 可切换 .env 文件 | 新增 `activeDotEnvVars` 和 `setActiveDotEnvVars`；`getProcessEnvVars` 里集合那一层优先用 `activeDotEnvVars[collectionUid]` |
| `packages/bruno-electron/src/app/dotenv-watcher.js` | 可切换 .env 文件 | require `./active-dotenv`；集合 `.env*` 文件变化和删除后调用 `onCollectionDotEnvFile`；`addCollectionWatcher` 调用 `resetCollection`；`removeCollectionWatcher` 调用 `forgetCollection` |
| `packages/bruno-electron/src/index.js` | 可切换 .env 文件 | require 并调用 `registerActiveDotEnvIpc(mainWindow)`，紧跟 `registerGitPanelIpc()` |
| `packages/bruno-app/src/components/RequestTabs/CollectionHeader/index.js` | 可切换 .env 文件 | import `ActiveDotEnvSelector`；放在环境选择器左边（非 scratch 集合） |
| `packages/bruno-app/src/components/Environments/EnvironmentSettings/EnvironmentList/index.js` | 可切换 .env 文件 | import `DotEnvFileInUse`；.env Files 列表每行文件名后面加 `<DotEnvFileInUse>` |
| `packages/bruno-cli/src/commands/run.js` | 可切换 .env 文件 | `--dotenv` 选项和示例；`dotEnvPath` 改用 `resolveDotEnvPath(collectionPath, dotenv)`，出错时按它的退出码退出 |
| `packages/bruno-js/src/bru.js` | 忽略 bru.visualize | 末尾加空方法 `visualize()`（`@internal`），调用付费版可视化的脚本不再报错；回归测试在 `packages/bruno-js/tests/visualize.spec.js` |
| `packages/bruno-js/tests/script-api-parity.spec.js` | 忽略 bru.visualize | `visualize` 从 `SHIM_ONLY_MEMBERS` 移到新的 `NO_OP_MEMBERS` |

### 安装包发布依赖的上游文件

`packages/bruno-electron/electron-builder-config.fork.js` 通过 `require('./electron-builder-config')` 继承上游的打包配置，只覆盖身份和签名字段（`appId`、`productName`、`extraMetadata.name`、协议、`artifactName`、签名、公证、`pkg` 目标）。合并上游后检查：

- 上游有没有改名或新增身份、签名相关的字段（例如新的签名配置、新的 `protocols` 位置、新的发布 `publish` 配置）
- `scripts/build-electron.js` 里准备 `web` 目录的步骤有没有变；变了就同步到 `scripts/fork/build-desktop.js`
- 再跑一次 `docs/fork/specs/desktop-release.md` 里的配置检查
