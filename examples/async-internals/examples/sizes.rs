//! Prints future sizes: `cargo run -p async-internals --example sizes [--release]`.
use async_internals::state_machine::{SumAfterDelays, future_sizes, sum_after_delays};
use std::time::Duration;

fn main() {
    let (holds, drops) = future_sizes();
    let d = Duration::ZERO;
    println!("async block holding [u8; 1024] across .await: {holds} bytes");
    println!("async block dropping it before .await:       {drops} bytes");
    println!(
        "compiler-generated sum_after_delays future:  {} bytes",
        std::mem::size_of_val(&sum_after_delays(d, d))
    );
    println!(
        "hand-written SumAfterDelays:                 {} bytes",
        std::mem::size_of::<SumAfterDelays>()
    );
}
