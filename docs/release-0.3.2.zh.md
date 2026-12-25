# Qianlier 0.3.2

## 代理与会话

- 启动成功时，旧的端口检查结果不会再触发“端口不可用”。若端口确实被占用，可从底栏展开错误详情，释放端口后重试。错误会保留到恢复成功。
- 启停键保持固定大小。方形图标表示停止服务。旁边的显示器图标控制系统代理，蓝色对勾表示已确认接管。悬停或键盘聚焦可查看状态和下一步操作。
- 会话工具栏按所在面板宽度排列。拖动分隔线时，搜索框会在单行和双行布局之间切换，保留输入、焦点和草稿。可在搜索框右侧查看最近方案或打开高级筛选。

## 下载与安装

升级前请退出旧版本，确认系统代理已恢复，并备份设置和会话。

| 文件 | 环境与用法 |
|---|---|
| `Qianlier_0.3.2_aarch64.dmg` | macOS 15.0 起，仅限 Apple 芯片。打开镜像，将带有千里耳图标的 Qianlier.app 拖到 Applications，弹出镜像。 |
| `Qianlier_aarch64.app.tar.gz` | 同一款原生 arm64 应用的压缩归档，适合手动解包。 |
| `Qianlier-0.3.2-linux-x86_64.tar.gz` | Linux x64，在 Ubuntu 22.04 构建。需兼容的系统图形库、XCB、xkbcommon、OpenSSL 3 与 libpcap。 |
| `Qianlier-0.3.2-windows-x86_64.zip` | Windows x64。需要 Npcap（wpcap.dll）与 Visual C++ 运行库。 |

macOS 不支持 Intel Mac。公开版不含系统扩展，无法使用依赖该扩展的抓包功能。请以 GitHub Release 中的 Developer ID 签名和 Apple 公证说明为准，遵守系统安全提示。

用 `SHA256SUMS-macos.txt` 校验 DMG 和应用归档，或用 `SHA256SUMS` 查找对应平台的文件。macOS 可运行 `shasum -a 256 文件名`，Linux 使用 `sha256sum 文件名`，Windows PowerShell 使用 `Get-FileHash -Algorithm SHA256 文件名`。请在安装前逐字核对摘要。
