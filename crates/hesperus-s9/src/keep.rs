// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Hesperus contributors

//! What the camera keeps between runs of a frontend: the flash chip,
//! written over the installed image, and what the sub-microcontroller
//! holds on its backup battery, in `camera/controller.json` beside it.

use std::fs;
use std::path::Path;

use crate::devices::{ClockTime, ControllerMemory};
use crate::ftl::NandArray;
use crate::install::{self, InstallError, Installed, write_atomic};
use crate::machine::Machine;
use crate::private::CameraFiles;

/// The controller's memory and clock, and the host's time when they were
/// saved, so the clock has moved on by as much at the next start.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeptController {
    memory: ControllerMemory,
    clock: ClockTime,
    saved_at: ClockTime,
}

/// Writes the flash chip over the installed image, so settings the
/// firmware stored are there at the next start. If the camera updated
/// itself from a card, `firmware.json` gets the new version.
pub fn save_flash(files: &CameraFiles, nand: &NandArray) -> Result<(), InstallError> {
    let image = nand.export_image().ok_or(InstallError::NoPartitionTable)?;
    write_atomic(&files.flash(), &image)?;
    let (Some(mut installed), Some(running)) =
        (Installed::load(files), install::installed_version(&image))
    else {
        return Ok(());
    };
    if installed
        .version
        .as_deref()
        .and_then(install::parse_version)
        == Some(running)
    {
        return Ok(());
    }
    installed.version = Some(install::version_text(running));
    let json = serde_json::to_vec_pretty(&installed).expect("plain struct");
    write_atomic(&files.firmware(), &json)
}

/// Writes what the controller keeps to `path`, normally
/// [`CameraFiles::controller`]. `host` is the host's time now.
pub fn save_controller(
    path: &Path,
    machine: &Machine,
    host: ClockTime,
) -> Result<(), InstallError> {
    let kept = KeptController {
        memory: machine.controller_memory(),
        clock: machine.clock(),
        saved_at: host,
    };
    let json = serde_json::to_vec_pretty(&kept).expect("plain struct");
    write_atomic(path, &json)
}

/// Puts what the controller kept back into `machine`, its clock moved on
/// by the host time since it was saved. A camera that never ran, or a file
/// that doesn't read, leaves the controller blank, like a flat backup
/// battery. Returns whether anything was restored.
pub fn load_controller(path: &Path, machine: &mut Machine, host: ClockTime) -> bool {
    let Some(kept) = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<KeptController>(&bytes).ok())
    else {
        return false;
    };
    // The clock never runs backwards, even if the host's did.
    let away = (host.seconds() - kept.saved_at.seconds()).max(0);
    machine.set_controller_memory(kept.memory);
    machine.set_clock(kept.clock.plus_seconds(away));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ftl::{PAGES_PER_BLOCK, RESERVED_BLOCKS};

    #[test]
    fn the_flash_chip_goes_back_over_the_install() {
        let dir = tempfile::tempdir().unwrap();
        let files = CameraFiles::new(dir.path());
        let mut flash = vec![0xFF; 0x20_0000];
        flash[..16].fill(0x11);
        flash[0x10_0000] = 0x44;
        let mut nand = NandArray::from_image(flash.clone());
        // A block the firmware rewrote: erased, then programmed again.
        let block = RESERVED_BLOCKS + 8;
        let row = block * PAGES_PER_BLOCK;
        let mut page = nand.read(row);
        page.data[0] = 0x55;
        nand.erase(block);
        nand.program(row, &page.data, &page.meta);

        save_flash(&files, &nand).unwrap();
        let kept = fs::read(files.flash()).unwrap();
        assert_eq!(kept[..16], [0x11; 16]);
        assert_eq!(kept[0x10_0000], 0x55);
        let again = NandArray::from_image(kept.clone());
        assert_eq!(
            again.export_image().unwrap(),
            kept,
            "boots to the same flash"
        );
        assert!(!dir.path().join("camera/flash.bin.part").exists());

        // The block with the partition table erased.
        let mut wiped = NandArray::from_image(Vec::new());
        wiped.erase(RESERVED_BLOCKS);
        assert!(matches!(
            save_flash(&files, &wiped),
            Err(InstallError::NoPartitionTable)
        ));
        assert_eq!(fs::read(files.flash()).unwrap(), kept, "left as it was");
    }

    #[test]
    fn an_update_the_camera_installed_shows_in_firmware_json() {
        let dir = tempfile::tempdir().unwrap();
        let files = CameraFiles::new(dir.path());
        let installed = Installed {
            file: "S9___V20.bin".to_owned(),
            version: Some("2.0".to_owned()),
            model_id: "S9".to_owned(),
            build: None,
            signature_checked: true,
        };
        fs::create_dir_all(dir.path().join("camera")).unwrap();
        fs::write(files.firmware(), serde_json::to_vec(&installed).unwrap()).unwrap();
        let mut flash = install::tests::versioned_flash(0x0210);
        flash.resize(0x20_0000, 0xFF);

        save_flash(&files, &NandArray::from_image(flash.clone())).unwrap();
        let now = Installed::load(&files).unwrap();
        assert_eq!(now.version.as_deref(), Some("2.1"));
        assert_eq!(now.file, installed.file);

        // The same version again leaves the file as it is.
        fs::write(files.firmware(), b"{\"file\":\"x\",\"version\":\"2.10\",\"model_id\":\"S9\",\"build\":null,\"signature_checked\":true}").unwrap();
        let before = fs::read(files.firmware()).unwrap();
        save_flash(&files, &NandArray::from_image(flash)).unwrap();
        assert_eq!(fs::read(files.firmware()).unwrap(), before);
    }

    fn at(hour: u8, minute: u8) -> ClockTime {
        ClockTime {
            year: 2026,
            month: 12,
            day: 12,
            hour,
            minute,
            second: 0,
        }
    }

    #[test]
    fn the_controller_keeps_its_memory_and_its_clock_runs_on() {
        let dir = tempfile::tempdir().unwrap();
        let files = CameraFiles::new(dir.path());
        let mut machine = Machine::default();
        assert!(!load_controller(
            &files.controller(),
            &mut machine,
            at(9, 0)
        ));
        assert_eq!(machine.controller_memory(), ControllerMemory::default());

        let mut memory = ControllerMemory::default();
        memory.registers[12] = 0x02;
        memory.output_port = 0x19;
        memory.clock_set = true;
        machine.set_controller_memory(memory.clone());
        // The camera's clock was set an hour behind the host's.
        machine.set_clock(at(8, 0));
        save_controller(&files.controller(), &machine, at(9, 0)).unwrap();

        let mut next = Machine::default();
        assert!(load_controller(&files.controller(), &mut next, at(11, 30)));
        // Without the retention bits: the new run has no DRAM to resume.
        memory.output_port = 0x01;
        assert_eq!(next.controller_memory(), memory);
        assert_eq!(next.clock(), at(10, 30));

        let mut earlier = Machine::default();
        assert!(load_controller(&files.controller(), &mut earlier, at(7, 0)));
        assert_eq!(earlier.clock(), at(8, 0), "never backwards");

        fs::write(files.controller(), b"not json").unwrap();
        let mut blank = Machine::default();
        assert!(!load_controller(&files.controller(), &mut blank, at(9, 0)));
        assert_eq!(blank.controller_memory(), ControllerMemory::default());
    }
}
