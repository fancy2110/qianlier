//! Example 06: Executor Reset
//!
//! This example demonstrates how to reset the TaskExecutor to allow re-running
//! tasks. This is useful for scenarios like hot-reloading, testing, or when
//! you need to reinitialize parts of your application.
//!
//! Run with: cargo run -p task_graph --example 06_executor_reset

use gpui::App;
use task_graph::{TaskExecutor, define_boot_task};

// Track execution count using a simple approach for demonstration
// In real applications, you might use AtomicUsize or other thread-safe counters

define_boot_task! {
    id: "init_graphics",
    run: |_cx: &mut App| {
        println!("[init_graphics] Initializing graphics subsystem...");
        println!("[init_graphics] Graphics ready!");
        None
    },
}

define_boot_task! {
    id: "init_audio",
    run: |_cx: &mut App| {
        println!("[init_audio] Initializing audio subsystem...");
        println!("[init_audio] Audio ready!");
        None
    },
}

define_boot_task! {
    id: "init_input",
    dependencies: ["init_graphics"],
    run: |_cx: &mut App| {
        println!("[init_input] Initializing input handling...");
        println!("[init_input] Input system ready!");
        None
    },
}

define_boot_task! {
    id: "init_game_engine",
    dependencies: ["init_graphics", "init_audio", "init_input"],
    run: |_cx: &mut App| {
        println!("[init_game_engine] Initializing game engine...");
        println!("[init_game_engine] Game engine ready!");
        None
    },
}

fn main() {
    println!("=== Executor Reset Example ===\n");

    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();

        // --- First Run ---
        println!("╔══════════════════════════════════════╗");
        println!("║         FIRST EXECUTION RUN          ║");
        println!("╚══════════════════════════════════════╝\n");

        let _task = executor.run_all(cx);

        println!("\nStatus after first run:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );
        print_completion_status(&executor);

        // --- Attempt to Run Again Without Reset ---
        println!("\n╔══════════════════════════════════════╗");
        println!("║  ATTEMPT TO RUN AGAIN (NO RESET)     ║");
        println!("╚══════════════════════════════════════╝\n");

        println!("Calling run_all again...");
        let _task = executor.run_all(cx);

        println!("(No tasks should have run - they're already marked as completed)");
        println!("\nStatus:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        // --- Reset and Run Again ---
        println!("\n╔══════════════════════════════════════╗");
        println!("║       RESET AND RUN AGAIN            ║");
        println!("╚══════════════════════════════════════╝\n");

        println!("Calling executor.reset()...");
        executor.reset();

        println!("Status after reset:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        println!("\nRunning all tasks again...\n");
        let _task = executor.run_all(cx);

        println!("\nStatus after second run:");
        println!(
            "  Completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );
        print_completion_status(&executor);

        // --- Partial Reset Demonstration ---
        println!("\n╔══════════════════════════════════════╗");
        println!("║    SELECTIVE RE-EXECUTION PATTERN    ║");
        println!("╚══════════════════════════════════════╝\n");

        println!("Reset the executor...");
        executor.reset();

        println!("Run only 'init_input' (and its dependencies)...\n");
        let _task = executor.run_task("init_input", cx);

        println!("\nStatus (partial execution):");
        print_completion_status(&executor);

        println!("\nNow run remaining tasks with run_all...\n");
        let _task = executor.run_all(cx);

        println!("\nFinal status:");
        print_completion_status(&executor);

        // --- Use Case: Hot Reload Simulation ---
        println!("\n╔══════════════════════════════════════╗");
        println!("║     USE CASE: HOT RELOAD PATTERN     ║");
        println!("╚══════════════════════════════════════╝\n");

        println!("Simulating a hot reload scenario...");
        println!("1. Configuration changed, need to reinitialize\n");

        // Reset to allow reinitialization
        executor.reset();

        println!("2. Reinitializing all systems...\n");
        let _task = executor.run_all(cx);

        println!("\n3. Hot reload complete!");
        println!("   All {} tasks reinitialized.", executor.completed_count());

        println!("\n=== Example Complete ===");
        cx.quit();
    });
}

fn print_completion_status(executor: &TaskExecutor) {
    let tasks = [
        "init_graphics",
        "init_audio",
        "init_input",
        "init_game_engine",
    ];

    for task_id in tasks {
        let status = if executor.is_completed(task_id) {
            "✓"
        } else {
            "○"
        };
        println!("  {} {}", status, task_id);
    }
}
