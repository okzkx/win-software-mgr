#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use win_software_mgr_desktop_lib::DesktopCliOptions;

fn main() {
    let opts = DesktopCliOptions::parse_from(std::env::args());
    win_software_mgr_desktop_lib::run(opts);
}
