// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Hesperus contributors

//! Readings taken off a real DC-S9 over its USB console: what a camera has
//! that the firmware update doesn't carry. They live in `dumps/camera/` in
//! the private folder:
//!
//! - `readings.json`: the levels the sub-microcontroller's sixteen ADC
//!   lines rest at with nothing pressed, and the SoC ADC's eight inputs,
//!   plus the facts they were read with.
//! - `eeprom/<partition>.bin`: the application's RAM copies of the eight
//!   EEPROM partitions. It keeps them packed in flash order from
//!   0x1_0F81_0000; the console's `read_ow`, `read_adj`, `read_fix` and
//!   `read_exp` answer words from the same copies.
//!
//! The ADC levels load at every power-on ([`crate::Machine::apply_readings`]).
//! The EEPROM partitions go into an installed flash image once, with
//! [`import_eeprom`]: the update merges these partitions instead of
//! replacing them, so an emulated camera installed from an update has
//! Panasonic's defaults where a real one has its factory adjustments and
//! its owner's settings.

use std::fs;
use std::path::{Path, PathBuf};

/// The file in the readings folder.
pub const FILE: &str = "readings.json";
const FORMAT: u32 = 1;

/// The EEPROM partitions: name, flash address and size, from 2.1's
/// partition table.
pub const EEPROM_PARTITIONS: [(&str, usize, usize); 8] = [
    ("eep_ow_a", 0x606_0000, 0x2_0000),
    ("eep_ow_b", 0x608_0000, 0x2_0000),
    ("eep_adj", 0x60A_0000, 0x2_0000),
    ("eep_fix", 0x60C_0000, 0x2_0000),
    ("eep_act_a", 0x60E_0000, 0x200),
    ("eep_act_b", 0x610_0000, 0x200),
    ("eep_exp_a", 0x612_0000, 0x3000),
    ("eep_exp_b", 0x614_0000, 0x3000),
];

/// Settings word 0x9340 of `eep_ow`, which turns the USB port into the
/// debug console. A camera read over the console has it set.
const CONSOLE_SELECTOR: usize = 0x9340 * 2;

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct CameraReadings {
    pub format: u32,
    #[serde(default)]
    pub controller: Option<ControllerReadings>,
    /// The SoC's always-on ADC, channels 0 to 7, on its 10-bit scale.
    #[serde(default)]
    pub soc_adc: Option<[u16; 8]>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ControllerReadings {
    /// The sixteen 12-bit lines with nothing pressed. Ladder and mode-dial
    /// lines hold the released level.
    pub resting: [u16; 16],
}

#[derive(Debug, thiserror::Error)]
pub enum ReadingsError {
    #[error("{path}: {message}")]
    Io { path: PathBuf, message: String },
    #[error("{path}: {message}")]
    Format { path: PathBuf, message: String },
    #[error("the flash image has no {0} where 2.1 puts it")]
    NotInImage(&'static str),
}

fn io(path: &Path, error: std::io::Error) -> ReadingsError {
    ReadingsError::Io {
        path: path.to_owned(),
        message: error.to_string(),
    }
}

/// Reads `dir/readings.json`. `None` when there is none.
pub fn load(dir: &Path) -> Result<Option<CameraReadings>, ReadingsError> {
    let path = dir.join(FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io(&path, error)),
    };
    let bad = |message: String| ReadingsError::Format {
        path: path.clone(),
        message,
    };
    let readings: CameraReadings =
        serde_json::from_slice(&bytes).map_err(|error| bad(error.to_string()))?;
    if readings.format != FORMAT {
        return Err(bad(format!("format {} isn't {FORMAT}", readings.format)));
    }
    if let Some(controller) = &readings.controller
        && controller.resting.iter().any(|level| *level > 0xFFF)
    {
        return Err(bad("controller levels are 12-bit".to_owned()));
    }
    if readings
        .soc_adc
        .is_some_and(|levels| levels.iter().any(|level| *level > 0x3FF))
    {
        return Err(bad("SoC ADC levels are 10-bit".to_owned()));
    }
    Ok(Some(readings))
}

/// Whether `data` looks like the partition `name`. The settings image ends
/// in the word 0x7DFF; the act and exp areas end each 512-byte record in
/// 0x1234. The adjustment and fixed areas carry no marker.
fn looks_like(name: &str, data: &[u8]) -> bool {
    let word = |at: usize| {
        data.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    if name.starts_with("eep_ow") {
        word(data.len().wrapping_sub(2)) == Some(0x7DFF)
    } else if name.starts_with("eep_act") || name.starts_with("eep_exp") {
        word(0x1FE) == Some(0x1234)
    } else {
        true
    }
}

/// Copies the EEPROM partitions in `dir/eeprom/` into `flash`, an installed
/// flash image, and clears the console selector in the settings copies so
/// the emulated camera starts with normal USB. Partitions without a file
/// are left alone. Returns the names copied.
pub fn import_eeprom(dir: &Path, flash: &mut [u8]) -> Result<Vec<&'static str>, ReadingsError> {
    for (name, address, size) in EEPROM_PARTITIONS {
        if !flash
            .get(address..address + size)
            .is_some_and(|area| looks_like(name, area))
        {
            return Err(ReadingsError::NotInImage(name));
        }
    }
    let mut parts = Vec::new();
    for (name, address, size) in EEPROM_PARTITIONS {
        let path = dir.join("eeprom").join(format!("{name}.bin"));
        let mut data = match fs::read(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(io(&path, error)),
        };
        if data.len() != size || !looks_like(name, &data) {
            return Err(ReadingsError::Format {
                path,
                message: format!("isn't a {size:#x}-byte {name}"),
            });
        }
        if name.starts_with("eep_ow") {
            data[CONSOLE_SELECTOR..CONSOLE_SELECTOR + 2].fill(0);
        }
        parts.push((name, address, data));
    }
    // Every file is checked before anything changes.
    let names = parts.iter().map(|(name, _, _)| *name).collect();
    for (_, address, data) in parts {
        flash[address..address + data.len()].copy_from_slice(&data);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flash image whose EEPROM partitions carry their markers.
    fn image() -> Vec<u8> {
        let mut flash = vec![0xFF; 0x620_0000];
        for (name, address, size) in EEPROM_PARTITIONS {
            let area = &mut flash[address..address + size];
            area.fill(0);
            if name.starts_with("eep_ow") {
                area[size - 2..].copy_from_slice(&0x7DFFu16.to_le_bytes());
            } else if name.starts_with("eep_act") || name.starts_with("eep_exp") {
                for record in area.chunks_mut(0x200) {
                    record[0x1FE..].copy_from_slice(&0x1234u16.to_le_bytes());
                }
            }
        }
        flash
    }

    fn write_partition(dir: &Path, name: &str, fill: u8) -> Vec<u8> {
        let (_, address, size) = EEPROM_PARTITIONS
            .into_iter()
            .find(|(n, _, _)| *n == name)
            .unwrap();
        let mut data = image()[address..address + size].to_vec();
        data[0x10] = fill;
        if name.starts_with("eep_ow") {
            data[CONSOLE_SELECTOR] = 1;
        }
        fs::create_dir_all(dir.join("eeprom")).unwrap();
        fs::write(dir.join("eeprom").join(format!("{name}.bin")), &data).unwrap();
        data
    }

    #[test]
    fn partitions_go_where_the_update_puts_them() {
        let dir = tempfile::tempdir().unwrap();
        write_partition(dir.path(), "eep_adj", 0xAD);
        write_partition(dir.path(), "eep_ow_a", 0x0A);
        write_partition(dir.path(), "eep_exp_b", 0xEB);
        let mut flash = image();
        let names = import_eeprom(dir.path(), &mut flash).unwrap();
        assert_eq!(names, ["eep_ow_a", "eep_adj", "eep_exp_b"]);
        assert_eq!(flash[0x60A_0010], 0xAD);
        assert_eq!(flash[0x606_0010], 0x0A);
        assert_eq!(flash[0x614_0010], 0xEB);
        assert_eq!(flash[0x608_0010], 0, "eep_ow_b had no file");
        assert_eq!(
            flash[0x606_0000 + CONSOLE_SELECTOR],
            0,
            "console selector cleared"
        );
    }

    #[test]
    fn a_wrong_file_or_image_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write_partition(dir.path(), "eep_adj", 0xAD);
        fs::write(dir.path().join("eeprom/eep_exp_a.bin"), [0u8; 0x3000]).unwrap();
        let mut flash = image();
        let before = flash.clone();
        assert!(matches!(
            import_eeprom(dir.path(), &mut flash),
            Err(ReadingsError::Format { .. })
        ));
        assert!(flash == before);

        fs::remove_file(dir.path().join("eeprom/eep_exp_a.bin")).unwrap();
        let mut blank = vec![0xFF; 0x620_0000];
        assert!(matches!(
            import_eeprom(dir.path(), &mut blank),
            Err(ReadingsError::NotInImage("eep_ow_a"))
        ));
    }

    #[test]
    fn readings_load_and_check_their_ranges() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), None);
        let json = |resting: u16, soc: u16| {
            format!(
                r#"{{"format": 1, "camera": {{"Version": "0210"}},
                    "controller": {{"resting": [{resting}, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], "adc": []}},
                    "soc_adc": [{soc}, 0, 0, 0, 0, 0, 0, 0]}}"#
            )
        };
        fs::write(dir.path().join(FILE), json(0xFE0, 0x156)).unwrap();
        let readings = load(dir.path()).unwrap().unwrap();
        assert_eq!(readings.controller.unwrap().resting[0], 0xFE0);
        assert_eq!(readings.soc_adc.unwrap()[0], 0x156);
        fs::write(dir.path().join(FILE), json(0x1000, 0)).unwrap();
        assert!(load(dir.path()).is_err());
        fs::write(dir.path().join(FILE), json(0, 0x400)).unwrap();
        assert!(load(dir.path()).is_err());
    }
}
