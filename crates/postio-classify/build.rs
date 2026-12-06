//! Validates `data/senders.toml` and `data/orders.toml` by compiling their `table.rs` a second time via `#[path]`,
//! so a broken shipped table never compiles.

#[path = "src/senders/table.rs"]
#[allow(dead_code)]
mod table;

#[path = "src/orders/table.rs"]
#[allow(dead_code)]
mod orders;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/senders/table.rs");
    println!("cargo:rerun-if-changed=data/senders.toml");
    println!("cargo:rerun-if-changed=src/orders/table.rs");
    println!("cargo:rerun-if-changed=data/orders.toml");

    let path = "data/senders.toml";
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    if let Err(error) = table::parse(&text) {
        panic!("{path} does not load: {error}");
    }

    let path = "data/orders.toml";
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    if let Err(error) = orders::parse(&text) {
        panic!("{path} does not load: {error}");
    }
}
