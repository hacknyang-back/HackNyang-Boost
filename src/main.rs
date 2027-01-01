#![windows_subsystem = "windows"]

mod collect;
mod compare;
mod context;
mod diagnose;
mod host;
mod launch;
mod ledger;
mod model;
mod pdh;
mod personal;
mod report;
mod storage;
mod ui;

const PRODUCT: &str = "부스트냥";
fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !args.is_empty() {
        #[cfg(feature = "authorized-t01")]
        if args.len() == 2
            && args[0] == "--confirm-t01"
            && args[1]
                .to_str()
                .is_some_and(|s| hacknyang_boost::elevated::helper(s).is_ok())
        {
            return;
        }
        std::process::exit(2)
    }
    ui::run();
}
#[cfg(test)]
mod tests;
