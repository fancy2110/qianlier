//! Example 01: Basic Synchronous Task
//!
//! This example demonstrates how to define and register a simple synchronous
//! boot task that doesn't have any dependencies and doesn't perform async work.
//!
//! Run with: cargo run -p task_graph --example 01_basic_sync_task

use gpui::App;
use task_graph::{TaskExecutor, TaskGraph, define_boot_task};

// Define a simple synchronous task with no dependencies.
// The task function receives `&mut App` and returns `None` to indicate
// no async work needs to be done.
define_boot_task! {
    id: "init_config",
    run: |_cx: &mut App| {
        println!("[init_config] Loading configuration...");
        println!("[init_config] Configuration loaded successfully!");
        None
    },
}

// Define another synchronous task
define_boot_task! {
    id: "init_logging",
    run: |_cx: &mut App| {
        println!("[init_logging] Setting up logging system...");
        println!("[init_logging] Logging system ready!");
        None
    },
}

fn main() {
    // Create a TaskGraph to inspect registered tasks
    let graph = TaskGraph::new();

    println!("=== Basic Synchronous Task Example ===\n");

    // Display all registered tasks
    println!("Registered tasks: {}", graph.task_count());
    println!("Execution order: {:?}", graph.execution_order());
    println!(
        "Has circular dependency: {}",
        graph.has_circular_dependency()
    );

    println!("\n--- Running tasks with gpui ---\n");

    // Run the tasks using gpui's App context
    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();

        println!("Before execution:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        // Run all registered tasks
        let _task = executor.run_all(cx);

        println!("\nAfter execution:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        // Check if specific tasks are completed
        println!("\nTask status:");
        println!(
            "  init_config completed: {}",
            executor.is_completed("init_config")
        );
        println!(
            "  init_logging completed: {}",
            executor.is_completed("init_logging")
        );

        cx.quit();
    });
}
