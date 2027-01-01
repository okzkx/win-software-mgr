#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use win_software_mgr::attach_parent_console_if_needed;
use win_software_mgr_desktop_lib::{DesktopCliOptions, format_desktop_self_check};

fn main() {
    let opts = DesktopCliOptions::parse_from(std::env::args());

    if opts.show_version || opts.self_check {
        attach_parent_console_if_needed();
    }

    if opts.show_version {
        println!("win-software-mgr {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if opts.self_check {
        println!("{}", format_desktop_self_check(&opts));
        return;
    }

    win_software_mgr_desktop_lib::run(opts);
}
