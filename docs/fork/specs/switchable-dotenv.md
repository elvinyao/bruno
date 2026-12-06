# 可切换 .env 叠加

状态：已实现（分支 `claude/switchable-dotenv-git-panel`）

## 问题

同一个集合要用不同身份（不同的 token、账号、API key）调用同一套接口。上游已经读取集合根目录的 `.env`，并通过 `{{process.env.X}}` 和 `bru.getProcessEnv('X')` 使用它，但每次换身份只能手改 `.env`。

## 用法

1. 在集合根目录、`.env` 旁边放几个 `.env.<名字>` 文件，例如 `.env.alice`、`.env.bob`。和 `.env` 一样，它们应该写进 `.gitignore`。
2. 集合头部、环境选择器左边会出现一个下拉框（集合里没有 `.env.*` 文件时不显示）。选 `.env.alice`，这个文件就叠加在 `.env` 上：同名的键用 `.env.alice` 的值，其余的键还是 `.env` 的。选 **None** 回到只用 `.env`。
3. 选择按集合记住，重启后还在。被选的文件删掉后叠加暂时失效，文件回来后自动恢复。
4. CLI：`bru run --dotenv .env.alice`，含义相同。

base URL 这类"租户"差异继续用集合环境（环境选择器）切换，`.env` 叠加只负责身份和密钥。

### 用同一个开关切换认证方式

认证方式本身（Bearer、API key……）也可以跟着文件走。请求或集合的认证设为 No Auth，在集合的 pre-request 脚本里按变量设置请求头。这段脚本在默认的安全沙箱（QuickJS）里可以运行：

```js
const mode = bru.getProcessEnv('AUTH_MODE');
if (mode === 'bearer') {
  req.setHeader('Authorization', `Bearer ${bru.getProcessEnv('TOKEN')}`);
} else if (mode === 'apikey') {
  req.setHeader('X-Api-Key', bru.getProcessEnv('API_KEY'));
}
```

`.env` 写 `AUTH_MODE=bearer` 和 `TOKEN=...`，`.env.alice` 写 `AUTH_MODE=apikey` 和 `API_KEY=...`。

## 优先级

从低到高：系统环境变量 → 工作区 `.env` → 集合 `.env` → 选中的 `.env.<名字>`。没有选择时和上游完全一致。

## 设计

主进程拥有选择和叠加结果，渲染进程只显示下拉框，并通过已有的 `main:process-env-update` 收到合并后的值。

- `bruno-electron/src/app/dotenv-overlay.js`：记录 dotenv watcher 报告的每个 `.env*` 文件内容；算出叠加层，交给 `store/process-env.js`；需要时把 `{...集合 .env, ...叠加层}` 发给渲染进程，变量面板、代码生成、高亮看到的就是请求实际使用的值
- `bruno-electron/src/store/active-dotenv-files.js`：electron-store `active-dotenv-files.json`，按集合路径（posix 形式）保存所选文件名
- `bruno-electron/src/ipc/dotenv-overlay.js`：`renderer:dotenv-overlay:get(collectionPath)`、`renderer:dotenv-overlay:set(collectionPath, filename | null)`
- `bruno-app/src/components/DotEnvOverlaySelector/`：下拉框
- `bruno-cli/src/utils/dotenv-overlay.js`：`--dotenv`

因为 chokidar 在集合挂载时会为每个已有文件发一次 `add`，保存的选择在挂载和重启后自己恢复，不需要单独的挂载钩子。

### 设计决策

- **选择放在主进程，还是放在渲染进程的 Redux 里？** 放在 Redux 里需要新增 slice 字段、在每条发送路径（HTTP、GraphQL、Runner、gRPC、WebSocket、OAuth2、openapi-sync）把选择带过 IPC，或者在 `getProcessEnvVars` 之外再合并一次。放在主进程只需要在 `getProcessEnvVars` 里多展开一层，所有发送路径自动生效。选择主进程。
- **叠加还是替换？** 替换要求每个 `.env.<名字>` 复制 `.env` 的全部内容。叠加只写不同的键。用户选择叠加。
- **文件合法性怎么检查？** 只接受 watcher 报告过的 `.env.<名字>` 文件名，它们一定在集合根目录里，也就不需要再做路径穿越检查。
- **Tab 级覆盖**：不做。之前的"租户 + 凭据切换"实现（分支 `claude/pensive-pascal-dkkotm`，未合并）有 tab 级覆盖，代价是二十多个接线点。

### 已知的上游问题

`collection-watcher.js` 在移除集合 watcher 时调用 `dotEnvWatcher.removeCollectionWatcher(watchPath)`，没有传 uid，所以上游的集合 `.env` 变量和本功能的叠加层在关闭集合后都会留在内存里，直到集合重新打开时被覆盖。这不影响请求（关闭的集合不会发请求），本功能不修上游代码。

## 接线点

见 `docs/fork/UPSTREAM-SYNC.md` 中功能为"可切换 .env"的行。

## 验收标准

| # | 标准 | 检查 |
|---|---|---|
| A1 | 没有选择时，`getProcessEnvVars` 和上游一致，也不发额外的 IPC | `packages/bruno-electron/tests/dotenv-overlay/dotenv-overlay.spec.js` |
| A2 | 选择后同名键用所选文件的值，其余键保留 `.env` 的；渲染进程收到合并后的值；选 None 恢复 | 同上 |
| A3 | 所选文件或 `.env` 被修改后立即生效；所选文件被删除时叠加清空但选择保留，文件回来后恢复 | 同上 |
| A4 | 拒绝 `.env` 本身、不存在的文件、带路径的名字、未打开的集合 | 同上 |
| A5 | 重启后恢复选择 | 同上 |
| A6 | 下拉框只在有 `.env.*` 文件时显示，可以切换和取消 | `packages/bruno-app/src/components/DotEnvOverlaySelector/index.spec.js` |
| A7 | `bru run --dotenv .env.alice` 发送 alice 的值；不带参数和以前一样；文件不存在时退出码 5、不发请求；非法名字退出码 10 | `packages/bruno-cli/tests/integration/dotenv-overlay.spec.js` |
| A8 | 在应用里切换 alice → bob → None，请求头随之变化；重启后选择还在 | `e2e/tests/environments/dotenv-overlay/dotenv-overlay.spec.ts` |
| A9 | 认证方式切换的脚本在安全沙箱里可以运行 | 手工验证：CLI `--sandbox safe`，`.env` 发出 `Authorization: Bearer`，`--dotenv .env.alice` 发出 `X-Api-Key` |
