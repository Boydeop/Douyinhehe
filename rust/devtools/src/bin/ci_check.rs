fn main() {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    match douyin_devtools::check::run(&arguments) {
        Ok(status) => std::process::exit(status),
        Err(error) => {
            eprintln!("{error:#}");
            std::process::exit(2);
        }
    }
}
