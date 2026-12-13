use clap::Parser;
fn main() -> anyhow::Result<()> {
    let args = douyin_devtools::BenchmarkArgs::parse();
    douyin_devtools::overlay::run(args.output_dir.as_deref())
}
