use clap::Parser;
fn main() -> anyhow::Result<()> {
    let args = douyin_devtools::BenchmarkArgs::parse();
    douyin_devtools::history::run(args.output_dir.as_deref())
}
