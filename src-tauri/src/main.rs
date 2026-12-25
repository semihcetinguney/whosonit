// Without this, a release build also opens a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    whosonit::run()
}
