# Trae 配置使用指南

## 1. 什么是 Trae

Trae 是一个代码质量和工程规范管理工具，用于帮助团队保持代码风格一致性，提高代码质量，以及确保项目遵循最佳实践。

## 2. 项目结构

```
.trae/
├── config.yaml         # 主配置文件
├── rust-best-practices.md  # Rust 最佳实践规范
├── gpui-framework-rules.md # GPUI 框架开发规则
├── engineering-specs.md    # 工程规范
└── README.md           # 本使用指南
```

## 3. 配置文件说明

### 3.1 config.yaml

主配置文件，定义了项目的基本信息、规则和技能。

- **project**：项目基本信息，包括名称、描述、语言和使用的框架
- **rules**：规则配置，包括项目结构、Rust 风格、GPUI 使用和安全规则
- **skills**：推荐的技能列表，用于指导团队成员的技能发展

### 3.2 rust-best-practices.md

详细的 Rust 最佳实践规范，包括：
- 代码风格
- 错误处理
- 内存管理
- 并发编程
- 性能优化
- 测试
- 文档
- 安全最佳实践
- 工具链使用
- 代码审查

### 3.3 gpui-framework-rules.md

详细的 GPUI 框架开发规则，包括：
- 核心概念（Context、Window、Entity、Concurrency 等）
- 最佳实践
- 常见模式
- API 变更
- 工具和调试

### 3.4 engineering-specs.md

工程规范，包括：
- 项目结构
- 命名约定
- 依赖管理
- 构建和测试
- 版本控制
- 代码组织
- 安全最佳实践
- 开发流程
- 工具链

## 4. 使用方法

### 4.1 安装 Trae

请参考 Trae 的官方文档安装 Trae 工具。

### 4.2 运行 Trae

在项目根目录下运行：

```bash
trae check
```

这将检查项目是否符合配置的规则。

### 4.3 配置编辑器

#### VS Code

安装 Rust Analyzer 插件，并在 `.vscode/settings.json` 中添加以下配置：

```json
{
  "rust-analyzer.checkOnSave": true,
  "rust-analyzer.cargo.features": [],
  "rustfmt.formatOnSave": true,
  "editor.tabSize": 4,
  "editor.insertSpaces": true,
  "files.eol": "\n"
}
```

### 4.4 集成到 CI/CD

在 CI/CD 流程中添加 Trae 检查，确保所有代码变更都符合规范。

## 5. 贡献指南

### 5.1 如何更新配置

1. 编辑 `.trae/config.yaml` 文件
2. 更新相关的规范文档
3. 提交变更并创建拉取请求
4. 经过代码审查后合并

### 5.2 如何添加新规则

1. 在 `.trae/config.yaml` 中添加新的规则配置
2. 在相关的规范文档中添加详细说明
3. 提交变更并创建拉取请求
4. 经过代码审查后合并

## 6. 常见问题

### 6.1 Trae 检查失败

如果 Trae 检查失败，请根据错误信息进行修复。常见的问题包括：
- 代码风格不符合规范
- 错误处理不当
- 内存管理问题
- 不符合 GPUI 框架使用规则

### 6.2 如何忽略特定文件或目录

在 `.trae/config.yaml` 中添加 `exclude` 配置：

```yaml
rules:
  rust_style:
    enabled: true
    format: true
    clippy: true
    exclude:
      - "target/**"
      - "**/generated/**"
```

## 7. 总结

Trae 配置是保持项目代码质量和一致性的重要工具。通过遵循配置的规则和最佳实践，可以：
- 提高代码质量和可维护性
- 减少错误和 bug
- 提高开发效率
- 确保项目的安全性和稳定性
- 促进团队协作和代码一致性

请所有团队成员熟悉并遵循这些规范，共同维护高质量的项目代码库。