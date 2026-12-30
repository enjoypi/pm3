use clap::Parser as _;

fn main() -> std::process::ExitCode {
    let cli = frameworks::cli::Cli::parse();
    let runtime = frameworks::runtime_for(&cli.command).expect("cannot build the tokio runtime");
    runtime.block_on(frameworks::cli::run(cli))
}
