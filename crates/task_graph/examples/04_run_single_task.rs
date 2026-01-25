//! Example 04: Run Single Task with Dependencies
//!
//! This example demonstrates how to run a specific task and have the executor
//! automatically run all of its dependencies first. This is useful when you
//! only need a subset of functionality to be initialized.
//!
//! Run with: cargo run -p task_graph --example 04_run_single_task

use gpui::App;
use task_graph::{TaskExecutor, TaskGraph, define_boot_task};

// Level 0: No dependencies
define_boot_task! {
    id: "core_runtime",
    run: |_cx: &mut App| {
        println!("[core_runtime] Initializing core runtime...");
        println!("[core_runtime] Core runtime ready!");
        None
    },
}

// Level 1: Depends on core_runtime
define_boot_task! {
    id: "memory_allocator",
    dependencies: ["core_runtime"],
    run: |_cx: &mut App| {
        println!("[memory_allocator] Setting up custom memory allocator...");
        println!("[memory_allocator] Memory allocator configured!");
        None
    },
}

// Level 1: Depends on core_runtime
define_boot_task! {
    id: "thread_pool",
    dependencies: ["core_runtime"],
    run: |_cx: &mut App| {
        println!("[thread_pool] Creating thread pool with 4 workers...");
        println!("[thread_pool] Thread pool ready!");
        None
    },
}

// Level 2: Depends on memory_allocator and thread_pool
define_boot_task! {
    id: "task_scheduler",
    dependencies: ["memory_allocator", "thread_pool"],
    run: |_cx: &mut App| {
        println!("[task_scheduler] Initializing task scheduler...");
        println!("[task_scheduler] Task scheduler ready!");
        None
    },
}

// Level 3: Depends on task_scheduler
define_boot_task! {
    id: "plugin_system",
    dependencies: ["task_scheduler"],
    run: |_cx: &mut App| {
        println!("[plugin_system] Loading plugin system...");
        println!("[plugin_system] Plugin system ready!");
        None
    },
}

// Independent task - not in the main dependency chain
define_boot_task! {
    id: "telemetry",
    dependencies: ["core_runtime"],
    run: |_cx: &mut App| {
        println!("[telemetry] Setting up telemetry...");
        println!("[telemetry] Telemetry ready!");
        None
    },
}

fn main() {
    let graph = TaskGraph::new();

    println!("=== Run Single Task Example ===\n");

    println!("Full dependency graph:");
    println!("  core_runtime");
    println!("    ├── memory_allocator");
    println!("    │     └── task_scheduler (also depends on thread_pool)");
    println!("    │           └── plugin_system");
    println!("    ├── thread_pool");
    println!("    │     └── task_scheduler");
    println!("    └── telemetry (independent branch)");

    println!("\nTotal registered tasks: {}", graph.task_count());
    println!("Full execution order: {:?}", graph.execution_order());

    println!("\n--- Running only 'task_scheduler' and its dependencies ---\n");

    gpui::Application::new().run(move |cx| {
        let mut executor = TaskExecutor::new();

        // Run only the task_scheduler task
        // This will automatically run its dependencies:
        // - core_runtime (no deps)
        // - memory_allocator (depends on core_runtime)
        // - thread_pool (depends on core_runtime)
        // - task_scheduler (depends on memory_allocator, thread_pool)
        //
        // Note: telemetry and plugin_system will NOT run
        let _task = executor.run_task("task_scheduler", cx);

        println!("\n--- After running task_scheduler ---");
        println!(
            "Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        println!("\nTask completion status:");
        for task_id in graph.execution_order() {
            let status = if executor.is_completed(task_id) {
                "✓ completed"
            } else {
                "○ not run"
            };
            println!("  {}: {}", task_id, status);
        }

        // Now let's run plugin_system which depends on task_scheduler
        println!("\n--- Now running 'plugin_system' ---\n");

        // Since task_scheduler is already completed, only plugin_system will run
        let _task = executor.run_task("plugin_system", cx);

        println!("\n--- After running plugin_system ---");
        println!(
            "Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        println!("\nFinal task completion status:");
        for task_id in graph.execution_order() {
            let status = if executor.is_completed(task_id) {
                "✓ completed"
            } else {
                "○ not run"
            };
            println!("  {}: {}", task_id, status);
        }

        // Notice that 'telemetry' is still not run because it's on a different branch

        cx.quit();
    });
}
