//! Functional check against the production manifest, using an explicitly selected cache.
use gk_media_runtime::{Manager, Status};
use std::{path::PathBuf, time::Duration};
fn main() {
    let mut args = std::env::args_os().skip(1);
    let bundled = PathBuf::from(args.next().expect("bundled native directory"));
    let cache = PathBuf::from(args.next().expect("isolated cache directory"));
    let manager = Manager::with_cache(bundled, cache);
    manager.start();
    let mut previous = String::new();
    loop {
        let state = manager.status();
        let current = match &state {
            Status::Downloading { received, total } => format!(
                "Downloading {}% ({received}/{total})",
                received * 100 / total.max(&1)
            ),
            _ => format!("{state:?}"),
        };
        if current != previous {
            println!("{current}");
            previous = current;
        }
        if !manager.busy() {
            if state.ready() {
                break;
            }
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
