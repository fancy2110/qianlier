# Qianlier — Traffic Inspector

Qianlier 的默认桌面应用使用 GPUI Kit，优先支持 macOS。入口为 `desktop/src/main.rs`，Cargo 包为 `qianlier-desktop`，共享后端包 `qianlier` 位于 `backend/`。代理和隧道协议仍由 `crates/` 提供。主模式为 Proxy 和 Capture。VPN 仅用于诊断。各面板、原生系统集成及签名版抓包能力须按同一候选版本验收。

## macOS 下载选择

[0.3.1 候选包说明](docs/release-0.3.1.zh.md) · [已发布版本](https://github.com/fancy2110/qianlier/releases)

在「关于本机」查看芯片。Apple 芯片（M 系列）优先选 `macos-arm64.zip`，Intel Mac 或需要两类 Mac 共用时选 `macos-universal.zip`。两种包都能在 Apple 芯片上原生运行，无需 Rosetta。0.3.0 的通用包已包含 arm64。

候选包以 macOS 15.0 为构建目标，仅做 ad hoc 签名，未经 Developer ID 签名或公证。系统可能阻止打开，请遵守安全提示。

## 开发、构建和运行

使用 Rust/Cargo 1.100.1 和带 macOS SDK 的 Xcode。验证构建以 macOS 15.0 为目标，尚未确认最低可运行系统及 Intel 支持。仓库锁定 GPUI Kit 1.1.0，默认后端为 gpui 0.3.0。原生启动无需 Node、Vite 或 WebView。

```bash
export MACOSX_DEPLOYMENT_TARGET=15.0
cargo run --locked -p qianlier-desktop            # 开发
cargo build --locked --release -p qianlier-desktop # 构建
cargo run --locked --release -p qianlier-desktop   # 运行
```

工作区默认成员是 `desktop`，构建产物为 `target/release/qianlier-desktop`。已安装 pnpm 时也可使用 `pnpm dev`、`pnpm build` 和 `pnpm start`。保留的 Svelte 预览单独使用 `pnpm dev:web`、`pnpm build:web` 和 `pnpm preview:web`。

首次验证使用专用测试账户。应用会读取用户设置、迁移旧数据并尝试恢复先前托管的系统代理。勿与旧宿主共用运行中的配置目录。完整会话持久化默认关闭，驱逐的 Proxy 详情默认可写入磁盘缓存，见[持久化政策](docs/persistence-policy.md)。

## 验证

完整验证保留 `src/` 的 Svelte 前端检查，另需 Python 3.9+、Node 22.13+、pnpm 11.21.0、rustfmt、clippy 和平台编译依赖。先缓存锁定的依赖。只在确认候选测试及回放均限制在回环地址的隔离环境运行网络测试。

```bash
pnpm install --frozen-lockfile
./scripts/verify_all.sh --tier 1
./scripts/verify_all.sh
```

[验证分层与证据](docs/verification-workflow.md) · [架构](docs/architecture.md) · [迁移边界](docs/gpui-migration.md) · [构建与发行](docs/release.md) · [规范索引](docs/README.md)

## 原生与旧版的边界

[宿主差异表](docs/gpui-migration.md#host-differences)列出当前入口、配置、验收和待批准的差异。原生窗口下限为 480×320，语言和明暗偏好单独保存。开启 Proxy 或 Capture 时，生产宿主仍会尝试启动局域网网关。仅回环环境请用[隔离测试](docs/verification-workflow.md#native-shell-and-rules)，不要在正式宿主上启用服务。

## 兼容与回退

浏览器预览及前端测试不能证明原生窗口可用。残留 `src-tauri/` 和移动插件不属于当前工作区，勿在本树运行旧打包或安装脚本。回退时先退出原生应用、核实代理已恢复、备份并验证数据副本，再使用单独构建的旧版 `6c10f6a`。签名 NE、移动端及跨平台安装包仍需单独验证。
