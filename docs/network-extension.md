# macOS Network Extension System Capture

Qianlier 使用 macOS 的 **Network Extension**（`NEFilterPacketProvider`）实现系统级抓包，
替代直接访问 `/dev/bpf`（后者需要 root，普通应用会报
`Failed to start Capture agent: libpcap error: (cannot open BPF device) /dev/bpf0: Permission denied`）。

## 架构

```
┌─────────────────────────────────────────────────────────────┐
│  Qianlier.app (Tauri + Rust)                                │
│    service/ne_capture.rs — SystemExtensionCapture (NetAgent)│
│      · UnixListener 监听 /tmp/qianlier-packets.sock         │
│      · 读帧 → capture_parser::parse_packet                  │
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
- `original_length`: provider 给出的原始 IP 包长度，超过 16 KiB 时用于标记截断
- `payload`: `NEFilterPacketProvider` 提供的原始 **L3 IP 包**（IPv4/IPv6），
  不是 libpcap 的 L2 Ethernet 帧；Rust 端必须走 `parse_ip_packet`，不能走
  `parse_packet` 的 Ethernet 解析路径

### 数据源选择

系统级抓包是 Capture 模式下的“虚拟设备”。`list_devices` 返回的列表首位是
`system-extension`（`system: true`），其余是真实 libpcap 网卡。前端默认选中
`system-extension`；`start_capture` 识别该 name 后用
`CaptureStartOptions::system_extension()` 路由到 `SystemExtensionCapture`，
否则走 libpcap。两条路径共用 `service/capture_parser.rs`。

## IPC

| Command / Event | 方向 | 说明 |
|---|---|---|
| `list_devices` | app → backend | 首位为 `system-extension` 虚拟设备（带 `system` / `active` 字段）。仅宿主明确不支持时附带 `available: false`，缺省时允许用户尝试启用。 |
| `activate_system_capture` | app → backend | 两步激活系统扩展；首次会弹系统授权，主线程执行 |
| `get_system_capture_status` | app → backend | 先在主线程 `loadFromPreferences`，再返回 `NEFilterManager.isEnabled` |
| `start_capture { device: "system-extension" }` | app → backend | 必要时执行两步激活，然后绑定 `/tmp` UDS 接收扩展帧 |

前端仍可显式调用 `activate_system_capture` 预授权；`start_capture` 也会在
加载偏好后 `NEFilterManager.isEnabled == false` 时自动执行两步激活，避免只在 UI 预取阶段激活。

## 激活流程（两步）

System Extension 激活必须分两步，缺一不可：

1. **`OSSystemExtensionRequest`** —— 注册 `.systemextension` bundle，首次激活弹出系统授权对话框；
   版本升级触发替换回调 `request:actionForReplacingExtension:withExtension:`。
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
   `QIANLIER_VERSION` / `QIANLIER_BUILD_NUMBER`（本帧格式变更已将默认 build 提升到 2）。
6. **delegate 必须实现全部 4 个回调**：`didFinishWithResult`、`didFailWithError`、
   `requestNeedsUserApproval`、`actionForReplacingExtension`。缺后两个会在授权/替换时
   `unrecognized selector` 崩溃。
7. **`NEFilterManager` 只能在主线程访问**：后台线程调用会抛 ObjC 异常导致进程 abort；
   查询状态必须先在主线程执行 `loadFromPreferences(completionHandler:)`，完成回调中再读取
   `isEnabled`，不能直接读新进程里尚未加载的 `sharedManager.isEnabled`。

## 构建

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
| `src-tauri/build-macos.sh` | 完整 macOS 构建 |
| `src-tauri/src/service/ne_capture.rs` | UDS 接收服务（/tmp 帧 → TrafficRecord::Capture） |
| `src-tauri/src/service/ne_activation.rs` | 两步激活（OSSystemExtensionRequest + NEFilterManager） |
| `src-tauri/src/service/capture_parser.rs` | libpcap / NE 共用包解析器 |
| `src-tauri/src/commands/capture.rs` | 虚拟设备路由 + 激活/状态 IPC |
