# Qianlier 0.3.0

桌面端迁移到 Rust 和 GPUI Kit。可以在 Proxy 中按关键字分组组合 AND / OR 条件，预览结果、保存筛选并撤销修改。底栏显示代理地址和网络服务，便于确认正在使用的端口。

- 在请求详情里编辑与重放请求，使用离线预览检查脚本，按需授权网络访问。
- 在 Capture 中筛选并查看数据包，区分原始长度和实际保留长度。分开管理设备配对、证书和隧道会话。
- 增加独立的 Mac App Store 签名验证流程，检查系统扩展、宿主和解包后的安装载荷。签名验证包不对外分发。

## 下载与验证

| 文件 | 平台和限制 |
|---|---|
| `Qianlier-0.3.0-macos-universal.zip` | macOS 15.0 及以上为构建目标，含 Apple 芯片和 Intel 两个架构。无 Developer ID 签名、无公证，系统可能阻止打开。未包含系统扩展，无法使用系统扩展抓包。 |
| `Qianlier-0.3.0-linux-x86_64.tar.gz` | 在 Ubuntu 22.04 构建的 x86_64 可执行文件，依赖系统图形库和 libpcap。 |
| `Qianlier-0.3.0-windows-x86_64.zip` | Windows x64 可执行文件，无 Authenticode 签名，需另备兼容的 Npcap 运行环境。 |

以上均为原生桌面程序，未提供安装程序。下载所需文件及 `SHA256SUMS`，将本地 SHA-256 与同名条目逐字核对。macOS 可用 `shasum -a 256`，Linux 可用 `sha256sum`，Windows PowerShell 可用 `Get-FileHash -Algorithm SHA256`。解压后可用 `qianlier-desktop --version` 核对版本。请遵守系统安全提示。

## 升级前

请退出旧版本、确认系统代理已恢复并备份设置和会话。避免两个版本同时写入同一数据目录。首次验证建议使用单独的测试账户。启动代理或抓包可能开启局域网网关，请仅在受信任且获授权的网络中使用。

本次验证覆盖构建、自动化测试及签名包完整性。尚未完成各平台图形界面实机验收、最低系统版本兼容性测试、系统扩展激活及沙箱内实际抓包测试。本次 GitHub 发布不涉及 Mac App Store 上架。
