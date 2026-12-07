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

每个功能合并进来时，把它改过的上游文件补到这张表里。

| 文件 | 功能 | 改了什么 |
|---|---|---|
| `.claude/CLAUDE.md` | Claude 配置 | "This repository is a fork" 一节；Quick Commands 和 Key Architecture 里的 e2e 路径改成 `e2e/`；"Detailed rules & references" 里列出 `software-design.md`、`ui-design.md`、`/adr`、`/state-machine-audit` |
| `.claude/README.md` | Claude 配置 | "What's inside" 表和 "Everyday use" 里加上 fork 的 rules 和 skills |
| `.claude/reference/architecture.md` | Claude 配置 | e2e 路径从 `tests/` 改成 `e2e/` |
| `.claude/rules/conventions.md` | Claude 配置 | `paths:` 里的 e2e 目录改成 `e2e/**/*` |
| `.claude/rules/testing.md` | Claude 配置 | `paths:` 和正文里的 e2e 路径改成 `e2e/` |
| `.claude/skills/code-review/SKILL.md` | Claude 配置 | e2e 路径改成 `e2e/` |
| `.claude/skills/code-review/reviewers/correctness.md`、`e2e-tests.md`、`security.md` | Claude 配置 | 同上 |
| `.claude/skills/write-e2e-test/SKILL.md` | Claude 配置 | 同上 |
| `packages/bruno-electron/src/store/process-env.js` | 可切换 .env | 新增 `dotEnvOverlayVars` 和 `setDotEnvOverlayVars`；`getProcessEnvVars` 最后展开叠加层 |
| `packages/bruno-electron/src/app/dotenv-watcher.js` | 可切换 .env | require `./dotenv-overlay`；集合文件的 add/change/unlink 发完 `main:dotenv-file-update` 后调用 `onCollectionDotEnvFile`；`addCollectionWatcher` 调用 `resetCollection`，`removeCollectionWatcher` 调用 `forgetCollection` |
| `packages/bruno-electron/src/index.js` | 可切换 .env | require 并调用 `registerDotEnvOverlayIpc(mainWindow)`，紧跟 `registerGitIpc` |
| `packages/bruno-app/src/components/RequestTabs/CollectionHeader/index.js` | 可切换 .env | import `DotEnvOverlaySelector`，放在集合分支的 `EnvironmentSelector` 前面 |
| `packages/bruno-cli/src/commands/run.js` | 可切换 .env | `--dotenv` 选项和示例；读完集合 `.env` 后调用 `readDotEnvOverlay` |
| `packages/bruno-electron/src/index.js` | Git 面板 | require 并调用 `registerGitPanelIpc()`，紧跟 `registerGitIpc` |
| `packages/bruno-app/src/components/RequestTabPanel/index.js` | Git 面板 | import `GitPanel`；`focusedTab.type === 'git'` 分支，放在 `openapi-sync` 之后 |
| `packages/bruno-app/src/components/RequestTabs/RequestTab/index.js` | Git 面板 | 特殊 tab 列表加 `'git'` |
| `packages/bruno-app/src/components/RequestTabs/RequestTab/SpecialTab.js` | Git 面板 | import `IconGitBranch`；`case 'git'` |
| `packages/bruno-app/src/components/Sidebar/Collections/Collection/CollectionRow/index.jsx` | Git 面板 | import `IconGitBranch`、`getGitPanelTab`；`openGitPanelTab`；菜单项 **Git**（id `git`） |
| `packages/bruno-app/src/components/Sidebar/Sections/CollectionsSection/index.js` | Git 面板 | import `IconGitBranch`、`addTab`、`getGitPanelTab`；非默认 workspace 的菜单项 **Git (workspace)**（id `workspace-git`） |
| `packages/bruno-app/src/utils/snapshot/index.js` | Git 面板 | import `getGitPanelTab`；`SINGLETON_TAB_TYPES` 加 `'git'`；按类型恢复 uid 时 `git` 用 `getGitPanelTab(collection.uid).uid` |
| `packages/bruno-electron/src/utils/filesystem.js` | 可切换 .env | `isValidDotEnvFilename` 上方一行注释，指向 CLI 的同一规则 |
| `packages/bruno-app/src/components/MockServer/MockConfirmModal/index.js` | Git 面板 | 新增 `footerLeft` 参数并传给 `Modal`（Git 面板的确认框复用它） |
| `scripts/build-electron.js` | 安装包发布 | `// Copy build` 注释加一句：到删 sourcemap 为止的步骤在 `scripts/fork/build-desktop.js` 里重复了一份，要一起改 |

### 安装包发布依赖的上游文件

`packages/bruno-electron/electron-builder-config.fork.js` 通过 `require('./electron-builder-config')` 继承上游的打包配置，只覆盖身份和签名字段（`appId`、`productName`、`extraMetadata.name`、协议、`artifactName`、签名、公证、`pkg` 目标）。合并上游后检查：

- 上游有没有改名或新增身份、签名相关的字段（例如新的签名配置、新的 `protocols` 位置、新的发布 `publish` 配置）
- `scripts/build-electron.js` 里准备 `web` 目录的步骤有没有变；变了就同步到 `scripts/fork/build-desktop.js`
- 再跑一次 `docs/fork/specs/desktop-release.md` 里的配置检查
