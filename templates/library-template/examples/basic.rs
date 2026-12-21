//! `cargo run --example basic -- "Some Title"`

fn main() {
    let input = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Hello, World!".to_owned());
    match my_lib::Slug::parse(&input) {
        Ok(s) => println!("{s}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
