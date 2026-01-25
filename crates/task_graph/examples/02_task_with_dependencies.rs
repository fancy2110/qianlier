//! Example 02: Tasks with Dependencies
//!
//! This example demonstrates how to define boot tasks that depend on other tasks.
//! The TaskGraph ensures tasks are executed in the correct order based on their
//! dependency relationships.
//!
//! Run with: cargo run -p task_graph --example 02_task_with_dependencies

use gpui::App;
use task_graph::{TaskExecutor, TaskGraph, define_boot_task};

// Base task with no dependencies - this will run first
define_boot_task! {
    id: "database_connection",
    run: |_cx: &mut App| {
        println!("[database_connection] Establishing database connection...");
        println!("[database_connection] Connected to database!");
        None
    },
}

// Task that depends on database_connection
define_boot_task! {
    id: "user_service",
    dependencies: ["database_connection"],
    run: |_cx: &mut App| {
        println!("[user_service] Initializing user service...");
        println!("[user_service] User service ready!");
        None
    },
}

// Task that depends on database_connection
define_boot_task! {
    id: "product_service",
    dependencies: ["database_connection"],
    run: |_cx: &mut App| {
        println!("[product_service] Initializing product service...");
        println!("[product_service] Product service ready!");
        None
    },
}

// Task that depends on multiple tasks
define_boot_task! {
    id: "order_service",
    dependencies: ["user_service", "product_service"],
    run: |_cx: &mut App| {
        println!("[order_service] Initializing order service...");
        println!("[order_service] Order service ready!");
        None
    },
}

// Final task that depends on order_service
define_boot_task! {
    id: "api_server",
    dependencies: ["order_service"],
    run: |_cx: &mut App| {
        println!("[api_server] Starting API server...");
        println!("[api_server] API server listening on port 8080!");
        None
    },
}

fn main() {
    let graph = TaskGraph::new();

    println!("=== Tasks with Dependencies Example ===\n");

    println!("Dependency Graph:");
    println!("  database_connection (no dependencies)");
    println!("    ├── user_service");
    println!("    └── product_service");
    println!("         └── order_service (depends on both user_service and product_service)");
    println!("              └── api_server");

    println!("\nRegistered tasks: {}", graph.task_count());
    println!("Computed execution order: {:?}", graph.execution_order());
    println!(
        "Has circular dependency: {}",
        graph.has_circular_dependency()
    );

    println!("\n--- Running tasks in dependency order ---\n");

    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();

        // Run all tasks - they will execute in dependency order
        let _task = executor.run_all(cx);

        println!("\n--- Execution complete ---");
        println!(
            "Total tasks executed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        cx.quit();
    });
}
