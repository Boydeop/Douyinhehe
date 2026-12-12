use clap::{CommandFactory, Parser};
use std::process::ExitCode;
fn main() -> ExitCode {
    let args = douyin_f2_worker::Args::parse();
    if let Err(error) = douyin_f2_worker::validate_request(&args) {
        douyin_f2_worker::Args::command()
            .error(clap::error::ErrorKind::ValueValidation, error.to_string())
            .exit();
    }
    let result =
        douyin_f2_worker::discover_engine().and_then(|engine| douyin_f2_worker::run(args, &engine));
    match result {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
