// itefix.exe on Windows is the window, itefix on Linux the commands
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    std::process::exit(itefix::win::run_or_message(&args));
    #[cfg(not(windows))]
    std::process::exit(itefix::cli::main(&args));
}
