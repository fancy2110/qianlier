//! Example 05: Graph Inspection
//!
//! This example demonstrates how to inspect the TaskGraph to understand
//! the structure of registered tasks, their dependencies, and the computed
//! execution order. This is useful for debugging and visualization.
//!
//! Run with: cargo run -p task_graph --example 05_graph_inspection

use gpui::App;
use task_graph::{TaskGraph, define_boot_task};

// Define a set of tasks with various dependency relationships

define_boot_task! {
    id: "logger",
    run: |_cx: &mut App| {
        println!("Logger initialized");
        None
    },
}

define_boot_task! {
    id: "config",
    run: |_cx: &mut App| {
        println!("Config loaded");
        None
    },
}

define_boot_task! {
    id: "database",
    dependencies: ["logger", "config"],
    run: |_cx: &mut App| {
        println!("Database connected");
        None
    },
}

define_boot_task! {
    id: "cache",
    dependencies: ["config"],
    run: |_cx: &mut App| {
        println!("Cache initialized");
        None
    },
}

define_boot_task! {
    id: "auth_service",
    dependencies: ["database", "cache"],
    run: |_cx: &mut App| {
        println!("Auth service ready");
        None
    },
}

define_boot_task! {
    id: "api_gateway",
    dependencies: ["auth_service"],
    run: |_cx: &mut App| {
        println!("API gateway ready");
        None
    },
}

define_boot_task! {
    id: "metrics",
    dependencies: ["logger"],
    run: |_cx: &mut App| {
        println!("Metrics collector ready");
        None
    },
}

fn main() {
    println!("=== Graph Inspection Example ===\n");

    // Create the task graph - this collects all registered tasks
    let graph = TaskGraph::new();

    // 1. Get the total number of registered tasks
    println!("1. Task Count");
    println!("   Total registered tasks: {}", graph.task_count());

    // 2. Check for circular dependencies
    println!("\n2. Circular Dependency Check");
    if graph.has_circular_dependency() {
        println!("   ⚠ WARNING: Circular dependency detected!");
        println!("   Some tasks may not be executed.");
    } else {
        println!("   ✓ No circular dependencies found.");
    }

    // 3. Get the computed execution order
    println!("\n3. Execution Order (Topological Sort)");
    println!("   Tasks will execute in this order:");
    for (index, task_id) in graph.execution_order().iter().enumerate() {
        println!("   {}. {}", index + 1, task_id);
    }

    // 4. Inspect individual tasks
    println!("\n4. Individual Task Details");
    let tasks_to_inspect = ["logger", "database", "auth_service", "nonexistent"];
    for task_id in tasks_to_inspect {
        match graph.get_task(task_id) {
            Some(task) => {
                println!("   Task: '{}'", task.id);
                if task.dependencies.is_empty() {
                    println!("      Dependencies: (none)");
                } else {
                    println!("      Dependencies: {:?}", task.dependencies);
                }
            }
            None => {
                println!("   Task: '{}' - NOT FOUND", task_id);
            }
        }
    }

    // 5. Build a dependency visualization
    println!("\n5. Dependency Visualization");
    println!("   (Tasks shown with their direct dependencies)\n");

    for task_id in graph.execution_order() {
        if let Some(task) = graph.get_task(task_id) {
            if task.dependencies.is_empty() {
                println!("   [{}] (root task)", task.id);
            } else {
                let deps: Vec<&str> = task.dependencies.to_vec();
                println!("   [{}] <- {:?}", task.id, deps);
            }
        }
    }

    // 6. Calculate task levels (distance from root)
    println!("\n6. Task Levels (depth from root tasks)");
    let mut levels: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();

    // First pass: assign level 0 to root tasks
    for task_id in graph.execution_order() {
        if let Some(task) = graph.get_task(task_id) {
            if task.dependencies.is_empty() {
                levels.insert(task_id, 0);
            }
        }
    }

    // Subsequent passes: calculate levels based on dependencies
    for task_id in graph.execution_order() {
        if let Some(task) = graph.get_task(task_id) {
            if !task.dependencies.is_empty() {
                let max_dep_level = task
                    .dependencies
                    .iter()
                    .filter_map(|dep| levels.get(dep))
                    .max()
                    .copied()
                    .unwrap_or(0);
                levels.insert(task_id, max_dep_level + 1);
            }
        }
    }

    // Display by level
    let max_level = levels.values().max().copied().unwrap_or(0);
    for level in 0..=max_level {
        let tasks_at_level: Vec<_> = levels
            .iter()
            .filter(|&(_, &l)| l == level)
            .map(|(&id, _)| id)
            .collect();
        println!("   Level {}: {:?}", level, tasks_at_level);
    }

    // 7. Identify leaf tasks (tasks that no other task depends on)
    println!("\n7. Leaf Tasks (no tasks depend on them)");
    let all_dependencies: std::collections::HashSet<&str> = graph
        .execution_order()
        .iter()
        .filter_map(|id| graph.get_task(id))
        .flat_map(|task| task.dependencies.iter().copied())
        .collect();

    let leaf_tasks: Vec<_> = graph
        .execution_order()
        .iter()
        .filter(|id| !all_dependencies.contains(*id))
        .collect();

    println!("   Leaf tasks: {:?}", leaf_tasks);

    // 8. Identify root tasks (tasks with no dependencies)
    println!("\n8. Root Tasks (no dependencies)");
    let root_tasks: Vec<_> = graph
        .execution_order()
        .iter()
        .filter_map(|id| graph.get_task(id))
        .filter(|task| task.dependencies.is_empty())
        .map(|task| task.id)
        .collect();

    println!("   Root tasks: {:?}", root_tasks);

    println!("\n=== Inspection Complete ===");
}
