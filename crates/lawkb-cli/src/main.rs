use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "lawkb", version, about = "Offline legal knowledge base")]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
    println!("lawkb foundation is ready");
}
