//! Example 03: Async Tasks
//!
//! This example demonstrates how to define boot tasks that perform asynchronous
//! operations. Async tasks return a boxed future that will be awaited during
//! execution.
//!
//! Run with: cargo run -p task_graph --example 03_async_task

use std::future::Future;
use std::pin::Pin;

use gpui::App;
use task_graph::{TaskExecutor, TaskGraph, define_boot_task};

// Define an async task that simulates loading data from a remote source.
// Async tasks return `Some(Box::pin(async { ... }))` instead of `None`.
define_boot_task! {
    id: "fetch_remote_config",
    run: |_cx: &mut App| {
        println!("[fetch_remote_config] Starting async config fetch...");

        // Return a boxed future for async work
        let future: Pin<Box<dyn Future<Output = ()> + Send + 'static>> = Box::pin(async {
            // Simulate network delay
            println!("[fetch_remote_config] Fetching configuration from server...");
            // In a real application, you might use:
            // async_std::task::sleep(Duration::from_millis(100)).await;
            println!("[fetch_remote_config] Remote configuration loaded!");
        });

        Some(future)
    },
}

// Define another async task that depends on the config
define_boot_task! {
    id: "initialize_cache",
    dependencies: ["fetch_remote_config"],
    run: |_cx: &mut App| {
        println!("[initialize_cache] Starting async cache initialization...");

        let future: Pin<Box<dyn Future<Output = ()> + Send + 'static>> = Box::pin(async {
            println!("[initialize_cache] Warming up cache...");
            // Simulate cache warming
            println!("[initialize_cache] Cache initialized with 1000 entries!");
        });

        Some(future)
    },
}

// A sync task that depends on an async task
define_boot_task! {
    id: "start_background_jobs",
    dependencies: ["initialize_cache"],
    run: |_cx: &mut App| {
        println!("[start_background_jobs] Starting background job scheduler...");
        println!("[start_background_jobs] Background jobs scheduled!");
        None
    },
}

// Helper function to create async task futures more ergonomically
fn async_task<F>(f: F) -> Option<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>
where
    F: Future<Output = ()> + Send + 'static,
{
    Some(Box::pin(f))
}

// Example using the helper function
define_boot_task! {
    id: "connect_websocket",
    dependencies: ["fetch_remote_config"],
    run: |_cx: &mut App| {
        println!("[connect_websocket] Establishing WebSocket connection...");

        async_task(async {
            println!("[connect_websocket] WebSocket handshake in progress...");
            println!("[connect_websocket] WebSocket connected!");
        })
    },
}

fn main() {
    let graph = TaskGraph::new();

    println!("=== Async Tasks Example ===\n");

    println!("Task types in this example:");
    println!("  - fetch_remote_config: async (returns Future)");
    println!("  - initialize_cache: async (depends on fetch_remote_config)");
    println!("  - connect_websocket: async (depends on fetch_remote_config)");
    println!("  - start_background_jobs: sync (depends on initialize_cache)");

    println!("\nRegistered tasks: {}", graph.task_count());
    println!("Execution order: {:?}", graph.execution_order());

    println!("\n--- Running async and sync tasks ---\n");

    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();

        // run_all handles both sync and async tasks
        // Sync tasks execute immediately, async tasks are spawned
        let task = executor.run_all(cx);

        // The returned Task can be:
        // - Awaited in an async context
        // - Detached to run in the background
        // - Stored to cancel later if needed
        task.detach();

        println!("\n--- Tasks dispatched ---");
        println!(
            "Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        // Note: Async tasks may still be running after run_all returns
        // The executor marks tasks as "completed" once they're dispatched,
        // not when their async work finishes.

        cx.quit();
    });
}
