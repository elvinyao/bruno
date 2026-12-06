# Git 面板

状态：已移植（分支 `claude/switchable-dotenv-git-panel`）
来源：[toomanyitem/hanuman](https://github.com/toomanyitem/hanuman) 提交 `3f2c5f4`，MIT。署名在根目录 `NOTICE`。

## 问题

上游开源版只有 Git 的只读部分（clone、查看差异等），提交、推送、拉取、分支、stash、冲突处理只在付费版里。团队用 Git 共享集合，每次都要切到终端或别的工具。

## 用法

- 集合菜单 → **Git**：打开这个集合所在仓库的 Git tab
- 集合区标题栏菜单 → **Git (workspace)**：打开 workspace 所在仓库（默认 workspace 不显示）
- Git tab 里可以：
  - 看改动（只列本集合目录下的文件，集合外已暂存的文件数量会提示），暂存、取消暂存、丢弃
  - 写提交信息并提交
  - fetch、pull（merge 或 rebase）、push；新分支第一次 push 自动设置 upstream
  - 新建、切换、删除分支；切换时有未提交改动可以先 stash
  - stash、apply、pop、drop
  - 冲突：逐个文件选"保留本地 / 使用远端 / 手工编辑"，然后 continue 或 abort
  - 管理 remote；按 host 保存 HTTPS token（加密保存，不回传给界面）
- 文件夹不是 Git 仓库时，可以在这里 `git init`
- 系统没装 git 时，显示上游的 `GitNotFoundModal`

## 设计

- `bruno-electron/src/utils/git-panel/`：基于上游已有依赖 `simple-git`
  - `repo.js`：非交互环境变量、每个仓库一把锁、路径和分支名校验、仓库配置不安全时拒绝带 token
  - `auth.js`：token 只走环境变量、只发往 https 或本机 http；URL 和报错脱敏
  - `status.js`、`changes.js`、`sync.js`、`branches.js`、`remotes.js`、`stash.js`、`conflicts.js`
- `bruno-electron/src/ipc/git-panel.js`：`renderer:git-panel:<action>`，27 个仓库操作和 3 个凭据操作。仓库操作只接受当前打开的集合根目录或打开过的 workspace（比较 realpath）
- `bruno-electron/src/store/git-credentials.js`：electron-store，每个 host 一个 token，用上游 `utils/encryption.js` 加密
- `bruno-app/src/components/GitPanel/`：界面，没有 Redux slice，只读 collections/workspaces 状态和 `app.gitVersion`，打开 tab 时用 `mountCollection` 确保集合已挂载

### 安全要求（移植时必须保留，每条都有测试）

| 要求 | 位置 | 测试 |
|---|---|---|
| `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`，服务器要凭据时立即失败而不是卡住 | `repo.js` | `sync-and-branches.test.js` "fails fast when the server asks for credentials" |
| `GIT_LITERAL_PATHSPECS=1`，带 `[...]` 的文件名不会匹配到别的文件 | `repo.js` | `working-tree.test.js` "paths are literal" |
| `GIT_OPTIONAL_LOCKS=0`，刷新状态时不抢 `index.lock` | `repo.js` | 无（环境变量常量）；同一仓库的命令串行由 `repo.test.js` "withRepoLock runs calls for the same repo in order" 覆盖 |
| token 走环境变量，不进 argv；只发往 https 或本机 http | `auth.js` | `repo.test.js` "credentialConfig ..."、"hostFromRemoteUrl ..." |
| 仓库本地配置里有 proxy、sslverify、CA、resolve 时拒绝带 token | `repo.js` | `sync-and-branches.test.js` "refuses to attach a token ..." |
| 报错和 remote 列表里的 token、密码脱敏 | `auth.js` | `repo.test.js` "scrubSecrets ..."、"redactUrl ..." |
| 网络命令 5 分钟无输出就超时 | `repo.js` | 无（超时值是常量） |
| 路径不能以 `-` 开头、不能含 `..`、不能是绝对路径、不能含反斜杠 | `repo.js` | `working-tree.test.js` "refuses paths outside the collection" |
| 写冲突结果时不跟随符号链接 | `conflicts.js` | `stash-and-conflicts.test.js` "refuses to write a conflict through a symlink" |
| IPC 只对打开的集合和 workspace 生效 | `ipc/git-panel.js` | `src/ipc/git-panel.spec.js` "runs only for open collections or workspaces" |
| token 加密保存、不回传 | `store/git-credentials.js` | `src/ipc/git-panel.spec.js` "credentials are stored encrypted and never returned" |

### 已接受的风险

带 token 的命令（fetch、pull、push）把 token 放在 git 进程的环境变量里，git 启动的子程序都能读到，包括仓库自己的 hook（`.git/hooks`、`core.hooksPath`）、`filter.*.smudge`、`core.fsmonitor`、`core.sshCommand`。这些设置不会随 clone 传播，只在别人直接拷贝过来的仓库目录里才可能存在；而这样的仓库在任何 git 命令下都能执行任意代码，token 只是其中一种损失。所以不额外禁用 hook，保留 git 的正常行为（用户自己的 pre-push hook 仍然生效）。

### 设计决策：保留 Hanuman 的模块，还是改用上游 `utils/git.js`

RESEARCH 第 4.1 节把这个问题留到了移植时决定。

- **方案 A：保留 Hanuman 的 `utils/git-panel/*`**（采用）。安全加固（非交互环境、token 只走环境变量、脱敏、仓库锁、路径校验）都在这套模块里，并且有针对真实 bare repo 的测试。只在 Hanuman 已经复用的地方用上游函数：`listStashes`、`getWorkingFileContentForVisualDiff`。上游合并时这些都是新文件，不会冲突。
- **方案 B：面板改用上游 `utils/git.js`**。上游这个文件约 1900 行，函数直接拼 `simple-git` 调用，没有统一的非交互环境、锁和路径校验。改用它要么把加固逻辑加进上游文件（变成很大的接线点，每次同步都可能冲突），要么在外面再包一层，等于重写 Hanuman 已有的东西。
- 代价：两套 Git 代码并存。上游以后如果开源同类功能，再评估是否切换。

### 和 Hanuman 的差异

- e2e 从 `tests/` 移到 `e2e/`；页面模块 `e2e/pages/git/git-panel.ts` 由 spec 直接 import，不经过 `e2e/pages/index.ts`，`gitPanel` 定位器也不并入 `buildCommonLocators`
- `ipc/git-panel.js` 通过 `collectionWatcher.getWatchedPaths()` 取打开的集合，不直接读 `watchers`
- `getGitPanelTab` 放在共享的 `utils/tabs/git-panel.js`；`git` tab 加进快照的单例 tab 类型（`utils/snapshot/index.js`），重启后恢复的 tab 沿用同一个 uid，再从侧栏打开 Git 不会多出一个 tab（Hanuman 有这个问题）
- 面板里的数据读取（diff、冲突、分支、token 列表）和集合挂载放进 `useGitQuery`、`useCollectionMount` 两个 hook；挂载失败时显示错误，不再循环重试
- 修了丢弃改动时第二个确认框（有未保存的请求）不弹出的问题
- 测试仓库在 clone 时设 `core.autocrlf=false`，Windows 上按字节比较的断言不受影响
- 写操作共用 `repo.js` 的 `runLocked`（找仓库、检查路径、加锁、转换错误），远程列表的打码共用 `auth.js` 的 `redactRemotes`；去掉了没人调用的 `createBranch` 起点参数
- 判断集合是否在仓库内时，Windows 路径（盘符或 UNC）不分大小写
- 确认框复用上游的 `components/MockServer/MockConfirmModal`（加了 `footerLeft`），不再自带一份；没有把它挪到共享目录，因为改名会让三处上游 import 在合并时冲突
- stash 输入框用 `ui/TextInput`
- e2e 页面模块里的动作只用 `waitFor` 同步，断言都在 spec 里；套件自带工作区数据（`e2e/tests/git-panel/fixtures`、`init-user-data`）和 git 辅助函数，不再借用 `collection/git` 的
- 没有带过来：Hanuman 的 CI job、`.gitignore` 的 `.omc/` 行、Hanuman 品牌

## 接线点

见 `docs/fork/UPSTREAM-SYNC.md` 中功能为"Git 面板"的行。

## 验收标准

| # | 标准 | 检查 |
|---|---|---|
| B1 | 仓库操作、分支、stash、冲突、凭据的单元测试通过 | `npm test --workspace=packages/bruno-electron -- git-panel`（需要系统 git） |
| B2 | 上表中标了测试的安全要求，测试都通过 | 同上 |
| B3 | 在应用里从 clone A 提交并 push，clone B pull 后看到改动 | `e2e/tests/git-panel/commit-push-pull.spec.ts` |
| B4 | 新建、切换分支，切换时 stash 未提交改动；stash 和 pop | `e2e/tests/git-panel/branch-and-stash.spec.ts` |
| B5 | pull 产生冲突，在应用里解决并 continue | `e2e/tests/git-panel/conflict.spec.ts` |
| B6 | workspace 的 Git tab；重启后恢复的 Git tab 能读仓库 | `e2e/tests/git-panel/workspace-and-restart.spec.ts` |
