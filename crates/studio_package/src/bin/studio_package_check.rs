//! `studio_package_check <package_dir> [--limits <limits_file>]` — JSON verdict on stdout.

use std::path::Path;
use std::process::ExitCode;

use studio_package::{check_package, Limits};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut package_dir: Option<&str> = None;
    let mut limits_path: Option<&str> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--limits" => {
                i += 1;
                limits_path = args.get(i).map(String::as_str);
            }
            other => package_dir = Some(other),
        }
        i += 1;
    }
    let Some(dir) = package_dir else {
        eprintln!("usage: studio_package_check <package_dir> [--limits <limits_file>]");
        return ExitCode::from(2);
    };
    let limits = match limits_path {
        Some(p) => match Limits::load(Path::new(p)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        },
        None => {
            let default = Path::new("assets/configs/buildings/studio_package_limits_v1.json");
            if !default.is_file() {
                eprintln!("limits file not found at {}; using built-in defaults", default.display());
            }
            Limits::load_or_default(default)
        }
    };
    let report = match check_package(Path::new(dir), &limits) {
        Ok(report) => report,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match serde_json::to_string(&report) {
        Ok(json) => println!("{json}"),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    }
    if report.ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

