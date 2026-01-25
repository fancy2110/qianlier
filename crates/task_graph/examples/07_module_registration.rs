//! Example 07: Module Registration
//!
//! This example demonstrates how different modules in your application can
//! independently register their own boot tasks. Each module defines its tasks
//! using the `define_boot_task!` macro, and all tasks are automatically
//! collected at compile time via the `inventory` crate.
//!
//! This pattern allows for modular, decoupled initialization where each
//! subsystem manages its own startup requirements.
//!
//! Run with: cargo run -p task_graph --example 07_module_registration

use task_graph::{TaskExecutor, TaskGraph};

// ============================================================================
// Module: core
// The foundational module that other modules depend on
// ============================================================================
mod core {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_INIT_CORE: &str = "core::init";

    define_boot_task! {
        id: "core::init",
        run: |_cx: &mut App| {
            println!("[core] Initializing core systems...");
            println!("[core] - Memory management: OK");
            println!("[core] - Event loop: OK");
            println!("[core] Core initialization complete!");
            None
        },
    }
}

// ============================================================================
// Module: logging
// Provides logging infrastructure
// ============================================================================
mod logging {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_INIT_LOGGING: &str = "logging::init";

    define_boot_task! {
        id: "logging::init",
        dependencies: ["core::init"],
        run: |_cx: &mut App| {
            println!("[logging] Setting up logging infrastructure...");
            println!("[logging] - Console logger: enabled");
            println!("[logging] - File logger: enabled (app.log)");
            println!("[logging] - Log level: DEBUG");
            println!("[logging] Logging ready!");
            None
        },
    }
}

// ============================================================================
// Module: config
// Handles configuration loading and management
// ============================================================================
mod config {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_LOAD_CONFIG: &str = "config::load";
    pub const TASK_VALIDATE_CONFIG: &str = "config::validate";

    define_boot_task! {
        id: "config::load",
        dependencies: ["logging::init"],
        run: |_cx: &mut App| {
            println!("[config] Loading configuration files...");
            println!("[config] - config.toml: loaded");
            println!("[config] - secrets.env: loaded");
            println!("[config] Configuration loaded!");
            None
        },
    }

    define_boot_task! {
        id: "config::validate",
        dependencies: ["config::load"],
        run: |_cx: &mut App| {
            println!("[config] Validating configuration...");
            println!("[config] - Required fields: present");
            println!("[config] - Value ranges: valid");
            println!("[config] Configuration validated!");
            None
        },
    }
}

// ============================================================================
// Module: database
// Database connection and setup
// ============================================================================
mod database {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_CONNECT_DB: &str = "database::connect";
    pub const TASK_RUN_MIGRATIONS: &str = "database::migrations";

    define_boot_task! {
        id: "database::connect",
        dependencies: ["config::validate", "logging::init"],
        run: |_cx: &mut App| {
            println!("[database] Connecting to database...");
            println!("[database] - Host: localhost:5432");
            println!("[database] - Database: myapp");
            println!("[database] - Connection pool: 10 connections");
            println!("[database] Database connected!");
            None
        },
    }

    define_boot_task! {
        id: "database::migrations",
        dependencies: ["database::connect"],
        run: |_cx: &mut App| {
            println!("[database] Running migrations...");
            println!("[database] - Migration 001: users table");
            println!("[database] - Migration 002: sessions table");
            println!("[database] - Migration 003: audit_log table");
            println!("[database] All migrations complete!");
            None
        },
    }
}

// ============================================================================
// Module: cache
// Caching layer setup
// ============================================================================
mod cache {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_INIT_CACHE: &str = "cache::init";

    define_boot_task! {
        id: "cache::init",
        dependencies: ["config::validate"],
        run: |_cx: &mut App| {
            println!("[cache] Initializing cache layer...");
            println!("[cache] - Backend: Redis");
            println!("[cache] - Max memory: 256MB");
            println!("[cache] - TTL: 3600s");
            println!("[cache] Cache layer ready!");
            None
        },
    }
}

// ============================================================================
// Module: auth
// Authentication and authorization
// ============================================================================
mod auth {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_INIT_AUTH: &str = "auth::init";

    define_boot_task! {
        id: "auth::init",
        dependencies: ["database::migrations", "cache::init"],
        run: |_cx: &mut App| {
            println!("[auth] Initializing authentication system...");
            println!("[auth] - JWT secret: loaded");
            println!("[auth] - Token expiry: 24h");
            println!("[auth] - OAuth providers: GitHub, Google");
            println!("[auth] Authentication system ready!");
            None
        },
    }
}

// ============================================================================
// Module: api
// API server setup
// ============================================================================
mod api {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_INIT_ROUTES: &str = "api::routes";
    pub const TASK_START_SERVER: &str = "api::server";

    define_boot_task! {
        id: "api::routes",
        dependencies: ["auth::init"],
        run: |_cx: &mut App| {
            println!("[api] Registering API routes...");
            println!("[api] - GET  /api/v1/users");
            println!("[api] - POST /api/v1/users");
            println!("[api] - GET  /api/v1/users/:id");
            println!("[api] - PUT  /api/v1/users/:id");
            println!("[api] - DELETE /api/v1/users/:id");
            println!("[api] Routes registered!");
            None
        },
    }

    define_boot_task! {
        id: "api::server",
        dependencies: ["api::routes"],
        run: |_cx: &mut App| {
            println!("[api] Starting API server...");
            println!("[api] - Binding to 0.0.0.0:8080");
            println!("[api] - Workers: 4");
            println!("[api] API server started!");
            None
        },
    }
}

// ============================================================================
// Module: plugins (optional feature)
// Plugin system that can be enabled/disabled
// ============================================================================
mod plugins {
    use gpui::App;
    use task_graph::define_boot_task;

    pub const TASK_DISCOVER_PLUGINS: &str = "plugins::discover";
    pub const TASK_LOAD_PLUGINS: &str = "plugins::load";

    define_boot_task! {
        id: "plugins::discover",
        dependencies: ["config::validate"],
        run: |_cx: &mut App| {
            println!("[plugins] Discovering plugins...");
            println!("[plugins] - Scanning ./plugins directory");
            println!("[plugins] - Found: analytics-plugin v1.0");
            println!("[plugins] - Found: export-plugin v2.1");
            println!("[plugins] Plugin discovery complete!");
            None
        },
    }

    define_boot_task! {
        id: "plugins::load",
        dependencies: ["plugins::discover", "api::routes"],
        run: |_cx: &mut App| {
            println!("[plugins] Loading plugins...");
            println!("[plugins] - analytics-plugin: loaded");
            println!("[plugins] - export-plugin: loaded");
            println!("[plugins] All plugins loaded!");
            None
        },
    }
}

fn main() {
    println!("=== Module Registration Example ===\n");

    let graph = TaskGraph::new();

    // Display the module structure
    println!("Application Module Structure:");
    println!("┌─────────────────────────────────────────────────────────┐");
    println!("│  core::init                                             │");
    println!("│    └── logging::init                                    │");
    println!("│          └── config::load                               │");
    println!("│                └── config::validate                     │");
    println!("│                      ├── database::connect              │");
    println!("│                      │     └── database::migrations     │");
    println!("│                      │           └── auth::init ────┐   │");
    println!("│                      ├── cache::init ───────────────┘   │");
    println!("│                      │     └── auth::init               │");
    println!("│                      │           └── api::routes        │");
    println!("│                      │                 └── api::server  │");
    println!("│                      └── plugins::discover              │");
    println!("│                            └── plugins::load            │");
    println!("└─────────────────────────────────────────────────────────┘");

    println!("\nRegistered Tasks by Module:");
    println!("  core:     {}", core::TASK_INIT_CORE);
    println!("  logging:  {}", logging::TASK_INIT_LOGGING);
    println!(
        "  config:   {}, {}",
        config::TASK_LOAD_CONFIG,
        config::TASK_VALIDATE_CONFIG
    );
    println!(
        "  database: {}, {}",
        database::TASK_CONNECT_DB,
        database::TASK_RUN_MIGRATIONS
    );
    println!("  cache:    {}", cache::TASK_INIT_CACHE);
    println!("  auth:     {}", auth::TASK_INIT_AUTH);
    println!(
        "  api:      {}, {}",
        api::TASK_INIT_ROUTES,
        api::TASK_START_SERVER
    );
    println!(
        "  plugins:  {}, {}",
        plugins::TASK_DISCOVER_PLUGINS,
        plugins::TASK_LOAD_PLUGINS
    );

    println!("\nTotal tasks registered: {}", graph.task_count());
    println!("Computed execution order:");
    for (i, task_id) in graph.execution_order().iter().enumerate() {
        println!("  {:2}. {}", i + 1, task_id);
    }

    println!("\n{}", "─".repeat(60));
    println!("Starting Application Boot Sequence...");
    println!("{}\n", "─".repeat(60));

    gpui::Application::new().run(|cx| {
        let mut executor = TaskExecutor::new();

        // Run all tasks from all modules
        let _task = executor.run_all(cx);

        println!("\n{}", "─".repeat(60));
        println!("Boot Sequence Complete!");
        println!("{}", "─".repeat(60));

        println!(
            "\nAll {} tasks from {} modules executed successfully!",
            executor.completed_count(),
            8 // number of modules
        );

        // Demonstrate that modules can check task status
        println!("\nModule Status Check:");
        let module_tasks = [
            ("core", vec![core::TASK_INIT_CORE]),
            ("logging", vec![logging::TASK_INIT_LOGGING]),
            (
                "config",
                vec![config::TASK_LOAD_CONFIG, config::TASK_VALIDATE_CONFIG],
            ),
            (
                "database",
                vec![database::TASK_CONNECT_DB, database::TASK_RUN_MIGRATIONS],
            ),
            ("cache", vec![cache::TASK_INIT_CACHE]),
            ("auth", vec![auth::TASK_INIT_AUTH]),
            ("api", vec![api::TASK_INIT_ROUTES, api::TASK_START_SERVER]),
            (
                "plugins",
                vec![plugins::TASK_DISCOVER_PLUGINS, plugins::TASK_LOAD_PLUGINS],
            ),
        ];

        for (module_name, tasks) in module_tasks {
            let all_complete = tasks.iter().all(|t| executor.is_completed(t));
            let status = if all_complete { "✓" } else { "○" };
            println!("  {} {} module initialized", status, module_name);
        }

        cx.quit();
    });
}
