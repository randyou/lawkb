fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    if let Err(error) = lawkb_worker::run(stdin, &mut stdout) {
        eprintln!("lawkb-worker I/O error: {error}");
        std::process::exit(1);
    }
}
