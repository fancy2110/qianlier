# 工程规范

## 1. 项目结构

### 1.1 目录结构
```
Qianlier/
├── app/                    # 应用程序主要代码
│   ├── actions/            # 动作定义
│   └── qianlier/           # 主应用代码
│       ├── locales/        # 本地化文件
│       └── src/            # 源代码
│           ├── fixtures/   # 测试数据
│           ├── model/      # 数据模型
│           ├── service/    # 服务层
│           ├── ui/         # UI 组件
│           └── ...         # 其他代码
├── config/                 # 配置文件
│   └── settings/           # 设置文件
├── crates/                 # 可重用的库和工具
│   ├── askpass/            # 密码输入
│   ├── clock/              # 时钟功能
│   ├── collections/        # 集合类型
│   ├── crashes/            # 崩溃处理
│   ├── fs/                 # 文件系统
│   ├── fsevent/            # 文件系统事件
│   ├── git/                # Git 操作
│   ├── http_client/        # HTTP 客户端
│   ├── http_client_tls/    # HTTP 客户端 TLS
│   ├── net/                # 网络功能
│   ├── paths/              # 路径处理
│   ├── proxy/              # 代理功能
│   ├── release_channel/    # 发布渠道
│   ├── reqwest_client/     # Reqwest 客户端
│   ├── rope/               # 绳索数据结构
│   ├── settings/           # 设置管理
│   ├── settings_json/      # JSON 设置
│   ├── settings_macros/    # 设置宏
│   ├── settings_ui/        # 设置 UI
│   ├── sum_tree/           # 总和树
│   ├── system_specs/       # 系统规格
│   ├── task_graph/         # 任务图
│   ├── text/               # 文本处理
│   ├── util/               # 工具函数
│   ├── util_macros/        # 工具宏
│   └── watch/              # 文件监视
├── locales/                # 全局本地化文件
├── rpxy-lib/               # 代理库
├── script/                 # 脚本文件
├── themes/                 # 主题文件
├── tooling/                # 工具
│   ├── perf/               # 性能测试
│   └── xtask/              # 扩展任务
├── .rules                  # 编码规范
├── Cargo.lock              # 依赖锁定文件
├── Cargo.toml              # 项目配置文件
└── ...                     # 其他文件
```

### 1.2 目录职责
- **app/**：包含应用程序的主要代码，分为 actions 和主应用两部分
- **config/**：包含应用程序的配置文件
- **crates/**：包含可重用的库和工具，每个 crate 都有特定的功能
- **locales/**：包含全局本地化文件
- **rpxy-lib/**：包含代理库的代码
- **script/**：包含各种脚本文件
- **themes/**：包含主题文件
- **tooling/**：包含工具代码，如性能测试和扩展任务

## 2. 命名约定

### 2.1 目录和文件命名
- 目录名：小写蛇形命名法（snake_case）
- 文件名：小写蛇形命名法（snake_case）
- 避免使用 `mod.rs`，直接使用模块名作为文件名

### 2.2 代码命名
- 模块名：小写蛇形命名法（snake_case）
- 结构体/枚举：大写驼峰命名法（CamelCase）
- 函数/方法：小写蛇形命名法（snake_case）
- 常量：全大写蛇形命名法（SCREAMING_SNAKE_CASE）
- 变量：小写蛇形命名法（snake_case）
- 泛型参数：单个大写字母（如 T, U, V）

### 2.3 命名规范
- 使用描述性的名称，避免缩写
- 变量名应清晰表达其用途
- 函数名应清晰表达其功能
- 结构体/枚举名应清晰表达其含义

## 3. 依赖管理

### 3.1 Cargo 配置
- 使用 Cargo 工作空间管理依赖
- 在 `Cargo.toml` 中统一配置依赖版本
- 使用 `resolver = "2"` 确保依赖解析的一致性

### 3.2 依赖选择
- 优先选择成熟、维护良好的库
- 评估依赖的安全性和性能影响
- 避免过度依赖，保持项目简洁
- 定期更新依赖，确保使用最新的安全补丁

### 3.3 依赖管理最佳实践
- 固定依赖版本，避免依赖冲突
- 使用 `features` 配置依赖的功能
- 为开发和测试配置适当的依赖
- 文档依赖的用途和版本选择理由

## 4. 构建和测试

### 4.1 构建流程
- 使用 `cargo build` 构建项目
- 使用 `cargo build --release` 构建发布版本
- 配置适当的优化级别

### 4.2 测试流程
- 使用 `cargo test` 运行测试
- 使用 `cargo test --lib` 仅运行库测试
- 使用 `cargo test --test <test_name>` 运行特定测试
- 为关键功能编写单元测试和集成测试

### 4.3 代码质量
- 使用 `cargo clippy` 检查代码质量
- 使用 `cargo fmt` 格式化代码
- 配置 CI/CD 流程，自动运行测试和代码质量检查

### 4.4 性能测试
- 使用 `cargo bench` 进行性能测试
- 分析性能瓶颈，有针对性地进行优化
- 定期运行性能测试，确保性能稳定

## 5. 版本控制

### 5.1 Git 规范
- 提交信息清晰明了，遵循 Conventional Commits 规范
- 分支管理：
  - `main`：主分支，保持稳定
  - `develop`：开发分支，集成新功能
  - `feature/<feature_name>`：特性分支，开发新功能
  - `hotfix/<issue_number>`：热修复分支，修复 bug
- 代码审查：所有代码变更都需要经过代码审查

### 5.2 提交信息格式
```
<类型>(<范围>): <描述>

[可选的正文]

[可选的页脚]
```

类型包括：
- `feat`：新功能
- `fix`：修复 bug
- `docs`：文档变更
- `style`：代码风格变更
- `refactor`：代码重构
- `test`：测试变更
- `chore`：构建过程或辅助工具变更

## 6. 代码组织

### 6.1 模块组织
- 按功能划分模块，每个模块负责特定的功能
- 使用清晰的模块层次结构，避免过深的嵌套
- 公共 API 放在模块的顶部，私有实现放在底部
- 为复杂模块提供清晰的文档

### 6.2 代码结构
- 遵循 Rust 的代码组织规范
- 使用 `pub` 和 `private` 控制访问权限
- 合理使用 `mod` 和 `use` 语句
- 避免循环依赖

### 6.3 注释和文档
- 为公共 API 编写文档注释
- 为复杂功能编写详细的文档
- 使用 `///` 为项添加文档注释
- 使用 `//!` 为模块添加文档注释
- 注释应清晰、简洁、准确

## 7. 安全最佳实践

### 7.1 输入验证
- 对所有外部输入进行验证，防止注入攻击
- 注意处理特殊字符和边界情况
- 使用适当的验证库和工具

### 7.2 内存安全
- 避免使用不安全代码，除非必要
- 正确处理内存分配和释放
- 注意栈溢出和堆分配限制
- 使用 Rust 的所有权系统确保内存安全

### 7.3 网络安全
- 使用 TLS 加密网络通信
- 验证证书，防止中间人攻击
- 避免明文传输敏感信息
- 配置适当的网络安全设置

### 7.4 依赖安全
- 定期更新依赖，确保使用最新的安全补丁
- 评估依赖的安全性和性能影响
- 避免使用已知存在安全漏洞的依赖
- 使用安全扫描工具检查依赖的安全性

## 8. 开发流程

### 8.1 开发环境设置
- 安装 Rust 和 Cargo
- 配置 IDE 或编辑器，如 VS Code + Rust Analyzer
- 安装必要的工具，如 rustfmt、clippy 等
- 克隆代码库并安装依赖

### 8.2 开发流程
- 创建特性分支进行开发
- 编写代码和测试
- 运行测试和代码质量检查
- 提交代码并创建拉取请求
- 进行代码审查
- 合并代码到开发分支
- 定期合并开发分支到主分支

### 8.3 发布流程
- 运行所有测试和代码质量检查
- 更新版本号
- 构建发布版本
- 进行发布测试
- 发布版本
- 更新文档

## 9. 工具链

### 9.1 推荐工具
- **Rust 工具链**：rustc、cargo、rustfmt、clippy
- **IDE/编辑器**：VS Code + Rust Analyzer
- **版本控制**：Git
- **文档生成**：cargo doc
- **性能分析**：cargo bench、flamegraph
- **调试工具**：lldb、gdb

### 9.2 配置建议
- 在 `Cargo.toml` 中配置适当的优化级别
- 使用 `rust-toolchain.toml` 指定 Rust 版本
- 配置 CI/CD 流程，自动运行测试和代码质量检查
- 为开发和测试配置适当的环境变量

## 10. AI Code 辅助规范

> 以下规则帮助 AI 编码助手（如 Trae IDE 中的 AI Agent）更准确地理解项目约束。

### 10.1 AI 工作流程

修改代码后，AI 必须按顺序执行验证：

```bash
cargo check --workspace                     # 编译检查
cargo clippy --workspace -- -D warnings     # Lint 检查
cargo fmt --all -- --check                  # 格式检查
cargo test --workspace                      # 全量测试
```

### 10.2 AI 编码规则速查

| 规则 | 说明 |
|------|------|
| 禁止 unwrap/expect | 生产路径使用 `?` + `Context` |
| 禁止 Model<T>/View<T> | 使用 `Entity<T>` |
| 禁止 mod.rs 新文件 | 使用 `foo.rs` 代替 `foo/mod.rs` |
| Entity 更新防递归 | 不可以在 update 闭包中再次 update 同一 Entity |
| 异步闭包 clone | 进入 async 块前 clone 需要的 Arc/Entity |
| 目录职责 | UI 层不写业务逻辑，model 层不依赖 gpui |

### 10.3 关键架构约定

- **UI 层 API**：`Entity<T>`, `cx.new()`, `cx.notify()`, `cx.emit()`, `cx.subscribe()`
- **Service 层 API**：`Arc<CoreService>`, `tokio::runtime::Runtime`, `mpsc::channel`
- **数据模型**：纯数据结构 + 方法，不依赖任何框架
- **Global 类型**：`AppState`, `Service`, `ProxyService`, `DaoSettings` — 通过 `cx.global()` 访问

### 10.4 常用代码模式

```rust
// 订阅其他 Entity 的事件
let sub = cx.subscribe(&entity, |this, emitter, event, cx| { ... });
self._subscriptions.push(sub);

// 在异步任务中更新 Entity
cx.spawn(async move |this, cx| {
    this.update(cx, |this, cx| { ... }).ok();
}).detach();

// 全局状态读取
let settings = DaoSettings::global(cx);

// 全局状态写入（自动触发 persist）
DaoSettings::global_mut(cx).http_port = Some(9090);
```

### 10.5 常见坑

1. **树组件数据不同步**：`SessionPanel` 同时维护 `self.sessions` 和 `tree_state.items`，修改时必须两边同步更新
2. **cx 借用冲突**：在 Entity update 闭包内使用闭包提供的 `cx`，不要使用外层的 `cx`
3. **channel 消费**：`take_traffic_receiver()` 只能调用一次，之后返回 `None`
4. **启动任务依赖**：新增初始化逻辑应在 `boot_tasks.rs` 中通过 `define_boot_task!` 注册

## 11. 配置文件索引

| 文件 | 用途 |
|------|------|
| [config.yaml](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/config.yaml) | Trae AI Code 主配置 — 项目/命令/规则/Skills/路线图 |
| [project_rules.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/project_rules.md) | AI 编码上下文 — 架构/数据流/编码约定/反模式 |
| [skills/rust.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/skills/rust.md) | Rust 技能 — 错误处理/所有权/GPUI 类型速查 |
| [skills/gpui.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/skills/gpui.md) | GPUI 技能 — 组件构建/Tree/TabBar/Settings/主题 |
| [skills/network.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/skills/network.md) | 网络技能 — 代理架构/TLS/pcap/安全实践 |
| [skills/async.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/skills/async.md) | 异步技能 — tokio/mpsc/CancellationToken/Task |
| [CHANGELOG.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/CHANGELOG.md) | 迭代变更记录 |
| [ROADMAP.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/ROADMAP.md) | 产品交付路线图 — 任务分解与状态追踪 |
| [.rules](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.rules) | Rust + GPUI 编码指南（IDE 自动加载） |

## 12. 总结

遵循这些工程规范，可以：
- 提高代码质量和可维护性
- 减少错误和 bug
- 提高开发效率
- 确保项目的安全性和稳定性
- 促进团队协作和代码一致性
- 提升 AI 辅助编码的准确性和一致性

请所有团队成员熟悉并遵循这些规范，共同维护高质量的项目代码库。