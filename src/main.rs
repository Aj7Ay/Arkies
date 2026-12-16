#[cfg(target_os = "macos")]
mod darwin;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod mover;

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("Arkies {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // Development aid: `arkies --snapshot FOLDER` checks the stats drawing.
    #[cfg(target_os = "macos")]
    let result = match (std::env::args().nth(1).as_deref(), std::env::args().nth(2)) {
        (Some("--snapshot"), Some(folder)) => macos::snapshot(&folder),
        _ => macos::run(),
    };
    #[cfg(target_os = "macos")]
    if let Err(message) = result {
        eprintln!("Arkies: {message}");
        std::process::exit(1);
    }

    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("Arkies needs macOS; cargo test runs the portable state tests.");
        std::process::exit(1);
    }
}
