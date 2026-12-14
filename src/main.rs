// made by CasualArclamp
//! RNEI maker: a small window that makes a `.rnei` file, which is a radiogram
//! page, its pictures and the transmit settings in one file, for DecDSSS or
//! DecHAMDRM. It can also make the pictures smaller (AVIF or WebP) so that the
//! carousel fits an air time. This program does not transmit.
//!
//! It was the `apps/rnei-maker` of DecDSSS (same author); since 2026-12-14 it
//! is a program of its own for both modems.
// No console window behind the program on Windows (release builds).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod modem;
mod transcode;

use eframe::egui;
use std::path::PathBuf;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "usage: rnei-maker [PAGE.html | FILE.rnei] [--modem decdsss|hamdrm] \
[--transcode avif|webp] [--max-side PX] [--fit SECONDS] [--save OUT.rnei] \
[--screenshot OUT.png [--after SECS] [--hover ROW]]";

fn main() -> eframe::Result {
    let mut auto = app::Auto {
        after: 1.0,
        ..app::Auto::default()
    };
    let mut open = None;
    let mut modem = modem::Modem::Dsss;
    let mut format = None;
    let mut max_side = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |what: &str| {
            args.next().unwrap_or_else(|| {
                eprintln!("rnei-maker: {what} needs a value\n{USAGE}");
                std::process::exit(2);
            })
        };
        let bad = |what: &str, v: &str| -> ! {
            eprintln!("rnei-maker: {v:?} is not a value for {what}\n{USAGE}");
            std::process::exit(2);
        };
        match a.as_str() {
            "--save" => auto.save = Some(PathBuf::from(value("--save"))),
            "--screenshot" => auto.screenshot = Some(PathBuf::from(value("--screenshot"))),
            "--after" => auto.after = value("--after").parse().unwrap_or(1.0),
            "--hover" => auto.hover = value("--hover").parse().ok(),
            "--modem" => {
                let v = value("--modem");
                modem = modem::Modem::from_key(&v).unwrap_or_else(|| bad("--modem", &v));
            }
            "--transcode" => {
                let v = value("--transcode");
                format = Some(
                    transcode::Format::from_name(&v).unwrap_or_else(|| bad("--transcode", &v)),
                );
            }
            "--max-side" => {
                let v = value("--max-side");
                max_side = Some(v.parse().unwrap_or_else(|_| bad("--max-side", &v)));
            }
            "--fit" => {
                let v = value("--fit");
                auto.fit = Some(v.parse().unwrap_or_else(|_| bad("--fit", &v)));
            }
            "--version" => {
                println!("rnei-maker {VERSION}");
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with("--") => {
                eprintln!("rnei-maker: unknown option {other}\n{USAGE}");
                std::process::exit(2);
            }
            other => open = Some(PathBuf::from(other)),
        }
    }
    if auto.fit.is_some() && format.is_none() {
        format = Some(transcode::Format::Avif);
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([940.0, 680.0])
        .with_min_inner_size([760.0, 520.0])
        .with_title(format!("RNEI maker v{VERSION}"))
        .with_drag_and_drop(true);
    match eframe::icon_data::from_png_bytes(include_bytes!("../assets/rnei-maker-256.png")) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => eprintln!("rnei-maker: window icon: {e}"),
    }
    eframe::run_native(
        "RNEI maker",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            // egui's proportional font has no arrows; its monospace font does.
            let mut fonts = egui::FontDefinitions::default();
            if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                f.push("Hack".into());
            }
            cc.egui_ctx.set_fonts(fonts);
            let mut app = app::App::new(modem, format, max_side, auto);
            if let Some(p) = open {
                app.open(&p);
            }
            Ok(Box::new(app))
        }),
    )
}
