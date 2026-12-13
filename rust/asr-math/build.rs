fn main() {
    println!("cargo:rerun-if-changed=native/scalar.c");
    cc::Build::new()
        .file("native/scalar.c")
        .flag_if_supported("-ffp-contract=off")
        .compile("asr_scalar_math");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rerun-if-changed=native/svml.c");
        println!("cargo:rerun-if-changed=native/svml_z0_log10_s_la.s");
        cc::Build::new()
            .file("native/svml.c")
            .file("native/svml_z0_log10_s_la.s")
            .flag("-mavx512f")
            .compile("asr_svml_log10");
    }
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("unix") {
        println!("cargo:rustc-link-lib=m");
    }
}
