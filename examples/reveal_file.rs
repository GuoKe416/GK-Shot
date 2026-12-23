//! Manual/integration check of the exact Shell path used by both desktop hosts.
#[path = "../src/shell.rs"]
mod shell;
fn main() {
    let path = std::env::args_os().nth(1).expect("path to select");
    shell::reveal_file(std::path::Path::new(&path)).expect("select file in Explorer");
}
