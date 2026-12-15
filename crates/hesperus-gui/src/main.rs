// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Hesperus contributors

// No console window behind the camera in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod camera;
mod files;
mod firmware;
mod keymap;
mod panel;
mod setup;
#[cfg(test)]
mod snapshot;

use std::path::PathBuf;

use clap::Parser;
use eframe::egui;
use hesperus_s9::spec;

use crate::firmware::Request;

#[derive(Debug, Parser)]
#[command(
    name = "hesperus-gui",
    about = "Hesperus Emulator, the DC-S9 on your desktop"
)]
struct Args {
    /// Raw flash image to boot from.
    #[arg(long)]
    flash: Option<PathBuf>,
    /// Flash address of the image's first byte, for a dump that doesn't start at 0.
    #[arg(long, default_value_t = 0, value_parser = hex)]
    flash_base: u64,
    /// Boot from a standalone `program` partition image instead.
    #[arg(long)]
    program: Option<PathBuf>,
    /// Replace the kernel command line in the device tree.
    #[arg(long)]
    cmdline: Option<String>,
}

fn hex(text: &str) -> Result<u64, String> {
    u64::from_str_radix(text.trim_start_matches("0x"), 16)
        .map_err(|error| format!("{text}: {error}"))
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let request = Request {
        flash: args.flash,
        flash_base: args.flash_base,
        program: args.program,
        cmdline: args.cmdline,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("Hesperus Emulator — {}", spec::MODEL))
            .with_icon(icon())
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([900.0, 640.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Hesperus Emulator",
        options,
        Box::new(move |cc| Ok(Box::new(app::HesperusApp::new(cc, &request)))),
    )
}

/// The logo, for the title bar, the taskbar and the Dock.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the icon is a valid PNG")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_addresses_are_read_as_hex() {
        assert_eq!(hex("0x80000"), Ok(0x80000));
        assert_eq!(hex("80000"), Ok(0x80000));
        assert!(hex("nope").is_err());
    }

    #[test]
    fn the_command_line_parses() {
        let args = Args::try_parse_from([
            "hesperus-gui",
            "--flash-base",
            "0x80000",
            "--program",
            "p.bin",
        ])
        .unwrap();
        assert_eq!(args.flash_base, 0x80000);
        assert_eq!(args.program, Some(PathBuf::from("p.bin")));
        assert!(args.flash.is_none());
    }

    #[test]
    fn no_arguments_means_discover_whatever_is_in_private() {
        let args = Args::try_parse_from(["hesperus-gui"]).unwrap();
        assert_eq!(args.flash_base, 0);
        assert!(args.flash.is_none() && args.program.is_none() && args.cmdline.is_none());
    }

    #[test]
    fn the_icon_decodes() {
        let icon = icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
