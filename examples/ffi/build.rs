//! Compiles the C half of the examples into a static library and links it.
fn main() {
    println!("cargo:rerun-if-changed=csrc/cstats.c");
    println!("cargo:rerun-if-changed=csrc/cstats.h");
    cc::Build::new()
        .file("csrc/cstats.c")
        .warnings(true)
        .extra_warnings(true)
        .warnings_into_errors(true)
        .compile("cstats");
}
