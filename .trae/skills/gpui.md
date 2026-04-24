# GPUI 框架技能参考（Qianlier 项目向）

> **目标**：为本项目的 GPUI GUI 代码提供一致的 UI 构建模式和组件使用参考。

---

## 1. 核心概念（本项目映射）

| GPUI 概念 | 本项目中的典型使用 |
|-----------|-------------------|
| `Entity<T>` | `Entity<Home>`, `Entity<SessionPanel>`, `Entity<ContentPanel>` |
| `EventEmitter<E>` | `SessionPanel` 发出 `SessionPanelEvent`, `AppTitleBar` 发出 `TitleBarEvent` |
| `Subscription` | `Home._subscriptions` 持有对 SessionPanel/TitleBar 的订阅 |
| `Render trait` | 所有 UI 组件实现此 trait |
| `Global trait` | `AppState`, `Service`, `ProxyService`, `DaoSettings` |
| `cx.notify()` | 修改影响渲染的状态后调用 |
| `cx.observe_global()` | `DaoSettings` 监听变更自动保存 |

## 2. 本项目 UI 组件构建模式

### 2.1 新建 Entity 模式
```rust
// 方式1：在 Window + App 上新建（用于顶层组件）
pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    cx.new(|cx| Self::new(window, cx))
}

// 方式2：在 Context<T> 上新建子组件
let child = cx.new(|cx| ChildComponent::new(window, cx));

// 方式3：调用已有 factory 方法
SessionPanel::view(window, cx)
```

### 2.2 Render trait 实现模板
```rust
impl Render for MyPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()                          // gpui-component 提供的垂直 flex 容器
            .size_full()                   // 占满父容器
            .track_focus(&self.focus_handle)
            .child(...)
            .when(condition, |this| {      // 条件渲染
                this.child(...)
            })
            .when_some(self.opt_data.clone(), |this, data| {
                this.child(data.to_element())
            })
    }
}
```

### 2.3 事件订阅模式
```rust
// 在 new() 中订阅
let sub = cx.subscribe(
    &other_entity,
    |this: &mut Self, emitter: &Entity<Other>, event: &OtherEvent, cx: &mut Context<Self>| {
        match event {
            OtherEvent::Something(data) => {
                this.handle(data, cx);
            }
        }
    },
);

Self {
    _subscriptions: vec![sub],  // 生命周期随 Self 管理
    // ...
}
```

### 2.4 异步操作模式
```rust
// 模式1：spawn + update（前台线程）
cx.spawn(async move |this, cx| {
    loop {
        let data = receiver.recv().await;
        let result = this.update(cx, |panel, cx| {
            panel.on_data(data, cx);
        });
        if result.is_err() { break; }  // Entity 已 drop
    }
}).detach();

// 模式2：background_spawn + spawn（后台计算 + 前台更新）
cx.spawn(async move |this, cx| {
    let result = cx.background_spawn(async move {
        heavy_computation().await
    }).await;
    this.update(cx, |this, cx| {
        this.computation_result = Some(result);
        cx.notify();
    }).ok();
}).detach();
```

## 3. gpui-component 组件使用

### 3.1 Tree/TreeState（SessionPanel 中使用的会话列表）
```rust
let tree_state = cx.new(|cx| TreeState::new(cx));

// 设置数据
state.set_items(items, cx);

// 渲染
tree::tree(&self.tree_state, move |ix, entry, _selected, _window, cx| {
    view.update(cx, |_, cx| {
        ListItem::new(ix)
            .w_full()
            .rounded(cx.theme().radius)
            .child(h_flex().child(entry.item().label.clone()))
            .on_click(cx.listener(move |this, _, _window, cx| { ... }))
    })
})
```

### 3.2 TabBar（ContentPanel 中使用的标签切换）
```rust
TabBar::new("segmented")
    .segmented()
    .selected_index(self.active_tab_ix)
    .on_click(cx.listener(|this, ix: &usize, window, cx| {
        this.set_active_tab(*ix, window, cx);
    }))
    .children(tab_names)
```

### 3.3 Settings/SettingPage（设置窗口）
```rust
SettingPage::new("Proxy")
    .groups(vec![
        SettingGroup::new().title("HTTP Proxy").items(vec![
            SettingItem::new("HTTP Port",
                SettingField::number_input(opts, reader, writer)
            ).description("..."),
        ]),
    ])
```

### 3.4 resizable 面板（Home 中的左右分栏）
```rust
h_resizable("proxy-container")
    .child(
        resizable_panel()
            .size(px(255.))
            .size_range(px(200.)..px(320.))
            .child(self.session_panel.clone()),
    )
    .child(self.content_panel.clone().into_any_element())
```

### 3.5 Tag（状态栏中的徽标）
```rust
Tag::info().outline().child("Recording")
```

## 4. 主题和样式

```rust
// 主题颜色
cx.theme().foreground         // 前景色
cx.theme().muted_foreground   // 弱化前景色
cx.theme().background         // 背景色
cx.theme().border             // 边框色
cx.theme().accent             // 强调色
cx.theme().sidebar_accent     // 侧边栏背景
cx.theme().radius             // 圆角值

// 常用样式
.rounded(cx.theme().radius)
.bg(cx.theme().accent)
.text_color(cx.theme().foreground)
.text_xs() / .text_sm() / .text_base()
.font_weight(gpui::FontWeight::BOLD)

// 间距
.p_1() / .p_2() / .px_3() / .py(px(2.))
.gap_2() / .gap_3()

// 边框
.border_1()
.border_b_1()
.border_color(cx.theme().border)
```

## 5. 常见陷阱

| 陷阱 | 解决方案 |
|------|---------|
| 递归 Entity 更新 panic | 使用 `cx.defer()` 延迟更新 |
| 闭包中变量生命周期 | 提前 clone 需要移入闭包的数据 |
| Entity drop 后 spawn 任务崩溃 | 检查 `this.update(cx, ...)` 的 Result |
| 重复修改导致的 observe 循环 | 添加变更检测 guard |
| Window 未正确传递 | 注意 `cx.spawn` 提供的是 `AsyncApp` 而非 `AsyncWindowContext` |

## 6. 本项目 GPUI 版本注意事项

- GPUI **v0.2.2**，gpui-component **v0.5.1**
- 已废弃的类型绝对不能使用：`Model<T>`, `View<T>`, `AppContext`, `ModelContext<T>`, `WindowContext`, `ViewContext<T>`
- `spawn` 方法接受 async 闭包：`cx.spawn(async move |cx| ...)`
- `Entity::new()` 已废弃 → 使用 `cx.new(|cx| T { ... })`
- `Window` 作为显式参数传递：`fn render(&mut self, window: &mut Window, cx: &mut Context<Self>)`
