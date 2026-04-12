# GPUI 框架开发规则

## 1. 核心概念

### 1.1 Context 类型
- **App**：根上下文类型，提供对全局状态和实体的读写访问
- **Context<T>**：更新 `Entity<T>` 时提供的上下文，可解引用为 `App`
- **AsyncApp** 和 **AsyncWindowContext**：由 `cx.spawn` 和 `cx.spawn_in` 提供，可在 await 点持有

### 1.2 Window
- 提供对应用窗口状态的访问
- 作为参数传递时，名称为 `window`，且在 `cx` 之前
- 用于管理焦点、分发动作、直接绘制、获取用户输入状态等

### 1.3 Entity
- `Entity<T>` 是对类型 `T` 状态的句柄
- 提供 `read`、`update`、`update_in` 等方法操作状态
- `WeakEntity<T>` 是弱句柄，用于避免内存泄漏

### 1.4 Concurrency
- 所有实体使用和 UI 渲染都在单个前台线程上进行
- `cx.spawn` 在前台线程上运行异步闭包
- `cx.background_spawn` 在其他线程上执行工作
- 任务返回 `Task<R>`，可被 await 或 detach

### 1.5 Elements
- `Render` trait 用于将状态渲染为使用 flexbox 布局的元素树
- `RenderOnce` trait 用于仅构建一次的 UI 组件
- 样式方法类似于 Tailwind CSS

### 1.6 Input events
- 事件处理程序可通过 `.on_click` 等方法注册
- `cx.listener` 用于在事件处理程序中更新当前实体

### 1.7 Actions
- 通过用户键盘交互或代码中的 `window.dispatch_action` 分发
- 使用 `actions!` 宏或 `Action` 派生宏定义
- 动作处理程序可通过 `.on_action` 方法注册

### 1.8 Notify
- 当视图状态发生变化可能影响渲染时，应调用 `cx.notify()`
- 这将导致视图重新渲染，并触发通过 `cx.observe` 注册的回调

### 1.9 Entity events
- 实体可通过 `cx.emit(event)` 发出事件
- 其他实体可通过 `cx.subscribe` 注册回调处理这些事件

## 2. 最佳实践

### 2.1 Context 使用
- 遵循参数传递顺序：`window` 在前，`cx` 在后
- 在闭包中使用内部 `cx` 而不是外部 `cx`，以避免多重借用问题
- 正确选择上下文类型，根据需要使用 `App`、`Context<T>` 或异步上下文

### 2.2 Entity 管理
- 避免在更新实体时产生递归更新，这会导致 panic
- 使用 `WeakEntity<T>` 避免循环引用和内存泄漏
- 合理使用 `read`、`update` 和 `update_in` 方法

### 2.3 UI 渲染
- 为复杂视图实现 `Render` trait
- 为简单组件实现 `RenderOnce` trait
- 使用 `cx.notify()` 通知视图更新
- 合理使用条件渲染和样式方法

### 2.4 并发处理
- 所有 UI 操作都在前台线程执行
- 耗时操作使用 `background_spawn` 在后台线程执行
- 正确处理任务的生命周期，避免任务泄漏
- 使用 `task.detach()` 或 `task.detach_and_log_err(cx)` 允许任务无限期运行

### 2.5 错误处理
- 确保异步操作中的错误能够传播到 UI 层
- 为用户提供有意义的错误反馈
- 使用 `?` 操作符传播错误，避免使用 `unwrap()`

### 2.6 性能优化
- 避免不必要的渲染和更新
- 合理使用 `cx.notify()`，只在必要时调用
- 优化实体结构，减少不必要的嵌套和复杂性
- 考虑使用缓存和批处理减少计算开销

### 2.7 代码组织
- 将相关的 UI 组件放在同一目录下
- 使用清晰的命名约定，反映组件的功能和用途
- 合理划分模块，提高代码的可维护性

## 3. 常见模式

### 3.1 基本视图结构
```rust
struct MyView {
    // 状态字段
}

impl Render for MyView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 构建元素树
        div()
            .child(/* 子元素 */)
            .on_click(cx.listener(|this, event, window, cx| {
                // 处理点击事件
            }))
    }
}
```

### 3.2 异步操作
```rust
cx.spawn(async move |cx| {
    // 前台线程异步操作
    let result = cx.background_spawn(async move {
        // 后台线程耗时操作
        // 返回结果
    }).await;
    
    // 处理结果并更新状态
});
```

### 3.3 事件订阅
```rust
struct MyComponent {
    _subscriptions: Vec<Subscription>,
}

impl MyComponent {
    fn new(other_entity: Entity<OtherType>, cx: &App) -> Entity<Self> {
        let entity = Entity::new(Self {
            _subscriptions: Vec::new(),
        }, cx);
        
        // 订阅其他实体的事件
        let subscription = cx.subscribe(other_entity, |this, other_entity, event, cx| {
            // 处理事件
        });
        
        entity.update(cx, |this, cx| {
            this._subscriptions.push(subscription);
        });
        
        entity
    }
}
```

### 3.4 动作处理
```rust
// 定义动作
actions!(my_namespace, [
    /// 这是一个动作的文档注释
    MyAction,
    /// 这是另一个动作的文档注释
    AnotherAction,
]);

// 处理动作
div()
    .on_action(cx.listener(|this, action, window, cx| {
        match action {
            MyAction => {
                // 处理 MyAction
            }
            AnotherAction => {
                // 处理 AnotherAction
            }
            _ => {}
        }
    }))
```

## 4. API 变更

### 4.1 最新 API 使用
- `spawn` 方法现在接受异步闭包：`cx.spawn(async move |cx| ...)`
- 使用 `Entity<T>`，替代已不存在的 `Model<T>` 和 `View<T>`
- 使用 `App` 引用，替代已不存在的 `AppContext`
- 使用 `Context<T>` 引用，替代已不存在的 `ModelContext<T>`
- `Window` 现在显式传递，旧类型 `WindowContext` 和 `ViewContext<T>` 不再使用

### 4.2 弃用的 API
- 避免使用 `Model<T>` 和 `View<T>`
- 避免使用 `AppContext`
- 避免使用 `ModelContext<T>`
- 避免使用 `WindowContext` 和 `ViewContext<T>`

## 5. 工具和调试

### 5.1 推荐工具
- 使用 `./script/clippy` 检查代码质量
- 使用 `cargo test` 运行测试
- 使用 `cargo fmt` 格式化代码

### 5.2 调试技巧
- 使用 `log` 或 `tracing` 进行日志记录
- 使用 `dbg!` 宏进行临时调试
- 利用 Rust 的调试工具链进行断点调试
- 注意实体更新和渲染的顺序，避免死锁和 panic

## 6. 总结

遵循这些 GPUI 框架开发规则，可以：
- 提高代码质量和可维护性
- 减少错误和 bug
- 提高应用性能和响应速度
- 促进团队协作和代码一致性

请所有团队成员熟悉并遵循这些规则，共同开发高质量的 GPUI 应用。