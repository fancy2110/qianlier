//! Example 08: Error Handling Patterns
//!
//! This example demonstrates various patterns for handling errors in boot tasks.
//! Since the TaskGraph is designed for initialization, proper error handling
//! ensures your application can gracefully handle startup failures.
//!
//! Run with: cargo run -p task_graph --example 08_error_handling
//!
//! Key patterns demonstrated:
//! 1. Tasks that can fail and report errors
//! 2. Using Result types within task functions
//! 3. Logging errors without panicking
//! 4. Conditional task execution based on previous results
//! 5. Graceful degradation when optional tasks fail

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::App;
use task_graph::{TaskExecutor, TaskGraph, define_boot_task};

// Global flags to simulate success/failure states
// In a real application, these would be proper state management
static DATABASE_CONNECTED: AtomicBool = AtomicBool::new(false);
static CACHE_AVAILABLE: AtomicBool = AtomicBool::new(false);
static CRITICAL_ERROR: AtomicBool = AtomicBool::new(false);

// ============================================================================
// Pattern 1: Task that handles internal errors gracefully
// ============================================================================

define_boot_task! {
    id: "init_database",
    run: |_cx: &mut App| {
        println!("[init_database] Attempting to connect to database...");

        // Simulate a database connection attempt that might fail
        let connection_result = simulate_database_connection();

        match connection_result {
            Ok(()) => {
                println!("[init_database] ✓ Database connected successfully!");
                DATABASE_CONNECTED.store(true, Ordering::SeqCst);
            }
            Err(e) => {
                println!("[init_database] ✗ Database connection failed: {}", e);
                println!("[init_database]   Will retry on next request...");
                // Don't panic - let the application continue with degraded functionality
            }
        }

        None
    },
}

// ============================================================================
// Pattern 2: Async task with error handling
// ============================================================================

define_boot_task! {
    id: "init_cache",
    run: |_cx: &mut App| {
        println!("[init_cache] Starting cache initialization...");

        let future: Pin<Box<dyn Future<Output = ()> + Send + 'static>> = Box::pin(async {
            // Simulate async cache initialization that might fail
            let cache_result = simulate_cache_init().await;

            match cache_result {
                Ok(()) => {
                    println!("[init_cache] ✓ Cache initialized successfully!");
                    CACHE_AVAILABLE.store(true, Ordering::SeqCst);
                }
                Err(e) => {
                    println!("[init_cache] ✗ Cache initialization failed: {}", e);
                    println!("[init_cache]   Application will run without caching.");
                    // Continue without cache - graceful degradation
                }
            }
        });

        Some(future)
    },
}

// ============================================================================
// Pattern 3: Task that checks prerequisites before running
// ============================================================================

define_boot_task! {
    id: "init_user_service",
    dependencies: ["init_database"],
    run: |_cx: &mut App| {
        println!("[init_user_service] Checking prerequisites...");

        // Check if database is available before proceeding
        if !DATABASE_CONNECTED.load(Ordering::SeqCst) {
            println!("[init_user_service] ⚠ Database not available!");
            println!("[init_user_service]   Using in-memory user store as fallback.");
            // Initialize fallback mechanism
            init_fallback_user_store();
        } else {
            println!("[init_user_service] ✓ Database available, using database-backed store.");
        }

        println!("[init_user_service] User service initialized!");
        None
    },
}

// ============================================================================
// Pattern 4: Critical task that sets error flag on failure
// ============================================================================

define_boot_task! {
    id: "init_security",
    dependencies: ["init_database"],
    run: |_cx: &mut App| {
        println!("[init_security] Initializing security subsystem...");

        let security_result = simulate_security_init();

        match security_result {
            Ok(()) => {
                println!("[init_security] ✓ Security subsystem initialized!");
            }
            Err(e) => {
                println!("[init_security] ✗ CRITICAL: Security initialization failed: {}", e);
                println!("[init_security]   Setting critical error flag.");
                CRITICAL_ERROR.store(true, Ordering::SeqCst);
                // In a real app, you might want to prevent further initialization
            }
        }

        None
    },
}

// ============================================================================
// Pattern 5: Task that checks for critical errors before proceeding
// ============================================================================

define_boot_task! {
    id: "start_api_server",
    dependencies: ["init_user_service", "init_security", "init_cache"],
    run: |_cx: &mut App| {
        println!("[start_api_server] Preparing to start API server...");

        // Check for critical errors before starting the server
        if CRITICAL_ERROR.load(Ordering::SeqCst) {
            println!("[start_api_server] ✗ Cannot start server due to critical errors!");
            println!("[start_api_server]   Please check the logs and fix the issues.");
            return None;
        }

        // Report the state of optional dependencies
        let cache_status = if CACHE_AVAILABLE.load(Ordering::SeqCst) {
            "enabled"
        } else {
            "disabled (running without cache)"
        };

        let db_status = if DATABASE_CONNECTED.load(Ordering::SeqCst) {
            "connected"
        } else {
            "using fallback"
        };

        println!("[start_api_server] Starting server with:");
        println!("[start_api_server]   - Database: {}", db_status);
        println!("[start_api_server]   - Cache: {}", cache_status);
        println!("[start_api_server] ✓ API server started on port 8080!");

        None
    },
}

// ============================================================================
// Pattern 6: Cleanup/recovery task that runs after errors
// ============================================================================

define_boot_task! {
    id: "post_init_health_check",
    dependencies: ["start_api_server"],
    run: |_cx: &mut App| {
        println!("\n[health_check] Running post-initialization health check...");

        let mut issues = Vec::new();

        if !DATABASE_CONNECTED.load(Ordering::SeqCst) {
            issues.push("Database connection unavailable");
        }

        if !CACHE_AVAILABLE.load(Ordering::SeqCst) {
            issues.push("Cache layer unavailable");
        }

        if CRITICAL_ERROR.load(Ordering::SeqCst) {
            issues.push("Critical error occurred during startup");
        }

        if issues.is_empty() {
            println!("[health_check] ✓ All systems operational!");
        } else {
            println!("[health_check] ⚠ System started with {} issue(s):", issues.len());
            for issue in &issues {
                println!("[health_check]   - {}", issue);
            }
            println!("[health_check] The application is running in degraded mode.");
        }

        None
    },
}

// ============================================================================
// Simulation functions
// ============================================================================

// Set these to true to simulate failures
const SIMULATE_DB_FAILURE: bool = false;
const SIMULATE_CACHE_FAILURE: bool = false;

fn simulate_database_connection() -> Result<(), &'static str> {
    // Simulate a database connection attempt that might fail
    // Change SIMULATE_DB_FAILURE to true to test failure handling
    if SIMULATE_DB_FAILURE {
        Err("Connection refused: localhost:5432")
    } else {
        Ok(())
    }
}

async fn simulate_cache_init() -> Result<(), &'static str> {
    // Simulate cache initialization
    // Change SIMULATE_CACHE_FAILURE to true to test failure handling
    if SIMULATE_CACHE_FAILURE {
        Err("Redis connection timeout")
    } else {
        Ok(())
    }
}

fn simulate_security_init() -> Result<(), &'static str> {
    // Security initialization - typically should not fail
    Ok(())
}

fn init_fallback_user_store() {
    println!("[init_user_service]   Fallback: In-memory store initialized with 0 users.");
}

// ============================================================================
// Main function
// ============================================================================

fn main() {
    println!("=== Error Handling Patterns Example ===\n");

    println!("This example demonstrates error handling patterns in boot tasks.");
    println!("By default, all tasks succeed. To simulate failures, modify the");
    println!("constants at the top of the simulation functions section:");
    println!("  - SIMULATE_DB_FAILURE: bool = true");
    println!("  - SIMULATE_CACHE_FAILURE: bool = true\n");

    let graph = TaskGraph::new();

    println!("Error Handling Patterns Demonstrated:");
    println!("┌────────────────────────────────────────────────────────────────┐");
    println!("│ 1. Internal error handling with Result types                   │");
    println!("│ 2. Async tasks with error handling                             │");
    println!("│ 3. Prerequisite checking before task execution                 │");
    println!("│ 4. Critical error flags for blocking failures                  │");
    println!("│ 5. Conditional execution based on error state                  │");
    println!("│ 6. Post-initialization health checks                           │");
    println!("└────────────────────────────────────────────────────────────────┘");

    println!("\nRegistered tasks: {}", graph.task_count());
    println!("Execution order: {:?}\n", graph.execution_order());

    println!("{}", "═".repeat(65));
    println!("Starting Application with Error Handling...");
    println!("{}\n", "═".repeat(65));

    gpui::Application::new().run(|cx| {
        // Reset global state for clean run
        DATABASE_CONNECTED.store(false, Ordering::SeqCst);
        CACHE_AVAILABLE.store(false, Ordering::SeqCst);
        CRITICAL_ERROR.store(false, Ordering::SeqCst);

        let mut executor = TaskExecutor::new();

        // Run all tasks - errors are handled within each task
        let _task = executor.run_all(cx);

        println!("\n{}", "═".repeat(65));
        println!("Initialization Complete");
        println!("{}", "═".repeat(65));

        // Final status report
        println!("\nFinal System State:");
        println!(
            "  Database:       {}",
            if DATABASE_CONNECTED.load(Ordering::SeqCst) {
                "✓ Connected"
            } else {
                "○ Using fallback"
            }
        );
        println!(
            "  Cache:          {}",
            if CACHE_AVAILABLE.load(Ordering::SeqCst) {
                "✓ Available"
            } else {
                "○ Disabled"
            }
        );
        println!(
            "  Critical Error: {}",
            if CRITICAL_ERROR.load(Ordering::SeqCst) {
                "✗ Yes"
            } else {
                "✓ None"
            }
        );

        println!(
            "\nTasks completed: {}/{}",
            executor.completed_count(),
            executor.total_count()
        );

        // Demonstrate that the application can report its health status
        let health_status = if CRITICAL_ERROR.load(Ordering::SeqCst) {
            "UNHEALTHY"
        } else if !DATABASE_CONNECTED.load(Ordering::SeqCst)
            || !CACHE_AVAILABLE.load(Ordering::SeqCst)
        {
            "DEGRADED"
        } else {
            "HEALTHY"
        };

        println!("\nOverall Application Health: {}", health_status);

        println!("\n=== Example Complete ===");
        cx.quit();
    });
}
