#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod brand;
#[cfg(windows)]
mod index;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
mod lifecycle;
#[cfg(windows)]
mod notice;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod settings_window;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|argument| argument == "--quit") && args.next().is_none() {
        std::process::exit(if lifecycle::quit_same_installation() {
            0
        } else {
            1
        });
    }
    if let Err(error) = window::run() {
        platform::message("Fileport", &error);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Fileport requires Windows.");
}
