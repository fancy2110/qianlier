# Qianlier 0.3.1 候选版

0.3.0 的通用包已包含 arm64 和 x86_64。本次为 Apple 芯片提供体积更小的独立包，并修复通用包无法通过整包签名校验的问题。两种包来自同一份 arm64 构建，在 Apple 芯片上无需 Rosetta。

## 如何选择

| 文件 | 适用设备 |
|---|---|
| `Qianlier-0.3.1-macos-arm64.zip` | 「关于本机」显示 Apple M 系列芯片的 Mac |
| `Qianlier-0.3.1-macos-universal.zip` | Intel Mac，或需要在两种架构上共用的副本 |
| `Qianlier-0.3.1-linux-x86_64.tar.gz` | Linux x86_64，依赖系统图形库和 libpcap |
| `Qianlier-0.3.1-windows-x86_64.zip` | Windows x64，需兼容的 Npcap 运行环境 |

上表列出发行文件名。手动构建的 macOS 候选制品中包含两个 ZIP 和 `SHA256SUMS`，Linux 和 Windows 候选制品为独立可执行文件。解开 macOS 外层制品后，在该目录运行 `shasum -a 256 -c SHA256SUMS`，确认两项均为 OK，再单独解压所选 ZIP。两个 ZIP 里的应用都叫 `Qianlier.app`。

## 系统与安全限制

- 两个 macOS 包的最低系统声明均为 15.0。仍需在最低版本及 Intel 实机上验收。
- 整包使用 ad hoc 签名校验完整性，没有 Developer ID 签名或 Apple 公证。Gatekeeper 可能拒绝打开，请遵守系统提示。命令行版本检查、窗口启动和系统信任是三项独立检查。
- 公开包不含系统扩展，无法使用依赖该扩展的抓包功能。商店签名流程独立，不提供下载。
- 升级前退出旧版本，确认系统代理已恢复并备份设置和会话。首次验证建议使用独立测试账户。避免多个版本同时写入同一目录。
