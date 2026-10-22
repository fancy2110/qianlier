# Qianlier — Traffic Inspector

HTTP/HTTPS 网络流量代理调试工具，支持 MITM 代理抓包、实时数据包捕获（Capture）、VPN 状态监控。

## 技术栈

| 层 | 技术 |
|---|------|
| 桌面壳 | Tauri 3 (Rust) |
| 前端 UI | Svelte 5 + Tailwind CSS 4 |
| 状态管理 | Zustand v5 (vanilla) |
| 代理引擎 | crates/proxy (MITM TLS) |
| 包管理 | pnpm (前端) + Cargo (Rust) |

## 快速开始

### 前置条件

- Rust toolchain (stable)
- Node.js 20+ + pnpm
- macOS 14+（构建与验证平台；应用部署目标为 macOS 10.15+）

### 开发模式

```bash
# 1. 安装前端依赖
pnpm install

# 2. 启动 Tauri 开发环境 (自动启动 Vite + Rust)
pnpm tauri dev
```

### 仅前端预览

```bash
pnpm dev
# 浏览器打开 http://localhost:1420
```

### 构建检查

```bash
# 离线验证阶梯（fmt/clippy/测试/布局/离线流量回放）
./scripts/verify_all.sh

# 前端构建
pnpm build
```

## 项目结构

```
src/                         # Svelte 5 前端
├── lib/components/          # UI 组件 (proxy/capture/vpn 三大面板)
├── lib/stores/              # Zustand stores (traffic/service/settings/vpn)
└── lib/types/               # TypeScript 类型定义

src-tauri/src/               # Tauri 3 Rust 后端
├── commands/                # IPC 命令 (proxy/traffic/settings/capture/vpn)
├── service/                 # 核心服务编排 (NetAgent trait)
├── model/                   # 流量数据模型 + 持久化
└── settings.rs              # 应用配置 (~/Library/Application Support/qianlier)

crates/proxy/                # 独立 MITM 代理引擎
docs/                        # 架构、IPC、持久化与验证文档
.agents/skills/              # 项目级 Codex Skills
```

## 功能模式

| 模式 | 状态 | 说明 |
|------|------|------|
| **Proxy** | 可用 | HTTP/HTTPS MITM 代理，支持 TLS 解密、请求/响应查看、cURL 导出、请求重放 |
| **Capture** | 可用 | 实时数据包捕获（libpcap），设备选择、数据包表格、协议解析、Hex dump |
| **VPN** | 基础 | VPN 接口检测 (WireGuard/IPSec)、连接追踪、DNS 泄露检测 |

## AI 开发辅助

项目级 AI 入口遵循 Codex 当前约定：

- `AGENTS.md`：仓库通用规则；`src/`、`src-tauri/` 和 `crates/proxy/` 使用就近规则补充。
- `.agents/skills/`：按开发流程 (`qianlier-dev-flow`)、Tauri/Rust (`qianlier-tauri-rust`)、Svelte/UI (`qianlier-svelte-ui`) 和代理调试 (`qianlier-proxy-debug`) 分组的可触发 Skills。
- `docs/README.md`：文档状态、归属和更新触发条件。

架构与协议入口:
- [docs/architecture.md](docs/architecture.md)
- [docs/ipc-protocol.md](docs/ipc-protocol.md)
- [docs/persistence-policy.md](docs/persistence-policy.md)

编码规则见 [AGENTS.md](AGENTS.md)、[src/AGENTS.md](src/AGENTS.md)、[src-tauri/AGENTS.md](src-tauri/AGENTS.md) 和 [crates/proxy/AGENTS.md](crates/proxy/AGENTS.md)。
