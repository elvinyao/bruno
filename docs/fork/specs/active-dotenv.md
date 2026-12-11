# 每个集合可切换的 .env 文件

状态：已实现（分支 `claude/switchable-dotenv-git-panel`）
来源：自己实现。取代 2026-12-11 撤回的“可切换 .env 叠加”（旧规格见提交 `f713d1a8`）

## 问题

集合的 Environments 设置里有 **.ENV FILES** 一节，能看到集合根目录下所有 `.env`、`.env.*` 文件，但上游只把 `.env` 读进 `{{process.env.X}}`。用户在几个 `.env.*` 文件里放同样的 key、不同的值（例如不同账号的用户名和密码），集合的 Auth 里用 `{{process.env.API_USER}}` 和 `{{process.env.API_PASS}}` 引用它们。想换账号时，只能手工改 `.env` 的内容。

## 用法

1. 在集合的 Environments 设置 → **.ENV FILES** 里新建 `.env.alice`、`.env.bob` 等文件，每个文件写同样的 key：
   ```
   API_USER=alice
   API_PASS=alice-pass
   ```
2. 集合设置 → **Auth**（例如 Basic Auth）的用户名写 `{{process.env.API_USER}}`，密码写 `{{process.env.API_PASS}}`。请求的 Auth 用 **Inherit**。
3. 换账号：
   - 集合标题栏里，环境选择器左边的钥匙按钮显示当前使用的文件，点开选另一个；或者
   - 在 **.ENV FILES** 列表里，把鼠标移到某个文件上，点 **Use**。当前使用的文件标着 **In use**。
4. 之后发出的请求都用这个文件里的值。
5. CLI：`bru run --dotenv .env.alice`（不写时用 `.env`）。

## 规则

| # | 规则 | 检查 |
|---|---|---|
| 1 | 每个集合同一时间只用一个文件，默认 `.env` | electron `tests/active-dotenv/active-dotenv.spec.js` "uses .env as upstream does until another file is picked" |
| 2 | 选了 `.env.<name>` 后，`{{process.env.X}}` 只读这个文件，不和 `.env` 合并（`.env` 里有、这个文件里没有的 key 不会出现） | electron "replaces .env with the picked file and tells the renderer"；CLI `tests/integration/active-dotenv.spec.js` "uses the named file instead of .env, without filling in its missing keys from .env" |
| 3 | 编辑当前文件后立即生效 | electron "follows edits to the file in use and keeps it in use when .env changes" |
| 4 | 当前文件被删掉时，集合不提供任何 `.env` 值，不会悄悄退回 `.env`；钥匙按钮变红，菜单里这个文件标 “(missing)”。文件恢复后自动重新生效 | electron "sends no account at all when the file in use is deleted, and resumes when it returns"；app `ActiveDotEnvSelector/index.spec.js` "shows the stored choice and turns red when that file is gone"；e2e 最后一步 |
| 5 | 选择只存在本机（electron-store `active-dotenv-files.json`，按集合路径），不写进集合、不进 Git；重启后保留 | electron "restores the choice after a restart, also when asked before the watcher reports"；e2e "The choice survives a restart" |
| 6 | 只接受集合根目录下存在的 `.env` 或 `.env.<name>`（`<name>` 只含字母、数字和 `._-`），其他名字报错，原来的选择不变 | electron "rejects names that are not a .env file of an open collection"；app "keeps the file in use and reports the error when the main process refuses the switch"；CLI "refuses a name that is not a .env file of the collection root"（退出码 10） |
| 7 | CLI `--dotenv` 指定的文件不存在时退出码 5 | CLI "exits non-zero and sends nothing when the file is missing" |
| 8 | 钥匙按钮总是显示，没有任何 `.env` 文件时显示灰色的 `.env` | app "stays visible with no .env file at all" |
| 9 | 端到端：Basic Auth 头随所选文件变化 | `e2e/tests/environments/active-dotenv/active-dotenv.spec.ts` |

workspace 级的 `.env` 不受影响，仍然按上游的顺序：系统环境变量 < workspace `.env` < 集合当前文件。

## 设计

- **主进程**
  - `bruno-electron/src/store/active-dotenv-files.js`：electron-store，按集合路径（posix）记文件名；选回 `.env` 时删掉记录
  - `bruno-electron/src/app/active-dotenv.js`：记下每个打开的集合根目录里各个 `.env*` 文件的内容（来自上游的 `dotenv-watcher`），算出当前文件的值，通过 `setActiveDotEnvVars` 覆盖集合的 `.env` 值，并向界面推送 `main:process-env-update` 和 `main:active-dotenv-update`
  - `bruno-electron/src/ipc/active-dotenv.js`：`renderer:active-dotenv:get`、`renderer:active-dotenv:set`
  - 上游 `store/process-env.js` 的 `getProcessEnvVars` 优先用覆盖值，所以所有发送路径（单个请求、Runner、OAuth2 等）都不用改
- **界面**
  - `hooks/useActiveDotEnvFile`：模块级缓存 + `useSyncExternalStore`，第一次用到某个集合时向主进程要当前文件，之后听 `main:active-dotenv-update`
  - `components/ActiveDotEnvSelector`：集合标题栏里的钥匙按钮和菜单，菜单末尾 **Manage .env files** 打开 Environments 设置
  - `components/DotEnvFileInUse`：.ENV FILES 列表里的 **In use** 标记和 **Use** 按钮
- **CLI**：`bruno-cli/src/utils/active-dotenv.js` 的 `resolveDotEnvPath`，`run.js` 用它代替写死的 `<collection>/.env`。上游已经用了 `--env-file`（指环境文件），所以这里叫 `--dotenv`

## 检查命令

```bash
npx jest packages/bruno-electron/tests/active-dotenv           # 在 packages/bruno-electron 下
npx jest src/components/ActiveDotEnvSelector                   # 在 packages/bruno-app 下
npx jest tests/integration/active-dotenv.spec.js               # 在 packages/bruno-cli 下
npx playwright test --project=default e2e/tests/environments/active-dotenv
```
