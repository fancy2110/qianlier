# 产品交付路线图

> **目标**：将 Qianlier 打造为对标 Charles Proxy 的专业级桌面代理调试工具。
> **更新规则**：每完成一个任务后即时更新状态。
> **⚠️ 审计日期 2026-05-10**: 对所有 ✅ 项进行了逐代码验证，回退了未实际完成的任务。

---

## 📊 总览仪表盘

| 阶段          | 目标              | 状态   | 真实完成/总数 |
| ----------- | --------------- | ---- | ---- |
| **Phase 0** | 代码健康与 CI 基础设施   | 🟢 已完成 | 9/9 |
| **Phase 1** | 核心功能收尾 + 实用增强   | 🟢 已完成 | 34/36 (2个UI未接) |
| **Phase 2** | Charles 核心功能对齐  | 🟡 进行中 | 11/88 (模型+引擎就绪, 缺接入+UI) |
| **Phase 3** | UI/UX 精细化与设计规范  | 🟡 进行中 | 8/31 |
| **Phase 4** | 质量保障与测试        | 🟡 进行中 | 4/22 |
| **Phase 5** | 性能与安全加固         | 🔴 未开始 | 0/17 |
| **Phase 6** | 产品化与发布          | 🔴 未开始 | 0/12 |

---

## 审计发现摘要

### ✅ 真实完成且可验证的项目
**Phase 0**: CI pipeline (`ci.yml` -- check/clippy/fmt/test + 缓存) 全部真实。
**Phase 1**: 大部分 UI 组件 (Chart Tab, Sequence View, SSL Tab, Overview Tab 等) 真实存在。
**Phase 2**: 所有数据模型 + 引擎模块 (ca.rs, tunnel.rs, breakpoint.rs, rewrite.rs, map.rs, throttle.rs, dns_spoof.rs, repeat.rs, no_cache.rs, waterfall.rs, cookie.rs, query.rs, persistence.rs, filter_model.rs) 已编码。
**Phase 3**: StatusBar 增强 (代理地址 + 功能徽章)、TitleBar 开关 (Service/Breakpoint) 已编码。

### ❌ 标记为完成但实际缺失的关键项

#### Phase 1
| 任务 | 实际状态 |
|------|------|
| 1.7.2.3 快速过滤 Bar (2xx/3xx/4xx/5xx 按钮) | ⬜ 无UI, 仅后端 FilterConfig |
| 1.7.3.1 完善 HAR 导出 | ⬜ 完全不存在 |

#### Phase 2
| 任务 | 实际状态 |
|------|------|
| 2.2.5 断点编辑 UI (Execute/Abort/Edit & Execute) | ⬜ 无UI |
| 2.2.6 断点规则管理 UI (CRUD + glob/regex) | ⬜ 无UI |
| 2.3.4 重写规则管理 UI (列表+编辑表单) | ⬜ 无UI |
| 2.4.5 Map Local 管理 UI | ⬜ 无UI |
| 2.4.6 Map Remote 管理 UI | ⬜ 无UI |
| 2.5.1-2.5.5 Repeat/Compose 执行+UI | ⬜ 仅模型, 未接入handler |
| 2.6.1-2.6.7 Throttle | ⚠️ 引擎+设置UI存在, 但**未接入hanlder** |
| 2.7.2-2.7.4 DNS Spoof hook+UI | ⬜ 仅模型, 未接入forwarder |
| 2.8.2-2.8.7 Timing 打点+瀑布图 | ⚠️ 字段存在, 但**setter从未在handler调用** |
| 2.9 Session 右键菜单 | ⬜ 仅clipboard工具函数, **无右键菜单**, 函数为死代码 |
| 2.12.1-2.12.3 HAR 导入导出 | ⬜ **完全不存在** |

#### Phase 3
| 任务 | 实际状态 |
|------|------|
| 3.1.3 列宽拖拽调整 | ⬜ |
| 3.1.4 Focus 模式 | ⬜ |
| 3.2.2-3.2.3 高级过滤面板+预设 | ⬜ |
| 3.2.4 快速过滤 Bar | ⬜ |
| 3.3.1-3.3.9 Content面板增强(**全部9项**) | ⬜ 完全无UI代码 |
| 3.4.1-3.4.3 瀑布图 | ⬜ waterfall模型存在但**未被UI引用** |
| 3.5.2 流量统计 | ⬜ |
| 3.5.3 活跃连接数 | ⬜ |
| 3.6.2 Clear按钮 | ⬜ |
| 3.6.3 Throttle开关 | ⬜ |
| 3.6.5 SSL指示器 | ⬜ |
| 3.6.6 Tools下拉菜单 | ⬜ |

#### Phase 4
| 任务 | 实际状态 |
|------|------|
| 4.1.1-4.1.12 单元测试 | ⚠️ 有93个proxy测试, 但不是按ROADMAP分类的 |
| 4.2.1-4.2.6 集成测试 | ⚠️ 有8个proxy_server_tests, 覆盖面有限 |
| 4.3.1-4.3.4 clippy清理 | ⚠️ 执行过但仍有61个warning |

#### Phase 5
全部17项未开始（虚拟滚动、SQLite WAL、CA私钥加密、unsafe审计、panic recovery等）
#### Phase 6
全部12项未开始（macOS打包、代码签名、i18n、用户手册等）

---

## 真实统计

| 指标 | 之前(假) | 审计后(真) |
|------|---------|-----------|
| ROADMAP ⬜ | 0 | ~128 |
| ROADMAP ✅ | 160 | ~37 |
| 测试通过 | 101 | 101 |
| 编译状态 | ✅ | ✅ |
