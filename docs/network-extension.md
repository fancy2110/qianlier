# macOS Network Extension System Capture

Qianlier 使用 macOS 的 **Network Extension**（`NEFilterPacketProvider`）实现系统级抓包，
替代直接访问 `/dev/bpf`（后者需要 root，普通应用会报
`Failed to start Capture agent: libpcap error: (cannot open BPF device) /dev/bpf0: Permission denied`）。

## 架构

```
┌─────────────────────────────────────────────────────────────┐
│  Qianlier.app (GPUI / Rust backend)                        │
│    service/ne_capture.rs — SystemExtensionCapture (NetAgent)│
│      · UnixListener 监听 /tmp/qianlier-packets.sock         │
│      · 读帧 → capture_parser::parse_ip_packet               │
│      · TrafficRecord::Capture(metadata.capture_source=…)    │
│    service/ne_activation.rs — 两步激活（见下）              │
└──────────────────────┬──────────────────────────────────────┘
                       │ Unix Domain Socket (/tmp)
┌──────────────────────┴──────────────────────────────────────┐
│  com.fancy2110.qianlier.ProxyProvider.systemextension (root)│
│    PacketCaptureProvider — NEFilterPacketProvider           │
│      · 被动观察，所有包返回 .allow                          │
│    FilterDataProvider — NEFilterDataProvider (no-op)        │
│    PacketSender — 有界队列 + UDS 连接推送                   │
└─────────────────────────────────────────────────────────────┘
```

### 帧格式（extension → app）

```
[direction: u8]
[timestamp_ms: i64 BE]
[interface_name: 32-byte NUL-padded UTF-8]
[captured_length: u32 BE]
[original_length: u32 BE]
[payload: captured_length bytes]
```

- `direction`: `0`=outbound, `1`=inbound, `2`=unknown
- `interface_name`: 例如 `en0`；未知时为全 0
- `captured_length`: 本帧实际携带的 payload 长度，上限 16 KiB
- `original_length`: provider 给出的原始 IP 包长度，大于 `captured_length` 时标记截断
- `payload`: `NEFilterPacketProvider` 提供的原始 **L3 IP 包**（IPv4/IPv6），
  不是 libpcap 的 L2 Ethernet 帧；Rust 端必须走 `parse_ip_packet`，不能走
  `parse_packet` 的 Ethernet 解析路径

若 `captured_length` 超过 16 KiB 或大于 `original_length`，接收端在读取载荷前
关闭该连接，丢弃同一连接上的后续帧。其他连接不受影响，监听器继续接受重连。

宿主停止抓包时会关闭监听器，系统过滤器可继续运行。扩展只在连接期间排队，断线后
丢弃该连接的剩余帧并重连，避免把停机期间的包带到下一次抓包。连接建立前的包不会补发。
若监听路径被其他监听器、文件或符号链接占用，启动失败。只有原套接字拒绝连接且
路径仍指向同一套接字时才清理残留。停止时也会核对路径，避免删除替换后的文件。

### 数据源选择

系统级抓包是 Capture 模式下的“虚拟设备”。GPUI 调用 `list_devices_with_warning`，
在 macOS 上将 libpcap 枚举错误与启动错误分开展示，枚举失败仍保留扩展项。列表首位是
`system-extension`（`system: true`），其余是真实 libpcap 网卡。GPUI 首次进入抓包页
只读取接口和扩展状态，需要显式选择接口。刷新按名称保留选择，接口消失时取消选择。
`start_capture` 识别该 name 后用
`CaptureStartOptions::system_extension()` 路由到 `SystemExtensionCapture`，
否则走 libpcap。两条路径共用 `service/capture_parser.rs`。

### GPUI 抓包与查看

- libpcap 采用包头时间戳，按实际链路类型解析 Ethernet、NULL、LOOP 或 RAW。
  未识别的类型保留 DLT 和原始字节。扩展沿用帧中毫秒时间。两条路径每包最多保留
  16 KiB，界面区分原长和实际保留长度。IPv4 非首片只解码到 IP 层，不推断端口。
- 服务先订阅再启动。工作线程退出时核对本次中继任务，避免旧事件影响后续启动。
  正常 EOF 或手动停止会结束生产、排空中继，再等待下游接收队列清空，成功后回到
  `Idle`。读取、监听或排空失败进入 `Failed`，可重新启动。下游等待最多 2 秒，
  超时报待交付条数。此期限不含驱动停止时间，队列清空也不能证明逐包落盘。
  中继无接收方和广播滞后造成的丢失计入累计值。
- TLS / QUIC 统计以显示过滤后的匹配包为准。只有非空且每包均标为 TLS、TLSv13、
  HTTPS 或 QUIC 时才显示 100%。空集或存在未分类包时显示横线，TCP、UDP 和端口
  均不足以确定加密状态。
- 普通接口可设置混杂模式和 libpcap 抓包过滤器（BPF，例如 `tcp port 443`）。
  启动时去掉表达式两端空白，留空表示不设过滤器。无效表达式或权限不足时，
  可修正后重新启动。后端离线 pcap 文件源也应用传入的 BPF。系统扩展不支持
  这两项，切换到它后隐藏控件并省略这两个参数。
- 显示过滤在 Inspector 中作用于已有摘要，不改变抓包范围。停止代理或抓包后才能重新配置。
  扩展的 `active` 表示已启用目标包过滤器。后端 `Running` 表示监听成功，仍需核实实际收帧。
- 若系统没有提供过滤器管理器，后端保留扩展项，返回 `available: false` 和
  `active: false`。界面禁用该项、清除失效的选择并提示检查应用签名与扩展。
  普通接口仍可手动选择。仅有 `active: false` 或缺少 `available` 时仍允许尝试授权。
- Inspector 用列表 ID 按需读取单包。详情使用每次选择的请求代次隔离展开状态与高亮。
  选择字段可定位到 Hex 和 ASCII，选择字节可展开并定位对应字段。未解码的字节仍可选择。
  偏移从收到的帧首字节开始，扩展帧以 IP 头起算。范围按实际收到的字节裁剪。
  “复制 Hex”复制整包已收到的字节，按原顺序用空格分隔，不含偏移或 ASCII。

## 后端命令

| Command / Event | 方向 | 说明 |
|---|---|---|
| `list_devices_with_warning` | app → backend | 返回设备列表与可选警示。macOS 首位为 `system-extension` 虚拟设备（带 `system`、`active` 及可选的 `available`）。仅宿主明确不支持时返回 `available: false`。未激活、查询超时或字段缺省时仍允许尝试授权。 |
| `activate_system_capture` | app → backend | 两步激活系统扩展；首次会弹系统授权，主线程执行 |
| `get_system_capture_status` | app → backend | 主线程加载偏好，核对启用状态、包过滤开关及 provider ID |
| `start_capture { device: "system-extension" }` | app → backend | 必要时执行两步激活，然后绑定 `/tmp` UDS 接收扩展帧 |

GPUI 独立宿主显式链接 `NetworkExtension.framework`，供运行时按名称查找过滤器类。
仅在用户选择系统扩展并启动时调用 `start_capture`。加载偏好后，只有
`isEnabled`、`filterPackets` 均为真且 `filterPacketProviderBundleIdentifier` 为
`com.fancy2110.qianlier.ProxyProvider` 时才跳过激活。授权被拒或超时时，
查看页面错误提示，在系统设置中检查授权后重试。

## 激活流程（两步）

System Extension 激活必须分两步，缺一不可：

1. **`OSSystemExtensionRequest`** —— 注册 `.systemextension` bundle，首次激活弹出系统授权对话框；
   版本升级触发替换回调 `request:actionForReplacingExtension:withExtension:`。
   只有 `Completed` 才进入第二步。若返回 `WillCompleteAfterReboot`，须重启后再开始抓包。
2. **`NEFilterManager`** —— `loadFromPreferences` → `enabled=true` + `filterPackets=true`
   + `filterPacketProviderBundleIdentifier` → `saveToPreferences`，系统才会启动 provider。

单独 `NEFilterManager.saveToPreferences` 不会注册 System Extension（报 `NEAgentErrorDomain` code 2）。

## 关键陷阱（务必遵守）

1. **socket 必须在 `/tmp`，不能用 App Group 容器**：System Extension 以 **root** 运行，其
   `containerURL(forSecurityApplicationGroupIdentifier:)` 解析到
   `/var/root/Library/Group Containers/…`，而主 app（用户身份）解析到
   `~/Library/Group Containers/…`。路径不一致会导致扩展永远连不上监听 socket。UDS 固定
   `/tmp/qianlier-packets.sock`。
2. **`NEMachServiceName` 必须以 App Group 为前缀**：否则 sysextd category 验证失败
   （`NetworkExtensionErrorDomain` code 6）。值为
   `group.com.fancy2110.qianlier.<extension-bundle-id>`。
3. **`NEProviderClasses` 必须同时含 `filter-data` 和 `filter-packet`**：Content Filter 主
   category 是 `filter-data`，`filter-packet` 是附加；只有 packet provider 会报
   `OSSystemExtensionErrorDomain` code 9。
4. **扩展 bundle id 必须以容器 App bundle id 为前缀**：App 是 `com.fancy2110.qianlier`，
   扩展为 `com.fancy2110.qianlier.ProxyProvider`。
5. **改扩展必须 bump 版本号**：sysextd 用 `CFBundleVersion` / `CFBundleShortVersionString`
   决定是否替换；二进制变了但版本不变不会重新加载。改 `build-nepacket-extension.sh` 的
   `QIANLIER_VERSION` / `QIANLIER_BUILD_NUMBER`（独立扩展脚本默认 build 4）。
6. **delegate 必须实现全部 4 个回调**：`didFinishWithResult`、`didFailWithError`、
   `requestNeedsUserApproval`、`actionForReplacingExtension`。缺后两个会在授权/替换时
   `unrecognized selector` 崩溃。
7. **`NEFilterManager` 只能在主线程访问**：后台线程调用会抛 ObjC 异常导致进程 abort；
   查询状态必须先在主线程执行 `loadFromPreferences(completionHandler:)`，完成回调中再读取
   `isEnabled`，不能直接读新进程里尚未加载的 `sharedManager.isEnabled`。

## 构建

### 原生 GPUI 验证

[手动 MAS 验证](release.md#mac-app-store-signing-validation) 用 Rust 构建 GPUI 宿主，
直接用 Swift 编译此处的两个 provider，放入 `Contents/Library/SystemExtensions/`
下的 `com.fancy2110.qianlier.ProxyProvider.systemextension`（SYSX）。两个签名均启用
App Sandbox、`group.com.fancy2110.qianlier` 和 `content-filter-provider`。
仅宿主请求安装权限。Developer ID 渠道使用 `content-filter-provider-systemextension`，
由 `verify_macos.py --check-ne` 单独检查。打包通过不能证明沙箱内的 /tmp 通信或激活可用。

### 历史宿主

下列脚本与签名示例适用于旧 Tauri 宿主。GPUI 单独运行的裸二进制只能验证普通界面，
系统抓包需另行验证已签名、嵌入扩展的 GPUI 应用包。

### 快速本机调试

在仓库根目录执行：

```bash
./src-tauri/build-macos.sh
```

默认流程会一次完成：

1. 编译并签名 `.systemextension`；
2. 执行 `cargo tauri build --debug --bundles app`；
3. 把扩展嵌入 `Qianlier.app/Contents/Library/SystemExtensions`；
4. 嵌入 container app 与 extension provisioning profiles，并重签外层 app；
5. 校验签名与 entitlement；
6. 退出旧进程、替换 `/Applications/Qianlier.app` 并启动新 app。

Debug 构建默认跳过 Apple secure timestamp/notarization，避免 timestamp 服务不可用时阻塞本地迭代。
扩展的 `CFBundleVersion` 默认使用自基线递增的本地调试构建号，保证系统认为扩展发生变化；也可通过
`QIANLIER_BUILD_NUMBER` 或 `--build-number` 固定。

常用参数：

```bash
# 构建安装但不自动启动
./src-tauri/build-macos.sh --no-open

# 只构建和签名，不替换 /Applications
./src-tauri/build-macos.sh --no-install

# 只改扩展时，复用已构建的 Qianlier.app，仅重嵌扩展并重签安装
./src-tauri/build-macos.sh --reuse-app

# 显式指定身份与 profile
./src-tauri/build-macos.sh \
  --identity F161004FA0D844D423DDC9B540BCBBF52EB7FAE6 \
  --app-profile /path/to/Qianlier-app.provisionprofile \
  --extension-profile /path/to/Qianlier-extension.provisionprofile

# 仅构建 + 签名扩展
./src-tauri/build-nepacket-extension.sh
```

脚本会优先使用 `src-tauri/profiles/` 下的固定文件名：

- `Qianlier_macOS_DevID.provisionprofile`
- `Qianlier_macextension_ID.provisionprofile`

不存在时再搜索 Xcode 用户目录中已下载的 profile；仓库不会提交 profile 文件。

### 发布构建

```bash
# 完整构建（编译 .systemextension → tauri build → 嵌入 SystemExtensions → 重签名 → 公证 + staple）
cd src-tauri && NOTARY_PROFILE=qianlier-mac ./build-macos.sh --release --notarize
```

### 签名要求

- 正式发布用 **Developer ID** 签名 + notarytool 公证 + staple（不关 SIP）。本地调试也必须使用真实 Apple 证书和匹配 profile；`cargo tauri dev` 的 ad-hoc 裸二进制不能安装 System Extension。
- Container app 与扩展使用同一 Team（`A54YRR8B6N`）/身份，并各自嵌入 provisioning profile。
- 当前固定 Bundle ID：app `com.fancy2110.qianlier`，extension `com.fancy2110.qianlier.ProxyProvider`；profile 中的 application-identifier 必须逐字匹配。
- 主 app entitlements：`system-extension.install` + `networkextension`
  （`content-filter-provider-systemextension`）+ `application-groups`（见
  `src-tauri/Qianlier.entitlements`）。
- App 必须安装到 `/Applications` 才能激活 System Extension。
- 无证书/沙箱环境只能做离线编译与逻辑测试，无法端到端激活。

## 验证

```bash
systemextensionsctl list   # 期望 [activated enabled] + 目标版本号
log stream --predicate 'subsystem CONTAINS "qianlier"' --info
ls -l /tmp/qianlier-packets.sock   # start_capture 后应存在
```

## 文件清单

| 路径 | 职责 |
|------|------|
| `src-tauri/nepacket-extension/QianlierPacketCapture/*.swift` | NEFilterPacketProvider / NEFilterDataProvider 扩展 |
| `src-tauri/nepacket-extension/Info.plist` | SYSX + NetworkExtension 字典 |
| `src-tauri/nepacket-extension/QianlierPacketCapture.entitlements` | 扩展权限 |
| `src-tauri/Qianlier.entitlements` | 主 app 权限（系统扩展安装 / NE / App Group） |
| `src-tauri/build-nepacket-extension.sh` | 编译 + 签名 .systemextension |
| `src-tauri/build-macos.sh` | 旧 Tauri 宿主构建，不能用于 GPUI 安装 |
| `backend/src/service/ne_capture.rs` | UDS 接收服务（/tmp 帧 → TrafficRecord::Capture） |
| `backend/src/service/ne_activation.rs` | 两步激活（OSSystemExtensionRequest + NEFilterManager） |
| `backend/src/service/capture_parser.rs` | libpcap / NE 共用包解析器 |
| `backend/src/commands/capture.rs` | 虚拟设备路由、激活与状态查询 |
| `desktop/src/routes/capture.rs`、`desktop/src/routes/capture/` | GPUI 接口选择、抓包参数与交互式包详情 |
