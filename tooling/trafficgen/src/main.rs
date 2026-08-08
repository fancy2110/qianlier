//! Offline traffic driver for Qianlier.
//!
//! Replaces the "start the app and browse with a real client" step in the
//! verification loop. `trafficgen` owns a local origin, a synthetic proxy client,
//! and a real `ProxyRuntime`, so capture behavior can be asserted without a
//! human, a device, or internet access.
//!
//! ```text
//! trafficgen verify                 # replay every scenario and assert records
//! trafficgen verify --filter json   # replay scenarios whose key contains "json"
//! trafficgen export-fixtures        # print the scenario corpus as JSON
//! trafficgen list                   # list scenario keys and intents
//! ```

mod client;
mod origin;
mod verify;

use std::process::ExitCode;

use anyhow::{Result, bail};

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("trafficgen: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("verify");

    match command {
        "verify" => {
            let filter = parse_filter(&args)?;
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            let report = runtime.block_on(verify::run(filter.as_deref()))?;
            print_report(&report);
            Ok(report.is_success())
        }
        "export-fixtures" => {
            let scenarios = proxy::fixtures::traffic_scenarios();
            println!("{}", serde_json::to_string_pretty(&scenarios)?);
            Ok(true)
        }
        "list" => {
            for scenario in proxy::fixtures::traffic_scenarios() {
                println!("{:<26} {}", scenario.key, scenario.intent);
            }
            Ok(true)
        }
        "--help" | "-h" | "help" => {
            print_usage();
            Ok(true)
        }
        other => bail!("unknown command `{other}`; try `trafficgen --help`"),
    }
}

fn parse_filter(args: &[String]) -> Result<Option<String>> {
    let mut iter = args.iter().skip(1);
    let Some(arg) = iter.next() else {
        return Ok(None);
    };
    if arg != "--filter" {
        bail!("unexpected argument `{arg}`");
    }
    let Some(value) = iter.next() else {
        bail!("--filter needs a value");
    };
    if let Some(extra) = iter.next() {
        bail!("unexpected argument `{extra}`");
    }
    Ok(Some(value.clone()))
}

fn print_report(report: &verify::RunReport) {
    println!("Qianlier offline traffic verification");
    println!("-------------------------------------");
    for scenario in &report.scenarios {
        if scenario.skipped {
            println!("SKIP  {:<26} {}", scenario.key, scenario.intent);
            continue;
        }
        if scenario.failures.is_empty() {
            println!("PASS  {:<26} {}", scenario.key, scenario.intent);
            continue;
        }
        println!("FAIL  {:<26} {}", scenario.key, scenario.intent);
        for failure in &scenario.failures {
            println!("        - {failure}");
        }
    }
    println!(
        "\npassed={} failed={} skipped={}",
        report.passed(),
        report.failed(),
        report.skipped()
    );
}

fn print_usage() {
    println!("trafficgen — offline traffic driver for Qianlier");
    println!();
    println!("Commands:");
    println!("  verify [--filter <substring>]  Replay fixture scenarios and assert records");
    println!("  export-fixtures                Print the scenario corpus as JSON");
    println!("  list                           List scenario keys and intents");
}
