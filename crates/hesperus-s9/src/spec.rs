// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Hesperus contributors

//! Published facts about the DC-S9. Sources are listed in docs/hardware.md.

pub const MODEL: &str = "DC-S9";
/// Model ID found in the S9 UPD firmware header.
pub const PLATFORM_CODE: &str = "MC8259";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplaySpec {
    pub width: usize,
    pub height: usize,
    pub dots: u32,
    pub diagonal_tenths_inch: u32,
    pub touch: bool,
    pub articulating: bool,
}

/// Rear monitor: 3.0", 1.84M dots (960x640 RGB), free-angle touch panel.
/// The only display; the S9 has no viewfinder.
pub const LCD: DisplaySpec = DisplaySpec {
    width: 960,
    height: 640,
    dots: 1_840_000,
    diagonal_tenths_inch: 30,
    touch: true,
    articulating: true,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorSpec {
    pub effective_width: u32,
    pub effective_height: u32,
    pub total_megapixels: f32,
    pub width_mm: f32,
    pub height_mm: f32,
    pub pdaf_points: u32,
}

pub const SENSOR: SensorSpec = SensorSpec {
    effective_width: 6000,
    effective_height: 4000,
    total_megapixels: 25.3,
    width_mm: 35.6,
    height_mm: 23.8,
    pdaf_points: 779,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Stated in Panasonic documentation.
    Official,
    /// Read from the S9's firmware or its service console. Not yet seen on the board.
    Firmware,
    /// Marking read in photos of DC-S9 main boards.
    Board,
    /// From reviews, teardowns or firmware research. Needs confirming on hardware.
    Reported,
    /// Not known yet.
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub struct Component {
    pub block: &'static str,
    pub description: &'static str,
    pub part: Option<&'static str>,
    pub confidence: Confidence,
}

const fn c(
    block: &'static str,
    description: &'static str,
    part: Option<&'static str>,
    confidence: Confidence,
) -> Component {
    Component {
        block,
        description,
        part,
        confidence,
    }
}

use Confidence::{Board, Firmware, Official, Reported, Unknown};

/// Everything that has to be emulated, with what we know about each part.
pub const COMPONENTS: &[Component] = &[
    c(
        "SoC",
        "Socionext Milbeaut SC2006, the L2 generation Venus Engine: 4x Cortex-A53 at 1 GHz, GICv3, 24 MHz generic timer. Linux gets one core",
        Some("SC2006B"),
        Board,
    ),
    c(
        "Accelerators",
        "XM6 vision DSP (two channels), VeriSilicon VIP neural network unit and a Vivante GPU, all driven by the RTOS application",
        None,
        Firmware,
    ),
    c(
        "DRAM",
        "Two Micron MT53E512M32D1ZW, 2 GiB LPDDR4X/LPDDR4 each, 4 GiB mapped from 0x4_0000_0000, four channels on four controllers",
        Some("MT53E512M32D1ZW-046 WT:B"),
        Board,
    ),
    c(
        "Boot storage",
        "Kioxia TC58NYG1S3HBAI6, 2 Gbit SLC NAND, on a Cadence controller: 2 KiB pages, 128 KiB blocks. The chip has 128 spare bytes per page; the service interface reports 64",
        Some("TC58NYG1S3HBAI6"),
        Board,
    ),
    c(
        "Image sensor",
        "24.2 MP full-frame BSI CMOS, phase-detect pixels, dual native ISO, electronic shutter only",
        None,
        Official,
    ),
    c(
        "Image sensor part",
        "Sony IMX410, the only sensor the firmware names (in its ISO gain table)",
        Some("IMX410"),
        Firmware,
    ),
    c(
        "Stabiliser",
        "5-axis sensor-shift B.I.S., gyro and actuators; also does dust reduction",
        None,
        Official,
    ),
    c(
        "Motion sensor",
        "Gyro and accelerometer for the stabiliser. The driver's name points to Analog Devices, and the accelerometer at I2C 0x53 on channel 0 matches an ADXL345's address and registers; part unknown",
        None,
        Unknown,
    ),
    c(
        "Motor driver",
        "Renesas R2J30516MLG lens and OIS motor driver with its own H8S MCU. What it drives isn't confirmed; probably the stabiliser",
        Some("R2J30516MLG"),
        Board,
    ),
    c(
        "Rear LCD",
        "3.0\" 1.84M-dot (960x640) free-angle monitor",
        None,
        Official,
    ),
    c(
        "LCD driver",
        "Set up over one of the SoC's clocked serial ports. Part unknown",
        None,
        Unknown,
    ),
    c(
        "Touch panel",
        "Capacitive touch over the rear LCD",
        None,
        Official,
    ),
    c(
        "Touch controller",
        "On I2C at 0x24, with reports laid out like Cypress TrueTouch ones. Part unknown; the firmware only names the panel model, inx2",
        None,
        Firmware,
    ),
    c("Card slot", "One SD slot, UHS-I/UHS-II", None, Official),
    c(
        "Card host",
        "SDHCI 3.0 host in the SoC with ADMA2, driven by Linux. Card detect is a GPIO",
        None,
        Firmware,
    ),
    c(
        "USB",
        "USB Type-C, 10 Gbps, USB-PD charging and power",
        None,
        Official,
    ),
    c(
        "USB controller",
        "Synopsys DWC3 in the SoC, device mode. Type-C logic on an I3C bus",
        None,
        Firmware,
    ),
    c(
        "HDMI",
        "Type D (micro) output, 4:2:2 10-bit monitor-through",
        None,
        Official,
    ),
    c(
        "Audio in",
        "Built-in stereo microphone, 3.5 mm MIC/LINE socket with plug-in power",
        None,
        Official,
    ),
    c(
        "Audio out",
        "Mono speaker. No headphone socket",
        None,
        Official,
    ),
    c(
        "Audio codec",
        "Cirrus Logic CS47L35: its register 0 reads 0x6360 over the console. The firmware calls it CRUS",
        Some("CS47L35"),
        Firmware,
    ),
    c(
        "Wi-Fi",
        "2.4 GHz (STA/AP) 802.11b/g/n, 5 GHz (STA) 802.11a/n/ac, WPA3",
        None,
        Official,
    ),
    c("Bluetooth", "Bluetooth 5.0 Low Energy", None, Official),
    c(
        "Wi-Fi/BT chip",
        "Qualcomm Atheros QCA9377: Wi-Fi over SDIO, Bluetooth over a UART",
        Some("QCA9377"),
        Firmware,
    ),
    c(
        "Battery",
        "DMW-BLK22 Li-ion, 2200 mAh, USB charging",
        Some("DMW-BLK22"),
        Official,
    ),
    c(
        "Power management",
        "PMIC and charger: three ICs on I2C, at 0x66, 0x68 and 0x6B. The board has an MPS MP8891 quad buck, probably one of them; the others are unknown",
        None,
        Firmware,
    ),
    c(
        "Sub-microcontroller",
        "ST STM32F091VCH6, a Cortex-M0, on a UART. Keeps the real-time clock; its firmware is in the usbcharge partition",
        Some("STM32F091VCH6"),
        Board,
    ),
    c(
        "Clock backup",
        "Button cell keeps the real-time clock running",
        None,
        Reported,
    ),
    c(
        "Temperature sensors",
        "Three readings behind the overheat warnings",
        None,
        Firmware,
    ),
    c(
        "Lens mount",
        "L-Mount with electronic contacts",
        None,
        Official,
    ),
    c(
        "Lens MCU",
        "Lens-side ARM Cortex-M running its own .plf firmware",
        None,
        Reported,
    ),
    c(
        "Indicators",
        "Charging/network light, self-timer/AF assist light, card access light",
        None,
        Official,
    ),
    c(
        "Illumination sensor",
        "Front ambient light sensor",
        None,
        Official,
    ),
    c(
        "Controls",
        "Mode dial, power switch, front dial, control dial, 4-way pad, 11 buttons",
        None,
        Official,
    ),
    c(
        "Accessory shoe",
        "Cold shoe, no electrical contacts",
        None,
        Official,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcd_resolution_matches_dot_count() {
        let dots = (LCD.width * LCD.height * 3) as u32;
        assert!(dots.abs_diff(LCD.dots) < 10_000, "{dots}");
    }

    #[test]
    fn inventory_has_unique_blocks() {
        let mut blocks: Vec<_> = COMPONENTS.iter().map(|c| c.block).collect();
        blocks.sort_unstable();
        blocks.dedup();
        assert_eq!(blocks.len(), COMPONENTS.len());
    }
}
