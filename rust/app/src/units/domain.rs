//! ROOT command integration after the domain comparison gate.
//! Native orchestration calls the shared domain through desktop/media/storage;
//! domain's gate does not by itself prove CLI, GUI or platform equivalence.
// Keep the generated gate dependency registered during migration. Native services
// share douyin_domain directly; lift removes the comparison bindings.
use clap::ArgMatches;
use domain_rs as _;
use std::process::ExitCode;

pub fn run(_command: &str, _matches: &ArgMatches) -> ExitCode {
    crate::native::dispatch()
}
