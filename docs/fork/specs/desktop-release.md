# 各平台安装包

状态：已实现（分支 `claude/switchable-dotenv-git-panel`），构建已在 GitHub Actions 上通过，还没有发布过 release

## 问题

上游的发布流程不在仓库里，仓库只有测试用的 workflow。fork 的功能要给别人用，得有能直接安装的包。

上游打包配置 `packages/bruno-electron/electron-builder-config.js` 写死了官方身份：`appId com.usebruno.app`、产品名 Bruno、Apple 签名身份和团队、公证脚本、Windows 发布者名、`bruno://` 协议。照用的话，装上会覆盖官方 Bruno、共用它的设置目录，还会被当成官方版本。

## 用法

发布一个版本：

```bash
git tag v2.0.0-fork.1
git push origin v2.0.0-fork.1
```

workflow `.github/workflows/release-desktop.yml` 会在 6 台机器上构建，全部通过后建一个 GitHub Release，附上安装包。版本号取 tag 去掉开头的 `v`。

只想试构建、不发布：在 GitHub 的 Actions 页面手动运行 **Release Desktop**。安装包作为 workflow artifact 上传，版本号用 `packages/bruno-electron/package.json` 里的值。手动运行要求 workflow 文件已经在默认分支上。

本地构建（当前平台）：

```bash
npm run build:web
node scripts/fork/build-desktop.js x64
```

产物在 `packages/bruno-electron/out/`。

### 产物

| 平台 | 构建机 | 文件 |
|---|---|---|
| Linux x64 / arm64 | `ubuntu-24.04` / `ubuntu-24.04-arm` | `.AppImage`、`.deb`、`.rpm` |
| Windows x64 / arm64 | `windows-latest` / `windows-11-arm` | `.exe`（NSIS 安装器，可选安装目录）、`.zip`（免安装版，解压后运行 `Bruno Fork.exe`） |
| macOS x64 / arm64 | `macos-15-intel` / `macos-15` | `.dmg`、`.zip` |

文件名：`bruno-fork_<版本>_<架构>_<系统>.<扩展名>`。

### 打开未签名的安装包

- macOS：第一次打开时右键点应用，选"打开"；或者执行 `xattr -dr com.apple.quarantine "/Applications/Bruno Fork.app"`
- Windows：SmartScreen 弹窗里点"更多信息"，再点"仍要运行"
- Linux：AppImage 要先 `chmod +x`。系统浏览器 OAuth 需要桌面环境能打开 `bruno-fork://`。直接运行 AppImage 时若提示缺少处理程序，可集成 AppImage 到桌面、安装 deb/rpm 包，或在 Preferences → General 关闭 “Use System Browser for OAuth2 Authorization” 使用内置浏览器。

## 决策

### 用 GitHub Actions，不用 GitLab CI

仓库在 GitHub 上且是公开仓库。GitHub 的托管构建机有 Linux、Windows、macOS 的 x64 和 arm64，公开仓库免费。GitLab CI 需要先把仓库镜像过去，而 GitLab.com 的 macOS 构建机要付费档。

### 只加新文件，不改上游配置

`electron-builder-config.fork.js` `require` 上游配置，只覆盖身份和签名字段，上游以后改打包目标会自动带过来。另一种做法是直接改上游配置，每次合并上游都可能冲突，而且官方构建和 fork 构建不能共存。

上游的 `scripts/build-electron.js` 出错只打日志、退出码还是 0，CI 发现不了失败，所以准备 `web` 目录的几步在 `scripts/fork/build-desktop.js` 里重写了一份。两处都有注释互相指向。

### 每个架构在自己的机器上构建

`@lydell/node-pty` 的预编译包由 npm 按当前机器的系统和架构挑选，只装一个。在 x64 机器上打 arm64 包，会把 x64 的 node-pty 打进去，arm64 用户的终端就不能用。所以每个 job 只构建自己机器的架构。

上游配置给每个目标都写了 `arch: ['x64', 'arm64']`，electron-builder 的 `--x64`/`--arm64` 参数不会缩小这个列表（第一次运行时每个 job 都把两个架构各打了一遍）。所以 `build-desktop.js` 通过环境变量 `BUILD_ARCH` 传架构，`electron-builder-config.fork.js` 把每个目标的 `arch` 改成只有这一个。

### 不重新编译原生模块

`npmRebuild: false`。打进应用的原生模块都有预编译文件：`native-reg` 自带 Windows 各架构的 N-API 预编译文件，在 macOS 和 Linux 上什么都不编译；`node-pty` 用按平台发布的预编译包。重新编译只会去 `www.electronjs.org` 下载 Electron 头文件，下载超时就让构建失败。

以后新增依赖时要检查：如果有带 `binding.gyp`、又没有预编译文件的原生模块，就得把重新编译打开。

### 身份

| 字段 | 值 | 原因 |
|---|---|---|
| `productName` | Bruno Fork | 应用名、安装目录 |
| `appId` | `io.github.elvinyao.bruno-fork` | macOS bundle id、Windows 卸载项 |
| `extraMetadata.name` / `productName` | `bruno-fork` / Bruno Fork | Electron 用它们命名设置目录（userData）；Linux 用 `name` 命名可执行文件和 deb/rpm 包。上游只在打包配置里写产品名，打进应用的 `package.json` 还是 `bruno`，不改就会和官方共用设置目录 |
| 协议 | `bruno-fork://` | 系统登记、启动参数和 OAuth 回调按打包后的包名选择协议。使用系统浏览器时需在 OAuth 服务端登记默认回调 `bruno-fork://app/oauth2/callback`，显式配置的回调地址优先。 |

代码里的 `@usebruno/*`、`.bru`、`bruno.json` 等内部名字不变。

### 签名

现在不签名：

- macOS：ad-hoc 签名（`identity: '-'`）。Apple 芯片的机器拒绝运行签名缺失或损坏的应用，ad-hoc 签名能让它运行，但仍然没有公证。关掉 hardened runtime，去掉写着上游团队的 `requirements`，不跑 `notarize.js`
- Windows：不签名，去掉上游的 `publisherName`
- 不出 macOS `.pkg`：未签名的 pkg 装不了

以后要签名，需要在仓库的 Actions secrets 里加：

- macOS：Developer ID Application 证书（`CSC_LINK` 填 base64 的 `.p12`，`CSC_KEY_PASSWORD`），公证用的 `APPLE_ID`、`APPLE_APP_SPECIFIC_PASSWORD`、`APPLE_TEAM_ID`；配置里把 `identity` 换成证书名，`notarize` 打开
- Windows：代码签名证书（`WIN_CSC_LINK`、`WIN_CSC_KEY_PASSWORD`），或者 Azure Trusted Signing

## 首次运行记录

用临时加在分支上的触发器跑的，只构建、不发布。

| 运行 | 结果 | 原因和修复 |
|---|---|---|
| 1（`47782263930`） | 5 个通过，Linux arm64 失败 | 每个 job 都把两个架构各打了一遍；arm64 机器打 x64 时编译 `native-reg` 用了 x64 的编译参数 `-m64`。修复：`BUILD_ARCH` |
| 2（`47785853722`） | Linux 两个、Windows 两个通过；macOS x64 失败；macOS arm64 没有开始 | macOS x64：重新编译时下载 Electron 头文件超时，修复：`npmRebuild: false`。macOS arm64：GitHub 提示 arm64 macOS 构建机容量不足，排队后没有分到机器 |
| 3（`47801134831`） | 6 个都通过 | 共 12 个安装包，每个 job 只打自己的架构；两个 macOS 应用的 ad-hoc 签名检查都通过。之后去掉了临时触发器 |

## 接线点

运行时从打包后的包名读取协议，启动注册、深链处理、OAuth 默认回调和界面提示共用该配置。接线点和上游打包依赖见 `docs/fork/UPSTREAM-SYNC.md`。

## 验收标准

| # | 标准 | 检查 |
|---|---|---|
| R1 | 解析后的配置里没有上游身份 | `cd packages/bruno-electron && node -e "const s=JSON.stringify(require('./electron-builder-config.fork.js')); console.log(['usebruno','Anoop','W7LPPWA48L','pkg','Bruno Software'].filter((b)=>s.includes(b)))"` 输出 `[]` |
| R2 | 打进应用的名字和版本是 fork 的 | 本地 `--dir` 构建后，`app.asar` 里 `package.json` 的 `name`、`productName`、`version` 是 `bruno-fork`、`Bruno Fork` 和 `RELEASE_VERSION` |
| R3 | 6 个构建 job 都通过 | 已验证：第 3 次运行（`47801134831`），见上面的首次运行记录 |
| R4 | release 里有 14 个文件 | 2 个 dmg、2 个 macOS zip、2 个 exe、2 个 Windows zip、2 个 AppImage、2 个 deb、2 个 rpm |
| R5 | macOS 应用的 ad-hoc 签名有效 | 已验证：第 3 次运行里 x64 和 arm64 的应用都是 `valid on disk` |

R1、R2 在本地验证过（Linux x64，用已安装的 Electron 做 `--dir` 构建）。R4 要等第一次推 tag。macOS arm64 构建机有时容量不足，job 会排队很久甚至分不到机器而被取消；遇到时重新运行即可。
