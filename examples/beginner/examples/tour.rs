//! Guided tour of the beginner examples: `cargo run -p beginner-examples --example tour`.

use beginner_examples::{collections, control_flow, data_modeling, strings, variables};

fn main() {
    println!("sum_to(10)            = {}", variables::sum_to(10));
    println!(
        "parse_port(\" 443 \")   = {:?}",
        variables::parse_port(" 443 ")
    );
    println!(
        "overflow(250, 10)     = {:?}",
        variables::overflow_semantics(250, 10)
    );
    println!("http_class(404)       = {}", control_flow::http_class(404));
    println!(
        "next_power_of_two(17) = {:?}",
        control_flow::next_power_of_two(17)
    );

    let shapes = [
        data_modeling::Shape::Circle { radius: 1.5 },
        data_modeling::Shape::Triangle(3.0, 4.0, 5.0),
    ];
    for s in &shapes {
        println!("area({s:?}) = {:.3}", s.area());
    }

    let text = "the quick brown fox jumps over the lazy dog the end";
    let counts = collections::word_frequency(text);
    println!(
        "top 2 words           = {:?}",
        collections::top_n(&counts, 2)
    );
    println!(
        "title_case            = {}",
        strings::title_case("rust engineering handbook")
    );
}
