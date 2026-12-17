// itefix-cli.exe: the commands in a console. a double click on it walks through status and fix
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cfg!(windows) && args.is_empty() {
        let get = itefix::cli::fetch_get();
        let mut inp = |p: &str| itefix::hooks::input(p);
        std::process::exit(itefix::cli::double_click_mode(None, None, &get, &mut inp, true));
    }
    std::process::exit(itefix::cli::main(&args));
}
