# Qianlier 0.3.1 候选版

从 0.3.1 起，macOS 仅提供 Apple Silicon（arm64）原生应用，无需 Rosetta，不支持 Intel Mac。0.3.0 已包含 arm64，本次精简了下载内容，并修复应用签名未覆盖 Info.plist 的问题。

## 如何选择

| 文件 | 适用设备 |
|---|---|
| `Qianlier-0.3.1-macos-arm64.zip` | 「关于本机」显示 Apple M 系列芯片的 Mac |
| `Qianlier-0.3.1-linux-x86_64.tar.gz` | Linux x86_64，依赖系统图形库和 libpcap |
| `Qianlier-0.3.1-windows-x86_64.zip` | Windows x64，需兼容的 Npcap 运行环境 |

上表列出发行文件名。手动构建的 macOS 候选制品中包含一个 ZIP 和 `SHA256SUMS`，Linux 和 Windows 候选制品为独立可执行文件。解开 macOS 外层制品后，在该目录运行 `shasum -a 256 -c SHA256SUMS`，确认唯一的 arm64 条目为 OK，再解压 ZIP 得到 `Qianlier.app`。

## 系统与安全限制

- macOS 最低系统声明为 15.0。仍需在最低版本实机上验收。
- 整包使用 ad hoc 签名校验完整性，没有 Developer ID 签名或 Apple 公证。Gatekeeper 可能拒绝打开，请遵守系统提示。命令行版本检查、窗口启动和系统信任是三项独立检查。
- 公开包不含系统扩展，无法使用依赖该扩展的抓包功能。商店签名流程独立，不提供下载。
- 升级前退出旧版本，确认系统代理已恢复并备份设置和会话。首次验证建议使用独立测试账户。避免多个版本同时写入同一目录。
