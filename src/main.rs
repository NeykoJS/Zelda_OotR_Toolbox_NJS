#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code, clippy::too_many_arguments)]
#[macro_use]
pub mod i18n;
pub mod i18n_table;
pub mod pyjson;
pub mod tables;
pub mod paths;
pub mod versions;
pub mod updates;
pub mod system;
pub mod pc_port;
pub mod comfort_mod;
pub mod longshot4;
pub mod path_safety;
pub mod fsutil;
pub mod winapi;
pub mod parallel;
pub mod parties;
pub mod party_health;
pub mod mods_overview;
pub mod formats;
pub mod catalog;
pub mod game;
pub mod logic;
pub mod patching;
pub mod randomizer;
pub mod archipelago;
pub mod tracker;
pub mod gui;
pub mod evfl;
pub mod ainb;
pub mod dev;
pub mod dev_sim;
pub mod pyv;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|a| a == "--version").unwrap_or(false) {
        println!("OoT Remake Toolbox {}", paths::VERSION);
        return Ok(());
    }
    if args.first().map(|a| a == "--dev").unwrap_or(false) { std::process::exit(dev::run(&args[1..])); }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OoT Remake Toolbox")
            .with_inner_size(gui::app::first_window())
            .with_min_inner_size(gui::app::MIN_WINDOW)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native("OoT Remake Toolbox", options, Box::new(|cc| Ok(Box::new(gui::app::App::new(cc)))))
}
