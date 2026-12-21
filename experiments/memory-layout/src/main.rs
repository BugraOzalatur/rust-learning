//! Prints the layout table. Rows marked `impl-detail` may differ across
//! compiler versions and targets; record the toolchain with any results.

fn main() {
    println!(
        "target: {}-{} | pointer width: {} bits",
        std::env::consts::ARCH,
        std::env::consts::OS,
        usize::BITS
    );
    println!("{:<32} {:>6} {:>6}  layout", "type", "size", "align");
    println!("{}", "-".repeat(60));
    for row in memory_layout::report() {
        let kind = if row.size_guaranteed {
            "size guaranteed"
        } else {
            "impl-detail"
        };
        println!("{:<32} {:>6} {:>6}  {kind}", row.name, row.size, row.align);
    }
    println!(
        "\nPaddedC field offsets (a, b, c): {:?}",
        memory_layout::padded_c_offsets()
    );
}
