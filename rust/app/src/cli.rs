use clap::{Arg, Command, value_parser};
use std::ffi::OsString;

/// The root command is dispatched to the native argparse-compatible parser.
pub const ROOT: &str = "DouyinhehePro";
pub fn command() -> Command {
    Command::new(ROOT)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            Arg::new("args")
                .num_args(0..)
                .trailing_var_arg(true)
                .allow_hyphen_values(true)
                .value_parser(value_parser!(OsString)),
        )
}
