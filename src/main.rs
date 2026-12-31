#![windows_subsystem = "windows"]

mod collect;
mod compare;
mod diagnose;
mod host;
mod model;
mod pdh;
mod report;
mod ui;

const PRODUCT: &str = "부스트냥";
fn main() {
    ui::run();
}
#[cfg(test)]
mod tests;
