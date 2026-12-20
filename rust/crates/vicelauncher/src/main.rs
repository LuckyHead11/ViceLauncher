use std::env;
use std::process::ExitCode;

const HELP: &str = "\
ViceLauncher, headless

  --version   Print the version
  --help      This text
  --selftest  Run the headless self-test

More commands arrive with the desktop port. Exit codes: 0 ok, 1 failed, 2 usage.";

fn main() -> ExitCode {
    let first = env::args().nth(1);
    let Some(flag) = first else {
        eprintln!("Unknown command. Try --help.");
        return ExitCode::from(2);
    };

    match flag.to_ascii_lowercase().as_str() {
        "--version" => {
            println!("ViceLauncher {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        "--selftest" => {
            let log_path = vl_platform::app_local_root().join("selftest.log");
            let failures = vl_services::selftest::run(&log_path).clamp(0, 255);
            ExitCode::from(failures as u8)
        }
        _ => {
            eprintln!("Unknown command. Try --help.");
            ExitCode::from(2)
        }
    }
}
