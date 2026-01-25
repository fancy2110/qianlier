# Task Graph

A dependency-aware task management library for GPUI applications. This crate provides a way to define, collect, and execute initialization tasks with automatic dependency resolution.

## Features

- **Declarative Task Definition**: Define boot tasks using the `define_boot_task!` macro
- **Automatic Collection**: Tasks are automatically collected at compile time via the `inventory` crate
- **Dependency Resolution**: Tasks are executed in topological order based on their dependencies
- **Async Support**: Tasks can perform synchronous or asynchronous work
- **Circular Dependency Detection**: The graph detects circular dependencies before execution
- **Selective Execution**: Run all tasks or specific tasks with their dependencies
- **Reset & Re-run**: Reset the executor to allow re-running tasks (useful for hot reload)

## Installation

Add to your `Cargo.toml`:

```toml
[dependencies]
task_graph = { path = "../task_graph" }
```

## Quick Start

### 1. Define a Simple Task

```rust
use gpui::App;
use task_graph::define_boot_task;

define_boot_task! {
    id: "init_logging",
    run: |_cx: &mut App| {
        println!("Logging initialized!");
        None // No async work
    },
}
```

### 2. Define a Task with Dependencies

```rust
define_boot_task! {
    id: "init_database",
    dependencies: ["init_logging", "init_config"],
    run: |_cx: &mut App| {
        println!("Database initialized!");
        None
    },
}
```

### 3. Define an Async Task

```rust
use std::future::Future;
use std::pin::Pin;

define_boot_task! {
    id: "fetch_remote_config",
    run: |_cx: &mut App| {
        let future: Pin<Box<dyn Future<Output = ()> + Send + 'static>> = Box::pin(async {
            // Async initialization work here
            println!("Remote config fetched!");
        });
        Some(future)
    },
}
```

### 4. Execute All Tasks

```rust
use task_graph::TaskExecutor;

fn main() {
    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();
        
        // Run all registered tasks in dependency order
        let task = executor.run_all(cx);
        task.detach();
        
        // Check completion status
        println!("Completed: {}/{}", executor.completed_count(), executor.total_count());
    });
}
```

## API Reference

### `define_boot_task!` Macro

Registers a boot task at compile time.

```rust
// Without dependencies
define_boot_task! {
    id: "task_name",
    run: |cx: &mut App| { ... },
}

// With dependencies
define_boot_task! {
    id: "task_name",
    dependencies: ["dep1", "dep2"],
    run: |cx: &mut App| { ... },
}
```

### `TaskGraph`

Manages the collection and ordering of tasks.

| Method | Description |
|--------|-------------|
| `new()` | Creates a new graph, collecting all registered tasks |
| `task_count()` | Returns the total number of registered tasks |
| `execution_order()` | Returns tasks in topological order |
| `get_task(id)` | Gets a task by its ID |
| `has_circular_dependency()` | Returns true if circular dependencies exist |

### `TaskExecutor`

Executes tasks in the correct order.

| Method | Description |
|--------|-------------|
| `new()` | Creates a new executor with a fresh TaskGraph |
| `from_graph(graph)` | Creates an executor from an existing TaskGraph |
| `run_all(cx)` | Runs all tasks in dependency order |
| `run_task(id, cx)` | Runs a specific task and its dependencies |
| `is_completed(id)` | Checks if a task has been executed |
| `completed_count()` | Returns the number of completed tasks |
| `total_count()` | Returns the total number of tasks |
| `reset()` | Clears completion state to allow re-running |

## Examples

Run the examples to see different usage patterns:

```bash
# Basic synchronous tasks
cargo run -p task_graph --example 01_basic_sync_task

# Tasks with dependencies
cargo run -p task_graph --example 02_task_with_dependencies

# Async tasks
cargo run -p task_graph --example 03_async_task

# Running a single task with its dependencies
cargo run -p task_graph --example 04_run_single_task

# Inspecting the task graph structure
cargo run -p task_graph --example 05_graph_inspection

# Resetting and re-running tasks
cargo run -p task_graph --example 06_executor_reset

# Multi-module task registration
cargo run -p task_graph --example 07_module_registration

# Error handling patterns
cargo run -p task_graph --example 08_error_handling
```

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                        Application                          │
├─────────────────────────────────────────────────────────────┤
│                       TaskExecutor                          │
│  ┌───────────────────────────────────────────────────────┐  │
│  │                      TaskGraph                        │  │
│  │  ┌─────────┐  ┌─────────┐  ┌─────────┐  ┌─────────┐  │  │
│  │  │ Task A  │──│ Task B  │──│ Task C  │──│ Task D  │  │  │
│  │  └─────────┘  └─────────┘  └─────────┘  └─────────┘  │  │
│  │       │            │            │            │       │  │
│  │       └────────────┴────────────┴────────────┘       │  │
│  │              (Topological Order)                     │  │
│  └───────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────┘
```

## Best Practices

1. **Use Namespaced IDs**: Prefix task IDs with module names to avoid conflicts
   ```rust
   id: "database::connect"
   id: "auth::init"
   ```

2. **Handle Errors Gracefully**: Tasks should handle their own errors and not panic
   ```rust
   run: |_cx: &mut App| {
       match initialize_something() {
           Ok(()) => println!("Success!"),
           Err(e) => println!("Failed: {}, using fallback", e),
       }
       None
   }
   ```

3. **Keep Tasks Focused**: Each task should do one thing well

4. **Document Dependencies**: Use constants for task IDs to make dependencies clear
   ```rust
   pub const TASK_INIT_DB: &str = "database::init";
   
   define_boot_task! {
       id: TASK_INIT_DB,
       // ...
   }
   ```

## Dependencies

This crate has minimal dependencies:

- `gpui` - For `App`, `Task`, and async spawning
- `inventory` - For compile-time task collection across crates

## License

See the repository root for license information.