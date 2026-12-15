# DC-S9 hardware

Status of each block. `hesperus hw` prints the same list from `crates/hesperus-s9/src/spec.rs`; keep the two in step.

Confidence levels: **official** means Panasonic documentation says so; **firmware** means the S9's own firmware or its service console says so (device trees, kernel configuration, driver and module names, console output) and it still needs checking on the board; **board** means the chip's marking was read in photos of DC-S9 main boards; **reported** means reviews, teardowns or third-party firmware research say so and it still needs checking on hardware; **unknown** means nobody has published it.

## Summary

| Block | What we know | Confidence |
| --- | --- | --- |
| SoC | Socionext Milbeaut SC2006, marked `2006B` on the board, the "L2 Technology" Venus Engine shared with the S5II. Four Cortex-A53 cores at 1 GHz, GICv3, 24 MHz generic timer | firmware / board |
| Accelerators | XM6 vision DSP with two channels, VeriSilicon VIP neural network unit, Vivante GPU | firmware |
| DRAM | Two Micron MT53E512M32D1ZW-046 WT:B chips, LPDDR4X/LPDDR4, 4 GiB in all, mapped from `0x4_0000_0000`, four controllers | board / firmware |
| Boot storage | Kioxia TC58NYG1S3HBAI6, 2 Gbit (256 MiB) SLC NAND, on a Cadence controller: 2 KiB pages, 128 KiB blocks. The chip has 128 spare bytes per page; the service interface reports 64 | board / firmware |
| Image sensor | 35.6 x 23.8 mm BSI CMOS, 24.2 MP effective (6000 x 4000), 25.3 MP total, 779 phase-detect points, dual native ISO, electronic shutter only | official |
| Image sensor part | Sony IMX410, the only sensor the firmware names | firmware |
| Stabiliser | 5-axis sensor shift, 5 stops body, 6.5 stops with lens; also dust reduction | official |
| Motion sensor | Gyro and accelerometer; the driver's name points to Analog Devices. The firmware talks to a device at I2C address `0x53` on channel 0, which matches an ADXL345's address and registers | unknown |
| Motor driver | Renesas R2J30516MLG lens and OIS motor driver. What it drives isn't confirmed; probably the stabiliser | board |
| Body | 126 x 73.9 x 46.7 mm without protrusions | official |
| Rear LCD | 3.0 inch, 1.84M dots (960 x 640), free-angle, the only display | official |
| LCD driver | Set up over one of the SoC's clocked serial ports | unknown |
| Touch | Capacitive touch on the LCD | official |
| Touch controller | I2C address `0x24` on channel 2; its reports follow Cypress TrueTouch's layout. The firmware names only the panel model, `inx2` | firmware |
| Card slot | One SD, UHS-I and UHS-II | official |
| Card host | SDHCI 3.0 host in the SoC with ADMA2, driven by Linux's `sdd.ko`; card detect on a GPIO | firmware |
| USB | Type-C, 10 Gbps, USB-PD charging and power | official |
| USB controller | Synopsys DWC3 in the SoC, device mode; Type-C logic on an I3C bus | firmware |
| HDMI | Type D, 4:2:2 10-bit monitor-through; the transmitter is in the SoC | official / firmware |
| Audio | Stereo mic, 3.5 mm MIC/LINE input with plug-in power, mono speaker, no headphone socket | official |
| Audio codec | Cirrus Logic CS47L35: its register 0 reads `0x6360` over the console, the ID Linux's madera driver gives that part. The firmware calls it CRUS | firmware |
| Wi-Fi | 2.4 GHz STA/AP 802.11b/g/n, 5 GHz STA 802.11a/n/ac, WPA3 | official |
| Bluetooth | 5.0 LE | official |
| Wi-Fi/BT chip | Qualcomm Atheros QCA9377: Wi-Fi over SDIO, Bluetooth over a UART | firmware |
| Battery | DMW-BLK22, 2200 mAh, USB charging | official |
| Power management | Power ICs at I2C addresses `0x66`, `0x68` and `0x6B` on channel 1. The board has an MPS MP8891 quad buck converter, probably one of them; the other parts are unknown | firmware / board |
| Sub-microcontroller | ST STM32F091VCH6, a Cortex-M0, on a UART; keeps the real-time clock, and its firmware can be updated | board / firmware |
| Clock backup | Button cell keeps the real-time clock running | reported |
| Temperature sensors | Three readings behind the overheat warnings | firmware |
| Lens mount | L-Mount; lenses run ARM Cortex-M firmware | official / reported |
| Indicators | Charging/network light, self-timer/AF assist light, card access light | official |

## Controls

From the owner's manual (DVQP3138, "Names of Parts"):

- Top: mode dial, on/off switch, exposure compensation button, video rec. button, front dial around the shutter button.
- Rear: LUT, AF ON, Q, Playback, control dial with cursor buttons (Up/ISO = Fn7, Right/WB = Fn8, Down/Drive = Fn9, Left/AF mode = Fn10), MENU/SET in the centre, DISP., Cancel/Delete (Fn1).
- Front: lens release button.
- Mode dial positions, clockwise seen from above: iA, P, A, S, M, Creative Video, S&Q, C1, C2, C3. The order is checked against Panasonic's top-view product photo.

The firmware's key and dial names are shared with other bodies (they include grip dials, ring dials and scene and panorama positions), so they can't settle the S9's own layout. How the SoC reads the keys and dials is still open; the six up/down counters at `0x0E00_4000` may be how it reads the dials.

## Monitor hinges

The monitor swings out to the left on a vertical hinge at the body's edge, from 0° (closed) to 180° (flat beside the body), where it clicks into place. A second, horizontal hinge turns it through 270°: 180° one way, which takes it from facing the body to facing out when closed, or to facing the subject when swung out, and 90° the other way. Swung out, the turn clicks in where the screen faces the user, between the 180° and the 90°. It can only turn once it has swung out at least 90°, and it can only swing back in while it lies flat, facing out or facing the body. `crates/hesperus-s9/src/monitor.rs` models this.

Panasonic's spec sheet only says "free-angle". The angles, the two clicks and the 90° rule come from the camera's owner and still need measuring. Which way the 180° turn goes is not confirmed either; the model tilts the screen to face up on the way to facing the subject.

## Main board

Kolari Vision's teardown (November 2024) shows a single main PCB reached after removing the rear panel and top plate. The rear panel connects through two ribbon cables and the main board through nine.

Two DC-S9 main boards were for sale as spare parts on AliExpress in December 2026, and the first seller's photos are on eBay too. They are different boards (DRAM lots `4PB75` and `3KB77`) with the same silkscreen: `LB2029ZA` on the front, `DV2029` on the back. The photos are kept in `private/board/main/`. The markings read from them:

| Part | Marking | What it is |
| --- | --- | --- |
| SoC | `2006B`, `arm` | Socionext SC2006B, the name in U-Boot's device tree |
| DRAM, two chips | Micron `D8CSC` | MT53E512M32D1ZW-046 WT:B: 16 Gbit LPDDR4X/LPDDR4, one die with two 16-bit channels, rated to 4266 Mb/s |
| NAND | Kioxia `TC58NYG1S3H BAI6` | TC58NYG1S3HBAI6: 2 Gbit SLC at 1.8 V, (2048 + 128)-byte pages, 64 pages per block, 2048 blocks |
| Sub-microcontroller | ST `STM32F 091VCH6` | STM32F091VCH6: Cortex-M0 at up to 48 MHz, 256 KiB flash, 32 KiB SRAM, an RTC on a backup supply. It sits next to a crystal |
| Motor driver | `R2J30516 MLG`, just below the STM32 | Renesas R2J30516MLG: lens and OIS motor driver with its own H8S/2600 MCU, a 12-bit ADC, SPI, I2C, a UART and a gyro input. The second letter of `MLG` may be `N` |
| Buck converter | `MPSA 8891`, on the back | MPS MP8891: four buck converters whose outputs are set over I2C, at a configurable address |

Micron's marking decoder gives the DRAM part. Two chips make 4 GiB and four channels, which matches the four DDR controllers.

The STM32 runs the firmware in 2.1's `usbcharge` partition. After a 16-byte header (`USBCHARGE`, version `05 01`, which is the 1.05 the update expects, and length `0xDC56`) comes a Cortex-M0 vector table: initial stack `0x2000_5F30`, reset at `0x0800_E781`, empty slots where the M0 has no fault handlers, and 32 external interrupts. That is the STM32F0's flash and SRAM layout and its interrupt count. The image is linked at `0x0800_0C00`, not at the start of flash: at that base 36 of the 37 handlers in the vector table land on a function prologue, at any other 2 KiB-aligned base at most 8 do. So a 3 KiB boot loader the update doesn't carry occupies `0x0800_0000` to `0x0800_0BFF`, The Cortex-M0 can't move its vector table, so the application's start-up (`0x0800_4EE0`) copies 47 vectors to SRAM at `0x2000_0000` and sets SYSCFG_CFGR1's MEM_MODE to 3, which maps SRAM at address 0.

The R2J30516 has SPI and a processor of its own, so it may be SambaZ, the stabiliser processor the application loads over SPI channel 1 (see [What the application needs from the hardware](#what-the-application-needs-from-the-hardware)). The MP8891 is probably one of the three power ICs on I2C channel 1.

None of the other ICs has a readable marking: the flat lighting washes out the laser marks on the front, and the back has a row of five small 8-pin parts and several QFNs that are too small to read. The touch controller, LCD driver and gyro are still unidentified, and some of them may sit on the flex boards, which no photo shows. The codec, a CS47L35 by its ID register, isn't among the readable markings either. A Mercari listing of a replaced top cover shows a small board inside it, marked `LB2054ZA` / `DV2054`, with one flex connector.

## SoC

The kernel's device tree names the board `socionext,pvc04v-MC8259-2ND` and the chip `socionext,sc2006`; U-Boot's own tree says `socionext,milbeaut-sc2006b`. The peripheral compatibles carry the Milbeaut M20V name.

There are four Cortex-A53 cores in one cluster. Linux gets only `cpu@3`: the other three are disabled in its device tree and its command line has `nr_cpu=1`. The service console reports three PMUs, so the RTOS that runs the camera application probably owns the other three cores. That RTOS is SMP T-Kernel 1.00.01 with a µITRON 4.0 layer on top (see [Stage 0](#stage-0)).

The interrupt controller is a GICv3. Its node carries a Panasonic `black-list` property that hands every SPI to the RTOS except 185, 186, 189, 192, 194, 197, 306, 312, 315, 321, 385 to 387, and 416 up. Those are the USB, SD host, pin controller and console UART interrupts Linux actually uses.

The generic timer runs at 24 MHz. The timer node has no `clock-frequency`; U-Boot writes 24 MHz to `CNTFRQ_EL0` on entry. The 25 MHz clock in U-Boot's own tree feeds a different timer block. The kernel's tree has fixed clocks of 48, 24, 27 and 196 MHz. The CPU nodes have no clocks or operating points, and the application does its own voltage and frequency scaling. The core clock comes from the CPU PLL at `0x0D15_3000`, which stage 0 reads as 24 MHz times (`+0x000` bits 7:0 plus the fraction in `+0x004`) divided by `+0x040` bits 7:0 plus 1. On a running camera these read `0x53`, `0x0003_0001` and `0x101`: 24 MHz x 83 1/3 / 2 = 1 GHz, the same value the application keeps at `0x1_0FAD_90C8`.

PSCI is version 0.2 over SMC in the kernel's tree, though `loader1` reports 1.0. The image has no TF-A or OP-TEE: `loader1` stays resident at EL3 and answers PSCI itself (see [loader1](#loader1)). U-Boot runs at non-secure EL2 and enters the kernel at EL2.

Accelerators, all driven by the application and invisible to Linux:

- An XM6 vision DSP with two cores. Core 0 loads its code into `0x1C00_0000` (512 KiB) and `0x1C20_0000` (64 KiB) through DMA registers at `0x1C40_0000`; core 1 uses `0x1C80_0000`, `0x1CA0_0000` and `0x1CC0_0000` the same way (`0x11CE4A2E0`). The cores share a control block at `0x1D00_0000` (reset, stall, status) and a mailbox at `0x1D00_1000` laid out like Socionext's IPCU, and their clocks are gated in the clock block's `0x0D15_20C8`. A core's boot fails at once unless `0x1D00_000C` reports it in reset, then waits for a stall acknowledge in `0x1D00_0070` and for the code DMA's progress register to reach the end, giving up after 1000 tries. Its users are the stabiliser's distortion correction, the high-resolution shot and the defect-pixel adjustment.
- A VeriSilicon VIP neural network unit (the application identifies it as GCNanoVIP) at `0x1D04_0000` (`0x11CEED0F8`), on SPI 95 (GIC 127, routed to core 0). The application drives it with VIP Lite 1.9.0, used only by subject detection. `vip_create_network` fails unless register `0x30` reads `0x84`, the hardware ID the seven networks in the `hm_d_nw_*` partitions are built for. Each run starts with writes to `0x654` and `0x3A4` and waits for GIC 127 with a non-zero `0x10`; without the interrupt `vip_init` gives up after 100 ms and a network after 20 s, so detection fails without hanging. Before a run the driver sets bits 25:24 of the clock block's `0x0D15_20C8` and bits 7:4 of `0x0D15_200C`.
- A Vivante GPU, run by the galcore driver inside the application.

The image pipeline's power domains include ISP front and back ends, Bayer and YUV compressors, a codec block called Griffon and a video codec called Tiga.

### Memory map

From the kernel's device tree, plus one block the service console dumps and the blocks only `loader1` touches (marked n/a). "Off" means disabled in the Linux tree; the RTOS may still use the block.

| Base | Size | Block | Linux |
| --- | --- | --- | --- |
| `0x0C84_0000`, `0x0C85_0000` | `0x1000` each | XDMAC DMA controllers; the application has a third at `0x1B90_0000` (table `0x11E4B6530`) | off |
| `0x0C85_1000` | 3 x `0x1000` | IPCU mailboxes to the RTOS | off |
| `0x0C86_C000` | `0x1000` | ARM SP805 watchdog | off |
| `0x0C86_F000` | `0x1000` | Pin controller, second window | on |
| `0x0D00_0000` | `0x1_0000` | GICv3 distributor | on |
| `0x0D08_0000` | `0x8_0000` | GICv3 redistributors | on |
| `0x0D14_0000` | | System counter control frame (CNTCR, CNTCV, CNTFID0) | n/a |
| `0x0D15_1000` | `0x1000` | Pin controller | on |
| `0x0D15_2000` | `0x3000` | Clock controller | on |
| `0x0DFF_3000`, `0x0DFF_B000` | `0x1000` each | Always-on domain: external interrupts, pins | off |
| `0x0DFF_F000` | | Always-on power controller | n/a |
| `0x0DFF_7400`, `0x0E00_7000` | `0x400` each | DesignWare I3C masters; the first has the USB-C logic at address `0x1D` | off |
| `0x0E00_0000` | 20 x `0x10` | 32-bit timers (the device tree gives `0x20`); one more at `0x0DFF_6000` | off |
| `0x0E00_1000` | 3 x `0x400` | 64-bit timers | off |
| `0x0E00_2000` | 4 x `0x400` | PWM, second windows at `0x0E18_0000` + n x `0x1_0000` | off |
| `0x0E00_4000` | 6 x `0x20` | Up/down counters | off |
| `0x0E00_5000` | 3 x `0x400` | I2C at 100 kHz, no devices listed | off |
| `0x0E10_0000` | 4 x `0x1_0000` | HDMAC DMA controllers | off |
| `0x0E20_0100` | to `0x0E20_0800` | Audio block, not in the device tree | n/a |
| `0x0E70_0000` | 8 x `0x10` | USIO UARTs; Linux has `0x0E70_0010` | one on |
| `0x0F00_0000` | 3 x `0x1000` | SPI | off |
| `0x1000_0000`, `0x1080_0000` | | Synopsys DesignWare DDR PHYs, broadcast to both at `0x1100_0000` | n/a |
| `0x1180_0000` | 4 x `0x80_0000` | DDR controllers, broadcast at `0x1380_0000` | n/a |
| `0x14C0_A000`, `0x14C0_D000`, `0x14C0_E000` | `0x80` each | Interconnect QoS | off |
| `0x1900_0000` | `0x1_0000` | NAND DMA | off |
| `0x1980_0000` | `0x1_0000` | Cadence NAND controller | off |
| `0x1981_0000` | `0x400` | eMMC host | off |
| `0x1983_0000` | `0x4000` | SDHCI 3.0 host, probably the Wi-Fi's SDIO link | on |
| `0x1984_0000` | `0x4000` | OGMA Ethernet; the S9 has no port | off |
| `0x1988_0000` | `0x1_0000` | DWC3 USB, glue registers at `0x1BA6_0000` | on |
| `0x1B00_0000`, `0x1B40_0000` | `0x40_0000` each | PCIe root ports | off |
| `0x1BA0_0200`, `0x1BB0_0E00` | `0xE00`, `0x80` | Reset controller | on |
| `0x2000_0000` | `0x1000_0000` | CFI NOR window | off |
| `0x4_0000_0000` | 4 GiB window | DRAM | |
| `0x4_0370_0000` | `0xA00_0000` | Linux's memory node, 160 MiB | on |
| `0x4_AC00_0000` | `0x200` | Header of the memory shared with the RTOS | on |

## Memory

DRAM sits in a 4 GiB window at `0x4_0000_0000`, both in U-Boot's MMU map and in the SoC bus's DMA ranges. Linux gets a 160 MiB slice. The header of the memory shared with the RTOS is at `0x4_AC00_0000`, so at least 2.7 GiB is populated. The 32-bit DMA buses see DRAM at bus address 0, except the bus with the storage controllers, which sees its first 2 GiB at `0x8000_0000`.

The application lists four SDRAM PHYs in two power domains, and its factory screen has a DRAM maker line with Samsung and Micron as the choices. `loader1` sets the type: it writes LPDDR4 mode registers (MR1, 2, 3, 11, 12, 13, 14 and 22), and MR2 = `0x1B` is the read and write latency for clocks up to 1066 MHz. The size appears nowhere in the image, but the board has two 2 GiB Micron chips (see [Main board](#main-board)), so the 4 GiB window is fully populated. Both boards seen so far have Micron parts.

## Boot chain

1. `loader1`, the 128 KiB at the start of flash, loads at `0x0820_0000`. It sets up clocks, pins, NAND and DRAM, loads the application and stays at EL3 as the PSCI firmware ([below](#loader1)).
2. The boot table at the start of `program` lists the application at `0x4_0F92_6000`, U-Boot at `0x4_0018_0000`, the gzip kernel at `0x4_0020_0000`, the device tree at `0x4_0129_0000`, the two root file systems at the `slram` addresses, and a glyph table at 0.
3. U-Boot 2019.07 starts on core 3 at non-secure EL2 (SCR `0x531`, x0 the device tree at `0x4_0129_0000`), after the application sends PSCI CPU_ON for that core. It sets the timer frequency, unzips the kernel to `0x4_0370_0000` and boots it with the device tree. It has no environment storage and no boot delay. It leaves `bootargs` alone but compacts the device tree in place, so the tree in RAM is smaller than the copy in flash.
4. Linux 4.19.124 starts on one core. Its command line has `console=null loglevel=0`, so nothing reaches the serial port; the log has to be read from the `printk` ring in memory.

The application starts core 3 from `0x11CCE6990` on core 2: unless bit 3 of `0x0D15_4044` says core 3 is already out of reset, it issues PSCI CPU_ON (`0x8400_0003`) with U-Boot's entry and the device tree. The SMC goes to loader1's EL3 vectors, which release the core. Linux then tries CPU_ON for cores 1 to 2 itself and gets `-22`, which is expected: they belong to the RTOS.

Things the kernel and its user space rely on that the emulator had wrong at first, in the order they showed up:

- Every synchronous exception from AArch64 has ESR.IL set. Linux matches its BRK hooks on the whole ESR, so without it a `WARN()` (and the clock driver warns about several zero dividers at boot) became a fatal BRK.
- Permission faults are `0b0011xx` and table-walk aborts `0b0101xx`. With the wrong codes Linux couldn't do copy-on-write and retried a write to a read-only page forever.
- Linux keeps the ASID in TTBR1 (TCR_EL1.A1 = 1) and uses 16-bit ASIDs, so TLB entries for user pages have to be tagged with TTBR1's ASID. Tagging them with TTBR0's left stale writable entries after `fork()`, and `init` died of heap corruption in its first `syslog()` call.
- glibc and the Wi-Fi tools contain pointer authentication hints, which are NOPs on the Cortex-A53.

With those, `finit` loads the inter-CPU drivers (`iefwcpuiccdrv`, `iefwcpuicsmdrv`), the EEPROM and USB helpers, and `sdd.ko`, and the RTOS's Linux-side task (`NwabTaskMain`) moves on from the state it waits in for Linux.

`loader1` releases cores 1 and 2 by writing 6 to the reset controller's `0x0D15_4244`, and core 3 by writing 8. Cores 0 to 2 start the application at secure EL1 at `0x4_0F92_6000`. The application loads boot table entries 2 to 6 itself, which explains its error messages for failing to load Linux and its second root file system.

### loader1

`loader1` is all the code that runs before the application. It sits at flash `0x800`, is linked at `0x0820_0000`, runs with the MMU off and keeps its data and stacks in SRAM at `0x0840_0000`. Its console calls are empty in this build, so it prints nothing, and every failure ends in an endless loop.

Every core starts at `0x0820_0000`. Core 0 runs the boot sequence (`0x0820_2250`):

1. Starts the system counter at `0x0D14_0000` at 24 MHz. Every delay uses it.
2. Powers up the always-on domains through `0x0DFF_F000`, then applies a table of 122 clock, divider, PLL and reset-release writes and a table of 207 pin settings.
3. Drives GPIO 196 high to hold the power on.
4. Starts the NAND controller, mounts its flash translation layer and reads the MBR, then the boot table from the first four sectors of `program`.
5. Asks the sub-microcontroller whether DRAM was left in self-refresh at the last power-off.
6. Starts DRAM in one of three modes (below).
7. Programs the interconnect: address decoders, DRAM channel interleave and per-master priorities.
8. Sets up the GIC. A fixed list of interrupts goes to non-secure group 1, routed to core 3 for Linux; every other SPI stays secure.
9. Clears the boot-info block at `0x4_0008_0000`, writes the power ICs and fills the block from the sub-microcontroller's replies: input port, wake reason, clock, register file and ADC readings. If any command fails it resets the chip.
10. Loads boot-table entry 0, the application, then `compress_pr` from `program` sector `0x16600` to `0x4_2EC4_0000`, copying its two header words to `0x4_0008_0100`.
11. Writes the RTOS region table at `0x4_AC00_0000`, releases cores 1 and 2 and enters the application at secure EL1 (SPSR `0x3C5`).

It never reads flash between `0x2_0000` and `0x8_0000`, so it doesn't load `loader2` or `loader3`.

DRAM goes through two Synopsys DesignWare PHY blocks and four controllers (see the memory map). The training store is MBR partition 1 and starts with `MILBEAUT`.

| Mode | Chosen when | What happens |
| --- | --- | --- |
| Full training | The store is missing or invalid | Runs the PHY script in boot-table entry 7, then saves the results to the store |
| Quickboot | The store is valid | Loads the PHY firmware built into `loader1` with the saved results |
| Exit retention | The store is valid and the sub-microcontroller says DRAM stayed in self-refresh | Writes back 1215 saved PHY registers, skips the mode-register writes, reloads only the second range of entry 0 and skips `compress_pr` |

Core 3 waits for PSCI CPU_ON, then enters its target at non-secure EL2 (SCR `0x531`, SPSR `0x3C9`) with the context in x0. If the suspend magic `0xDEAD_CAFE_BEEF_0001` is at `0x4_0008_0C08`, it resumes from `0x4_0008_0C00` instead.

At EL3 only the vector for synchronous exceptions from a lower AArch64 level does anything. It handles every such exception as an SMC without reading ESR, and it overwrites x3 with the caller's core number, so CPU_ON takes its context from x4. Bit 30 of the function ID is ignored.

| ID | Call | What `loader1` does |
| --- | --- | --- |
| `0x8200_C001` | SiP masked write | 64-bit `*x1 = (*x1 & ~x4) \| (x2 & x4)` to any address, unchecked |
| `0x8400_0000` | PSCI_VERSION | 1.0 |
| `0x8400_0001` | CPU_SUSPEND | Power-down spins forever; standby returns -3 |
| `0x8400_0002` | CPU_OFF | Parks the core in WFI at EL3 |
| `0x8400_0003` | CPU_ON | Core 3 only |
| `0x8400_0004` | AFFINITY_INFO | Core 3 only |
| `0x8400_0008` | SYSTEM_OFF | With x1 non-zero, puts DRAM in self-refresh for a retention boot; then drops GPIO 196 |
| `0x8400_0009` | SYSTEM_RESET | Spins forever |
| `0x8400_000A` | PSCI_FEATURES | Mask `0x471F` |
| `0x8400_000E` | SYSTEM_SUSPEND | Saves the GIC to `0x4_0008_0400`, stores the resume entry and magic, then WFI |

The chip reset (`0x0820_24EC`) stores four reason words at `0x0D15_2200`, then sets bit 0 of `0x0D15_4024`. The words survive the reset, and reason bit 8 rules out a retention boot next time.

### Power on and off

The power lever is GPIO 197, low at ON. The sub-microcontroller plays no part in it. The application reads it as logical pin `0x89`, which has the invert flag (`0x11CAA34A0`, `ioif_utility_power_switch.c`), and loader1 reads it at boot and at power-off.

Turning the lever to OFF goes like this, as traced in the emulator with firmware 2.1:

1. The key scan on core 0 (`0x11CACB3B0`) sees the change and sends message `0x11F001` to the EVM task on core 2, which runs the power-off protothread `0x11C963E60`.
2. The camera winds down. It stops the image stabiliser's DSP: it writes 1 to its data word `0x402C`, then waits with no timeout for bit 3 of control register `0x0DF8_003C`.
3. `0x11CB57930` rebuilds bytes 2 and 3 of the sub-microcontroller's register file and sends them with bulk write `0x46`. Bulk writes `0x46`, `0x47` and `0x48` fill bytes 0-6, 7-13 and 14-19.
4. The final stage `0x11C87C8D0` asks Linux to suspend and waits up to about 2.4 s for the resume magic at `0x4_0008_0C08`. Linux answers with PSCI SYSTEM_SUSPEND, which parks core 3 in loader1.
5. The other RTOS cores get SGI 3 and park themselves with PSCI CPU_OFF. Core 2 polls `0x0C86_A010` until it reads `0xB`, every other core in WFI, for at most 100 ms.
6. Core 2 calls SYSTEM_OFF, with x1 = 1 when Linux suspended in time and register-file byte 2 bits 3-4 and byte 3 bit 7 are clear.
7. For a retention power-off loader1 sends `5D 01` and sets the sub-microcontroller's port bits 4 and 3. It then puts DRAM in self-refresh: it writes `0x100` to `0x1380_7800`, then starts operation `0x1F` with `0x1380_7468` and bit 16 of `0x1380_7458`, and waits for each controller's `+0x7458` bit 0 to drop and come back. Last it drops GPIO 196.

At the next boot loader1 takes the retention path when the register file has byte 2 bit 1 set and byte 3 bit 7 clear, and port bits 3 and 4 are both set (`0x0820_0550`). The sub-microcontroller only has to keep what it was told. Linux then resumes where it stopped and U-Boot doesn't run again; the RTOS starts over from its first task but skips unpacking the main image.

A restart is a power-off with reset reason `0x200` stored while the lever is at ON: loader1 then resets the chip instead of dropping GPIO 196. The application has no SYSTEM_RESET call.

The emulator follows this. The lever drives GPIO 197, and the machine cuts the power when the firmware drops GPIO 196, or 10 emulated seconds after the lever went to OFF if it never does. DRAM keeps its contents only if loader1 put it in self-refresh, and every power-on starts the SoC cold, with the boot ROM copying loader1 from flash again. After the camera has settled, turning it off takes about 130 million instructions. Turned off during the first seconds, it first waits for Linux to finish booting so that it can suspend it.

### Stage 0

Stage 0 is the first 1.75 MiB of boot-table entry 0, linked at VA `0x1_0F92_6000`. It holds the kernel, SMP T-Kernel 1.00.01, with a µITRON 4.0 layer over it, Panasonic's SDK drivers that must exist before the main image does, and newlib 2.5 or 3.0. Stage 0 and the main image are one link unit: each calls the other through veneers.

Cores 0 to 2 enter at PA `0x4_0F92_6000` with the MMU off; core 3, if it ever got there, would wait in WFE. Core 0 cleans the caches, builds the page tables at `0x4_0FBF_0000` and turns the MMU on, zeroes `.bss` (`0x1_14EC_92E0` to `0x1_17B5_5630`) and writes `0xBEEF_CAFE` to `0x0840_FFF0`. Cores 1 and 2 wait for that word with the MMU off, then turn theirs on with the same tables. The MMU only goes on if `ID_AA64MMFR0_EL1.PARange` is non-zero.

The tables use a 64 KiB granule and a 39-bit VA space:

- the low 4 GiB is identity-mapped as secure device memory;
- DRAM is cached and non-secure at VA = PA - `0x3_0000_0000`, and uncached at VA = PA.

The kernel starts on all three cores. Its first task reads the CPU PLL, sets up newlib's per-task state and unpacks `compress_pr`, LZ4 from `0x1_2EC4_0000` to `0x1_1C33_6000`, using the unpacked size loader1 left at `0x4_0008_0100`. A retention boot skips the unpack. The task then creates the static kernel objects (329 semaphores, 106 event flags, 69 mutexes, 53 message buffers, 127 tasks), sets the NoC priorities and starts the main image's first task at `0x1_1CA9_CC80`.

Kernel behaviour an emulator has to match:

- System calls are `svc #6` with the function code in x16, and `svc #9` for the debugger calls. All tasks run at EL1.
- The tick is TMR32 channel 12 (`0x0E00_00C0`, reload 6749 at 6.75 MHz), INTID 259, once a millisecond. The handler also clears the interrupt's pending bit in the distributor.
- The GIC is driven through the system registers with affinity routing. SGI 0 asks a core to reschedule, SGI 1 is a cross-call and SGI 2 runs timer events bound to a core. An enabled INTID with no handler sends the kernel to address 0.
- `svc #4` is the T-Monitor console: x16 = 2 prints the character in x0, 4 the string at x0. The kernel's handler does nothing, so its boot messages and errors only appear if the emulator traps the call.
- A crash stores the exception class, core and ELR at `0x0D15_2200` and `0x0D15_2208`, then resets the chip like loader1 does.
- 44 spinlocks shared with the other cores' code sit at PA `0x4_0004_0000`, `0x40` apart.
- `memset` clears with `DC ZVA` unless `DCZID_EL0.DZP` is set. The library also uses NEON, unaligned accesses and exclusive loads and stores. Four kernel delete calls read 8 bytes at PA 0.

The 32-bit timers are 20 channels at `0x0E00_0000` + n x `0x10`, plus channel 20 at `0x0DFF_6000`: a control word, the count at `+0x4` and reload values at `+0x8` and `+0xC`. The block is larger than the `0x20` bytes the device tree gives it. On a running camera channel 19, with control `0x181E` (prescaler 32 and bit 12 set), counts down at 1.689 MHz, so the input clock is 54 MHz and bit 12 doesn't change the rate.

## Storage

The flash is raw NAND. The camera's service interface reports 2048-byte pages with 64 spare bytes and 64 pages per 128 KiB block; the first of the six numbers it returns, 1916, isn't explained. The controller is Cadence's at `0x1980_0000`, with 1 KiB ECC sectors. The kernel has a Cadence NAND driver, but the node is disabled, so Linux never touches the flash. The application has its own NAND driver.

The chip is a Kioxia TC58NYG1S3HBAI6, 2 Gbit (256 MiB) of SLC NAND. Its page and block sizes match what the service interface reports, but its datasheet gives 128 spare bytes per page where the interface reports 64. Which of the two the controller uses isn't known.

The eMMC host and the CFI NOR window in the tree are both disabled. The NAND's chip ID hasn't been read on the camera, and the boot area between `0x2_0000` and `0x8_0000` (`loader2` and `loader3`) isn't in any dump yet.

### EEPROM partitions

The camera's adjustments and settings live in eight NAND partitions, which the update merges instead of replacing: `eep_ow_a` and `eep_ow_b` (settings), `eep_adj` (factory adjustments) and `eep_fix` (model data), `0x2_0000` bytes each, then `eep_act_a` and `eep_act_b` (`0x200`) and `eep_exp_a` and `eep_exp_b` (`0x3000`). The application copies them to RAM packed in that order from `0x1_0F81_0000`. In the emulator, an `eep_adj` written into the flash image shows up unchanged at `0x1_0F85_0000` after boot. The console's `read_ow`, `read_adj`, `read_fix` and `read_exp` return 16-bit words from these copies: word n of `read_exp` matches `0x1_0F89_0400` + 2n, not the act records just before it. `read_temp` reads somewhere else: word 0 changes between reads and words 1 to 7 are 0.

On the camera read so far, `eep_fix` is identical to 2.1's partition, `eep_adj` differs from it in 4453 bytes and each settings copy in about 1900. Word `0x9340` of the settings is the USB console selector. The settings images end in the word `0x7DFF`, and each 512-byte act and exp record ends in `0x1234`.

## Linux side

The kernel is 4.19.124, built with Linaro GCC 7.5, and carries its own configuration, which doesn't match the defconfig in Panasonic's source release. The shipping kernel has no Marvell Wi-Fi and no cpufreq, and it does have KGDB over the serial console. It has no sound, thermal, mailbox, TEE or SMMU support.

The root file system is `slram0`; `slram1` is mounted read-only at `/mnt/rfs2`. At boot `finit` loads two inter-CPU drivers, and userspace talks to the RTOS through `/dev/gcdrv`. The application starts the network, media and USB scripts itself.

Wi-Fi is a Qualcomm Atheros QCA9377, run by the qcacld driver over SDIO; the module matches SDIO vendor `0x0271`. The script that brings Wi-Fi up loads the SDHCI driver, which binds only to the host at `0x1983_0000`, so that host is probably the Wi-Fi link and not the card slot. Bluetooth loads AR3K-format firmware for the same chip, and the Bluetooth daemon opens `/dev/ttyUSI0`. Some init scripts still name MediaTek and Broadcom modules that the image doesn't contain; they're left over from older bodies.

The SD card has its own Panasonic driver, `sdd.ko`, with two channels, each with UHS-I and UHS-II register windows, exposed as `/dev/sdd0` and `/dev/sdd1`. It doesn't use the device tree: it maps channel 1's UHS-I registers at `0x1982_0000` (`0x254` bytes) and UHS-II registers at `0x1982_8000`, channel 2's at `0x1982_4000` and `0x1982_C000`, plus the debounce block at `0x1BA0_0000`, the clock selector at `0x0D15_2000` and both pin controllers. Panasonic's published device tree has the matching SDHCI 4.0 hosts at `0x1982_0000` and `0x1982_4000`, commented out. The RTOS doesn't touch the card until Linux is up: its card manager (`evm_cardmng.c`) waits for the Linux side before mounting, and the update file is opened as `%c:\%s.BIN` on the RTOS's own FAT layer.

USB is a DWC3 in device mode; the gadget enumerates as `04DA:2372`. A host mode driver and agent exist too.

### Inter-CPU link

Linux and the RTOS talk through DRAM and software-generated interrupts; no mailbox hardware is involved. `finit` loads the two drivers that carry it before anything else.

`iefwcpuiccdrv.ko` passes messages. Its shared area starts at PA `0x4_0010_0000` with the halfword `0x10C0`, one state byte per core at `+0x4` (1 set up, 2 driver ready, 0 gone) and a 32-bit word of open ports per core from `+0x8`. Twelve rings follow, one per ordered pair of cores, `0x200` bytes each from `+0x18`: the ring from core s to core d is number 3s + (d minus 1 if d > s, else d). A ring starts with its size (`0x200`) and 16-bit read and write offsets at `+0x4` and `+0x6`; messages start at `+0x8` and wrap. Each message is an 8-byte header (a 16-bit id whose top two bits name the destination core and whose low bits name the port, then a 32-bit length) and the payload, padded to 8 bytes. After writing, the sender raises SGI 15 on the destination core through `ICC_SGI1R_EL1`. The receiver's handler drains every ring addressed to it into eight local buffers, wakes the port's readers and writes `0xFF` to the word at its redistributor's SGI frame `+0xF10`, which isn't a GICv3 register we know. Linux exposes ports 1 to 6 as seven character devices with read, write, poll and three ioctls: the write and read timeouts and a check of which core an id belongs to.

`iefwcpuicsmdrv.ko` hands out shared memory. Its control block at PA `0x4_0010_2000` has the same `0x10C0` halfword, a state byte at `+0x3`, its own length at `+0x4` and, from `+0x8`, two pool descriptors: a base address, a block size, a block count and a bitmap of used blocks. Both pools hold eight `0x200`-byte blocks, at `0x4_0010_3000` and `0x4_0010_4000`. User space takes and returns blocks with ioctls `0xC020_5D01` and `0x4020_5D02`.

Both drivers serialise on spinlock 10 of the shared set at PA `0x4_0004_0000` (`+0x280`), with WFE while it's held and SEV on release. Since the emulator runs both sides on the same memory and GIC, the link needs no model of its own.

`finit` opens `/dev/ttyUSI1`, which the shipped device tree doesn't create. Either that path is dead or something patches the tree before Linux starts.

## RTOS side

The application drives everything else, and the device tree doesn't describe any of it.

- Sensor: the ISO gain table is named for the Sony IMX410. The front end handles SLVS-EC, SLVS and MIPI D-PHY, and the SLVS-EC PHY has four lane register sets. The still mode list has 5984 x 4000, 16 pixels short of the published 6000 x 4000 each way.
- Display: the SoC's display controller drives parallel, MIPI DSI, LVDS and HDMI outputs, and the HDMI transmitter is built in. The LCD's driver chip gets its init tables over a clocked serial port. The captured body reports panel and picture revisions of 0.
- Audio: a Cirrus Logic CS47L35. The firmware calls it CRUS and its register names match the WM8994 family. Linux has no sound support.
- Stabiliser: the accelerometer driver's name ends in "adi". Early in boot the firmware writes `0x06` to register `0x2C` of the device at `0x53` on I2C channel 0, and on a running camera that channel's address register holds `0x53` and the driver uses it every few tens of milliseconds. `0x53` is an ADXL345's address with its ALT pin low, and its register `0x2C` sets the data rate, where `0x06` is 6.25 Hz.
- Power: a power IC driver and an ADC that measures the battery voltage. The USB-C logic sits on I3C at address `0x1D`, with a Linux module of its own.
- Sub-microcontroller: an STM32F091VCH6 on a UART. It keeps the real-time clock, and its firmware can be updated. The kernel has an Epson RX-8025 RTC driver built in but no device for it.
- Lens: manual focus and zoom go out as LANC-style commands. The physical interface is unknown.
- Indicators: the firmware names power, self-timer, Wi-Fi and two SD card LEDs.
- Temperature: three readings, with separate overheat warnings for the body, the lens and Wi-Fi.

## What the application needs from the hardware

The emulator boots the application far enough to start its UI tasks. Each block below is modelled from the application's own driver code; the addresses in brackets are where to look.

- Sub-microcontroller: USIO channel 5 at `0x0E70_0050`, 4 Mbaud 8E1, no DMA. The SoC sends 8-byte frames; each answer has a fixed length per command and echoes the command in its first byte, and `0xFE` is a NAK. If a boot command fails, `loader1` resets the chip (`0x0820_24EC`). The application reads the input port only when the 0x56 poll reports bit 0, and keeps the screen dark until it has read it once. The real camera shows its first-start prompt right after power-on without a key press, so the controller must have that event pending at power-on; modelled that way, the time zone prompt appears 0.4 to 0.9 emulated seconds after power-on. Keys arrive as a port bit (MENU/SET is bit 12, active low) and as resistor ladders on its ADC channels: channel 10 has Up `0x9A0`, Down `0x2E2`, Right `0x688` and Left `0`; channel 11 has Cancel `0` and Playback `0x2E2`; channel 6 has Q.MENU `0` and DISP `0x2E2`. A ladder matches within `0xE0`. The mode dial is on channels 5 and 7, read on every key scan (`0x11CACB3B0`, channels `0x15` and `0x17` of the ADC API `0x11CAA3220`). Five ladder steps on each give ten positions: C1, C2, C3, iA and P on channel 5, S&Q, Creative Video, M, S and A on channel 7. The pairing comes from turning the emulated dial: every position changes live view's mode icon to the matching one, and C3 shows `C3-1`. The battery check (`0x11C7A01A0`) powers off below 6.43 V. Command `0x03` answers the board ID in byte 1 and the controller's firmware version in bytes 2 and 4 (`0x11CC76D90`); a firmware update needs board `0x0F` and expects version 1.05, the one in 2.1's `usbcharge` partition, so the model reports those.
- Real-time clock: the sub-microcontroller's. Command 0x44 reads it and 0x43 sets it, as hour, minute, second, day, month and year since 2000. The application reads it twice at boot and then only when the 0x56 poll reports bit 2 (`0x11CC784A0` sends 0x44 through `0x11CC79110`; `0x11CC9A4C0` keeps the reply). Bit 0 of the same poll makes it read the input port with 0x15, and bits 1, 3 and 4 go back with 0x57. `rtc_msec_ctrl.c` adds milliseconds from the 27 MHz timers, which only makes sense if the clock event comes every second, so the model raises bit 2 once a second. With that the Clock Set screen moves on with emulated time. The SoC has no RTC block of its own.
- The time zone prompt at power-on means the camera thinks it lost its clock. Loader1 sends `0x4E 01` and keeps reply bytes 1 to 3 at boot-info `+0x50`. The application (`0x11CC9A7D0`, from main init) counts the clock as lost when bit 0 of byte 1 is clear. It also counts it lost when bit 1 of register-file byte 12 is clear (`0x11CC9A690`, `0x11CC99F00`). The clock-set routine `0x11CC9A620` sets that bit with `45 0C 02 02` just before every `0x43`. With the clock lost, `0x11C86A3B0` and `0x11CBE4CB0` clear the clock-valid setting (`0x1_0F82_5C08`) and bit 7 of `0x1_0F82_052C`, which `0x11C5D6130` sets when the time zone is confirmed. The prompts then come back. The model reports bit 0 set once `0x43` has set the clock, and keeps it, the register file and the port together while the camera is off, as the controller does on its backup battery. Nothing in the firmware shows what clears the bit on a real controller; a flat backup battery is the likely cause. A blank controller reports it clear, which gives the first-start prompts on a new camera. With this, the camera powered off with the lever and on again skips the time zone and clock screens and goes straight to the lens information question. The settings also need the flash from a lever power-off: the application writes them while it shuts down, not when they change.
- Battery: the camera measures the two-cell battery three ways: the system controller's ADC channels 2 and 3, which the reply handler (`0x11CC75660`) scales by 25/100 and 271/1000 into hundredths of a volt, and channel 2 of the SoC's own ADC at `0x0DFF_5000`, which is in hundredths already. `bat_main.c` (`0x11C7A0CB0`) takes the lower of channel 3 and the SoC reading and counts the icon down a bar at 8.06, 7.75, 7.50, 7.14 and 6.78 V (table `0x10FA4B470`, stepped by `0x11C7A1960` after a hold time). While the camera is busy it holds the last reading, so a sudden drop shows only after the next power-on. Booted at 50, 25 and 10 percent on the emulator's curve, live view shows three, two and one bars; at 0 percent the camera powers off before the first screen.
- Levels at rest, from the application's copy of the controller's ADC reply (`0x1_1640_D850`) on a running camera with nothing pressed: channels 0, 1, 4, 8, 9 and 12 read 0, released ladders about `0xFE1`, and channels 13 to 15 about `0x588`, `0x559` and `0x5C2`. Channel 3 reads `0xBBF` (8.15 V on the handler's scale), but channel 2 reads `0x655`, 4.05 V on its own scale, so channel 2 doesn't measure the battery the way the model assumes. The SoC ADC's eight channels read `0x155`, `0x17C`, `0x370` (the battery, 8.80 V), `0x198`, `0x196`, `0x5C`, `0x200` and `0x197`. The emulator uses these levels when the readings are present (see `docs/private-folder.md`). Loader1's copy of the input port reads `0x00E11F` at boot, where the model reads `0xFF_FFFF`; what the cleared bits mean isn't known.
- Power ICs: loader1 (`0x0820_0704`) writes fourteen register pairs to `0x6B` from a table at `0x0820_CF88`, then register `0x0C` (`0xE0` when bit 4 of the sub-microcontroller's register-file byte 13 is set, `0xF0` when it's clear), then six pairs to `0x66`. The application's `power_ic_v11_standard.c` (`0x11CB571E0` onwards) rewrites `0x6B` register `0x0C` and has a debug path that reads `0x66`, `0x68` and `0x6B` back. Neither checks the values, so the model is three plain register files.
- Dials and shutter are SoC pins. The control dial interrupts on pin 141 with direction on pin 198, the front dial on pins 199 and 124, and the shutter on pins 177 and 178.
- The front dial is a quadrature encoder. Pin 124 raises main EXIU input 25 (interrupt 100) and pin 199 always-on EXIU input 15 (interrupt 411); both handlers run the same routine (`0x11CAC9E40`), which reads both pins and counts one step per edge, up when A and B differ on an A edge or match on a B edge. Each step turns the menu one page, so one detent is one edge.
- The always-on pin controller's interrupt unit is at `0x0DFF_3000`, the `exiu` window of `pinctrl@dffb000` in Linux's device tree, with the same registers as the main one. Its 16 inputs raise GIC SPIs 364 to 379; the application numbers them 0 to 15 (`DD_EXIU`, `0x11CE355D0`).
- Touch: the panel's controller sits on I2C channel 2 at address `0x24` and pulls pin 0 (always-on EXIU input 0) low while a report waits. The driver (`touch_panel_inx2.c`, `0x11CCCF0E0` to `0x11CCD0B70`) reads two bytes, a little-endian report length, then reads the report again from the start, up to 27 bytes, and takes length / 10 as the number of touches. Touch records are 10 bytes at report offsets 7 and 17: ID in bits 0 to 4 of the first byte (`0x1F` for none), the event in bits 5 and 6 (1 down, 2 moved, 3 lifted), then x and y as little-endian panel pixels. The driver scales them to a 640 x 480 grid (x * 2 / 3, y * 3 / 4) and mirrors them when the monitor faces forward. This is the layout of Cypress TrueTouch reports.
- SD card: `sdd.ko`'s channel 1 drives a standard SDHCI 3.0 host at `0x1982_0000`, on GIC 221. Its registers from `0x100` up match Socionext's F_SDH30 layout in upstream Linux, and the driver only stores to them while it starts the card. There's no card-detect interrupt: the driver reads pin 176 (low with a card in) and present-state bit 16 before each transfer and every 50 ms during one, and pin 19 low means the card isn't write protected. Set-up data (CMD6, ACMD13, ACMD51) goes through the buffer port. Sectors go through 32-bit ADMA2 when capabilities bit 19 is set and byte `0xFF` isn't zero, with Auto CMD12 after multi-block transfers and the descriptor table at `0x1800_6000` in on-chip SRAM. `Sys_Addr_Get_Hw_Addr` turns a DRAM address into a bus address as `0x8000_0000 + (pa & 0x7FFF_FFFF)` and makes an `SMC 0x8200_C001` call each time to set the window. The emulated card answers ACMD41 without 1.8 V support, so the driver stays at default or high speed and never tunes. With a card in, live view shows the number of pictures left; taking it out shows dashes, and putting it back makes the driver start it again from CMD0. Firmware Update in the Setup menu says "File for firmware update cannot be found." with an empty card, and "Firmware version on the memory card is already installed." with the 2.1 update (`S9___V21.bin`) on it.
- The camera's FAT code wants `.` and `..` in the first two slots of every folder, as the FAT specification lays them out. Its picture database is `PRIVATE/PANA_GRP/PAVC/LUMIX/` (`CONTENTS.B00`, `CONTENTS.D00`, `GROUPINF.B00`, `GROUPINF.D00`). On a card image with long-name entries in front of the dot entries it deletes the two `.D00` files at every boot and shows 0 pictures left, so the card counts as full. The same image without those two long-name entries keeps all four files and shows 300. Long names in front of ordinary files make no difference. Found by booting card images that differ in one thing at a time.
- The key scan reads its SoC-pin buttons through the GPIO API (`0x11CB52D20`) and a logical pin table (`0x11E1BB9F0`). Each is pressed while its line is low: shutter half press on pin 178 (logical `0x7A`), full press on pin 177 (`0x79`), video REC on pin 179 (`0x7B`) and exposure compensation on pin 112 (`0x4B`). With these lines left low the application sees the shutter held down. It then starts a capture when the first-start prompts close, and the capture never finishes without a sensor, so every later key is refused (key block `0x1_1655_28D6` bit 0, set through `0x11C9DDCE0`).
- The dial interrupts come through the main pin controller's interrupt unit at `0x0C86_F000`, the second `reg` of `pinctrl@d151000` in Linux's device tree. The application's driver (`DD_EXIU_*`, `0x11CE354A0` to `0x11CE360D0`) puts EIMASK at `0x00`, EIREQSTA at `0x08`, EIREQCLR at `0x10`, EILVL at `0x14` and EIEDG at `0x18`. Its inputs are numbered 16 to 31, each with two request bits (`n - 16` and `n`), and the key-scan module registers their handlers at interrupts 91 to 106 (`0x11CCD5080`). The control dial is input 24 at interrupt 99, set to fire on both edges; its handler (`0x11CCD4BE0`) counts a detent while pin 141 is low, +1 when pin 198 is low and -1 when it's high. Which way is clockwise isn't known.
- GPIO data registers: one 32-bit word per 16 pins, listed at `0x11E576A80`. Pins 0 to 47 are at `0x0DFF_B000`, `+0x4` and `+0xC`, pins 48 to 399 at `0x0D15_1010` onwards. A write sets the pins selected in the upper half to the lower half's levels. Pin 2 has to read high: the key scan (`0x11CACB3B0`) treats it low for over a second as a fault.
- SPI: three controllers at `0x0F00_0000` (driver `0x11CE3ED80`). Channel 1 carries SambaZ, the stabiliser's DSP. At boot the application downloads three blocks into it and reads back each block's checksum, the 32-bit sum of its big-endian words, with commands `0x66` and `0x67` (`0x11CBE5760`). A wrong checksum ends in a system error on screen.
- PRO, the image pipeline at `0x1600_0000`: many units with a trigger word that reads 3 while running and 2 while stopped. The sensor-top sync generators (triggers at `+0x800 + 0x100 * n`) raise vertical sync flags in `+0x164`, enabled by `+0x160`, on GIC interrupt 181. The camera's frame-driven tasks wait for them. F_B2R (`+0x22_0800`) refuses to start unless it reads idle.
- Address converters at `0x1664_0000`, sixteen instances from the table at `0x10F9D34F8`. A started port's trigger has to read 2 or 3.
- `IM_RDMA` at `0x164C_0000`: three channels whose triggers must read stopped at init.
- `IM_RSZ`, the resizer, at `0x1642_0000` (driver `im_rsz.c`, `0x11D3E4AC0` to `0x11D3EBC00`): three inputs at `+0x1000 + 0x100 * n` and five outputs at `+0x2000 + 0x100 * n`, each with its trigger at `+0x04`, interrupt enables at `+0x18` and flags at `+0x1C`, then a blend unit at `+0xC000` and two auto-kick units at `+0x1_1000 + 0x1000 * n`. Triggers read 2 in bits 1:0 while stopped, and the driver won't start or reset a unit that reads anything else. An input's trigger holds a mask of the cores it feeds in bits 12:8, and output n belongs to core n; nothing writes an output's trigger. The handler (`0x11D3E8E80`, GIC 171) reads the flags and writes back the bits it handled. Input flags are start (bit 0), end (bit 4) and two errors (bits 8 and 12); output flags are start (bit 20), end (bit 0) and two errors (bits 8 and 12). Playback stops its resize container with `ce_imgpipe_rsz_pause` (`0x11CDC04F0`), which polls the input's trigger until it reads stopped, with no time limit. The model completes a started job after 2 ms, a guess, without moving pixels. With it, Playback shows "No valid picture to play" on an empty card and returns to live view.
- Display controller at `0x1648_0000`, three instances `0x4000` apart; DISP1 drives the LCD. The interrupt handler is at `0x11D397130` on GIC 140 to 142. On a running camera DISP1's BLDCTL (`0x1648_5480`) reads `0x2310` and both graphics channels' alpha (`+0x890`) `0xFF`.
- I2C at `0x0E00_5000`, `0x0E00_5400`, `0x0E00_5800` and `0x0DFF_7000`. Channel 0 has the accelerometer at `0x53`, which the emulator doesn't model, so it logs NACKs. Channel 1 has the power ICs and channel 2 the touch controller. A sweep of channel 2 on the camera, a one-byte read at every 7-bit address while the driver had the channel idle, found only `0x24`, and its first byte was 2, as in the model's empty report. Nothing sets up channel 3: its control register reads 0.
- Stage 0's static interrupt table at `0x1_0FAB_3BE0` has one `0x38`-byte entry per GIC ID, indexed by the ID: the ID at `+0x0`, the target core at `+0x18`, the priority at `+0x28` and the handler at `+0x30`. `intc_init_all` (`0x11CEFB5F0`) registers and enables every entry at boot.

### The OSD is drawn by the GPU

The menu and every other on-screen display are drawn with OpenVG and EGL (`osd_trans_ovg.c`, `gmw_vg_ctrl.c`), rendered by the Vivante GPU at `0x16E0_0000`. Its register window is `0x1000` bytes: galcore stores that size for the VG core at `0x11CE67D34`, and the `0x800` in its platform data at `0x11CE67F98` belongs to a 3D core this build never creates. The OSD planes themselves are 8 bits per pixel: 1024 x 640 for the LCD and 2048 x 1080 for the second plane, cleared to index 250.

galcore identifies the chip from its registers (`0x18`, `0x20`, `0x24`, `0xA8`, `0xE8`, `0x30`) and looks it up in a feature database of 199 entries covering most Vivante cores. The image has three identical copies of the table, one per source file that includes it. The kernel half's VG construct routine (`0x11CE76550`) uses the one at `0x1_0FA8_45C0` and the user half's (`0x11CE8B470`) the one at `0x1_0FA9_9668`. The S9's chip matches entry 18 only once the revision is masked with `0xFFF0`. The same routine spins until register `0x04` bit 0 reads 1 and register `0x00` has bits 16 and 17 set after its soft reset, with no time limit. The application has no shader compiler, so OpenVG runs on a dedicated VG core and not on a 3D pipe.

The whole graphics stack is in the main image, between `0x11CE4AAC0` and `0x11CEE88F0`, and the UI code in postboot1 calls into it. From the top:

1. Vivante's EGL, with three window back ends; the camera uses the "native" one. The OSD window has two 32-bit buffers in one allocation, and a swap only exchanges two pointers in the window object.
2. Vivante's OpenVG 1.1 driver with VGU and a few Vivante extensions (image over caller memory, YUV images, the colour converter below). It strokes paths on the CPU and hands the GPU filled paths only.
3. The closed user half of the driver: `gcoHAL`, `gcoSURF`, `gcoVGHARDWARE`, which turns OpenVG state into pipe states, and the command buffer object, which builds FE streams and submits them through the kernel half's ioctl.
4. galcore's kernel half, built for the VG core only: the 3D and 2D cores are switched off at device set-up, and their code is present but never runs.
5. Panasonic's port layer, which maps galcore's OS calls onto T-Kernel tasks, semaphores, flags and alarms. Every platform hook except one is empty, so galcore never touches a clock or power domain after start-up; its 300 ms idle power-down only changes software state.

Every `eglSwapBuffers` commits with a completion signal on the pixel block and waits for it with no timeout, and so do the driver's stalls before the CPU touches an image or path the GPU still has queued. The GPU has to raise the EVENT's bit in `0x10` and GIC 151 for every submit, or the UI task stops. The driver also queues a clear of every image it creates on a renderable format.

The core is a GC355. Its registers were read on a running S9 (firmware 2.1) with the USB console's `dd`, where the GPU is identity mapped:

| offset | value | offset | value |
| --- | --- | --- | --- |
| `0x00` | `0x0007_0900` | `0x2C` | `0x1331_0900` |
| `0x04` | `0x7FFF_FFFF` | `0x30` | `0x0000_0408` |
| `0x14` | `0xFFFF_FFFF` | `0x34` | `0x0024_207F` |
| `0x18` | `0x0301_0000` | `0x74` | `0x0101_0104` |
| `0x1C` | `0x1E2C_7CC8` | `0x84` | `0x0010_0000` |
| `0x20` | `0x0000_0355` (model) | `0x98` | `0x0000_0015` |
| `0x24` | `0x0000_1217` (revision) | `0xA4` | `0x0011_1104` |
| `0x28` | `0x2018_0929` (date) | `0xA8` | `0x0300_3550` (product) |

`0x00` to `0xFC` reads safely. A read of `0x640` to `0x6FC` hung the camera and it had to be power cycled, so don't read past `0x100` that way.

With these values galcore accepts the chip. galcore's `irqLineVG` is 151, read from its arguments at `0x1_1775_A470 + 0x4C` on the camera. galcore's own interrupt hooks are empty in this port. Stage 0's interrupt table enables GIC 151 at boot, routed to core 2 at priority 3, with a stub (`0x11D3FEE10`) that passes 151 to the VG interrupt routine (`0x11CE64E70`). galcore itself starts late, when the user half first builds its OS object, and before adding the VG core it writes `0xA2` to the clock block's `0x0D15_20BC` (probably the GPU clock gate) and `0x0043_0000` to GPU register `0x42C` (purpose unknown).

#### Front end

The application's galcore reports version 6.2.4, build 180378 (`0x11CE58520`). Its kernel half follows Vivante's MIT/GPL VG driver (`hal/kernel/archvg/`). The front end below was read from the 6.4.11 release and checked against the application's own command builders:

- The driver writes `0x14` = `0xFFFF_FFFF` (interrupt enable), then a GPU address to `0x500` and a length in 64-bit units to `0x504`, which starts the front end.
- Commands are FE 2.0, opcode in bits 31:28: `0` END (bits 4:0 an interrupt bit), `1`/`2` semaphore and stall, `3` STATE (count in 27:16, state index in 11:0, data follows, padded to 8 bytes), `4` DATA (count in 64-bit units, path data follows), `5` FETCH, `6` CALL, `7` RETURN, `8` NOP, `9` RESTART. Opcodes 4 and 8 aren't in the kernel driver; they come from the application's user half (`0x11CE8FCF0`, `0x11CE90690`) and the logged streams.
- A STATE write to `0x0E01` is an EVENT: its bits 4:0 set an interrupt bit. END(13) closes every submit.
- `0x10` holds the raised bits and reading it clears them.
- An EVENT's data word also names the block that raises it, in bits 12:8. The driver rewrites `0x14` before every start through `0x500` and `0x504`.
- GPU addresses with bit 31 set are DRAM offsets (`0xA3C9_A340` is `0x4_23C9_A340`). With bits 1:0 = 2 an address goes through the MMUv1 table at `0x400`: 32-bit entries, 4 KiB pages.
- The VG page table is 32 KiB of plain 4 KiB page addresses, with `0xFFFF_FFFF` for an unmapped page. Its base goes to `0x400` to `0x410` at set-up and again at every power-up. A STATE write of `0x1F` to `0x0E04` flushes the MMU.

#### VG pipe

The pixel pipe's states (`0x0A00` to `0x0AC7`) come from the application's closed user half (`gcoVGHARDWARE`, `0x11CE88350` to `0x11CE95620`), the enums in the MIT/GPL headers, and a check against a frame the camera drew. The user half never caches states, so every state it sets reaches the command stream. The ones the menu uses:

| State | Use |
| --- | --- |
| `0A00` | Primitive (1 rectangle, 2/3 path), blend in 11:8, image mode in 14:12, paint type in 25:24 |
| `0A02` | Solid colour, bytes R, G, B, A |
| `0A10` to `0A13` | Target format, address, stride, size. Bit 16 clear means y grows upwards from the last row |
| `0A18`, `0A1C`, `0A20` | Projective image matrix, in pixels to normalised image coordinates |
| `0A24` to `0A2F` | Two sampler units (paint, image): format, swizzle, tiling, filter, address, stride, origin, size |
| `0A34` | Masked word: quality (3 = 4x4 multisampling), fill rule, path data type |
| `0A3B`, `0A3C` | Path coordinate scale and bias |
| `0A40` to `0A45` | User to surface matrix |

Path data is a byte stream: a command byte (low five bits are the OpenVG segment), then coordinates aligned to their size. 8-bit coordinates follow the command byte directly and 16-bit ones start at the next even byte. Draws happen on DATA. Arcs are always stored as 32-bit floats in a buffer of their own, so one path can mix data types, and the data type in `0A34` has to be taken afresh for each DATA chunk. Strokes arrive as filled float paths with scale 1 and bias 0, their round caps and joins already turned into quadratic curves.

The camera never enables masking or dashing and never sets Vivante's extra parameters, so the colour-key states (`0A90` to `0A97`), the colour index table (`0B00` on) and the custom conversion matrices are never written. Quality is either non-antialiased or 4x4, so `0A34` bits 1:0 are 0 or 3.

The pipe also has a colour converter. A write of 1 to `0A8F` converts an RGB or YUY2 rectangle into a YUV target, with an optional alpha plane, using `0A5E`, `0A5F` and `0A79` to `0A8E`. Code in postboot1 calls it (`0x11E727AD0`), and it completes with the usual END and EVENT. The emulator doesn't model it yet.

The camera renders the menu into 960 x 640 window buffers with 32-bit pixels in R, G, B, A order (`0x1_24C9_A100` and `0x1_24EF_2100` on the console). A buffer read on the camera with the setup menu open matches the emulator's colours and layout. Anti-aliased edges have 16 coverage levels, which fits 4x4 multisampling. Exact rounding is still open.

#### Scan-out

The display task hands the window buffer to DISP1's graphics channels through `IM_DISP_Set_OSD_Area_Addr` (`0x11D395D30`): address at channel + `0x440`, stride at + `0x580`, size at + `0x400`, channels at `0x1648_6000` and `0x1648_7000`.

The LCD's display task waits for a frame interrupt before it does any of this. `IM_DISP`'s handler (`0x11D397130`) maps interrupt flag bit 24 to cause `0x11`, whose callback (`0x11D367550`) wakes the task. The model raises it with vertical sync.

### Display stack

The application reaches the screens through five layers, from the UI down:

1. `evm_disp.c` turns UI state into the output set-up it wants: monitor or viewfinder, external output, size and frame rate. `dispcontrol.c` applies it as a sequence stepped by a one-tick timer: hide the UI planes, change the video format, start or stop HDMI, redraw, show the planes. `evm_osdinfo.c` keeps the state the OSD reads and touches no hardware.
2. The avio task (`0x11C763BB0`) owns the video format, the LCD's power-up and standby sequences, the LCD driver chip on SPI channel 3, the backlight on PWM channel 4, and plane visibility and colour. A plane shows only while all 21 of its requesters allow it. avio passes requests to the display driver through `0x11D368500` and counts frames from DISP1's sync.
3. The VIF display driver (`0x11D348000` to about `0x11D373500`) has four channels: LCD, EVF, TV and a YC dump. Requests queue in a mailbox per channel, and the channel's VIFPV task applies them all on its next frame step, together with layer switches, picture releases, zebra, peaking and the scopes. The LCD's task steps on DISP1 bit 24; the other three step on 16 ms kernel timers while their outputs are off. Output changes go to the VIF_VFT task, whose start and stop sequences drive `im_disp.c`, `ce_display.c`, the clock gates and DISP1's power domain.
4. `ce_display.c` checks and converts the requests, sets the display interface clocks in the clock block and wraps the HDMI transmitter, DDC and CEC.
5. `im_disp.c` writes the registers, one function per register group, and handles the DISP interrupts.

DISP0 (TV and HDMI), DISP1 (LCD) and DISP2 (EVF) sit at `0x1648_0000` + `0x4000` n. Each has a main input layer at `+0x0`, an output core at `+0x1000` and two graphics channels at `+0x2000` and `+0x3000`. Around them are the gamma tables (`0x16C8_0000`), the decompressors (`0x1668_0000`), the write channels (`0x1649_0000`), LVDS and SubLVDS (`0x1649_1000`, `0x1649_2000`), MIPI DSI (`0x1648_E000`) and HDMI (`0x1648_F000`, plus `0x1649_6000` to `0x1649_8FFF`). The DISP blocks interrupt on GIC 140 to 142, the write channels on 144 and HDMI on 145. The waveform and vectorscope overlay is at DISPn `+0x1C00`, with its capture unit at `0x1649_3000`.

On DISP1, flag bit 16 is avio's frame sync and bit 24 wakes the LCD's frame task. Bit 20 is a line interrupt, set to line 625 (about 1.25 ms before the frame ends) but never enabled. Bit 16 runs avio's sync handler (`0x11CACCC30`), which calls the VIF sync hook before its own frame counting. Bit 24 lets the LCD's VIFPV task run its frame step (queued requests, layer triggers, scopes) and then its sync step (layer acknowledgement, palette, picture releases). EGL's window posts and `IM_DISP_Wait_Vsync`, which waits for bit 16 for up to 100 ms, run beside this path. At live view GRCH1 (`0x1648_7000`) shows the 960 x 640 RGBA window buffer and GRCH0 an 8-bit 720 x 480 plane whose palette is at `0x16C8_6000`.

For the firmware to keep running, the display model has to give it:

- Bits 16 and 24 once a frame while DISP1's output core runs, at 59.94 Hz (50 Hz for PAL, 60 Hz for cinema). Most of avio's frame waits have no timeout.
- Triggers that read 3 while running and 2 once stopped. The SR words, `+0x1100`, INTC and INTE read back what was written, and writing ones clears `+0x1214`. The late-frame check reads `+0x1214` bit 16 from a task, so the bit must read 0 once the handler has acknowledged it.
- A ticking kernel timer for the 16 ms handlers of the EVF, TV and dump tasks.
- Every VIF event of a format change. The waits for them have no timeout, and the sequences hide the planes first, so a missing event leaves the screen blank.

The LCD driver chip only receives SPI writes and the backlight is a PWM output, so neither needs to answer. The SSG interrupt isn't needed on the current path either. Without it avio never refreshes the LCD driver's registers, TV and dump starts wait 10 s, and a system change with the LCD and EVF both off waits 20 s.


The S9 firmware's UPD header carries the platform code `MC8259` and has 55 partitions. Compared to the S5II it has a larger `lut_data` partition, no `lut2_data`, `grid_data` or `music`, and an S9-only `dsh_adj` partition. The generation before the S5II (S1, S1H, S5) ran Linux; the S5II generation's images have no kernel or root filesystem partitions. The S9 still runs Linux, though: its kernel, device tree and both root file systems sit inside `program`. Details in [firmware.md](firmware.md).

### Bringing the kernel up

The device tree in the `program` partition leaves `bootargs` without a console, so the kernel prints nothing. The line the emulator patches in is `hesperus_s9::boot::BRINGUP_CMDLINE`, and every part of it comes from the image itself or from what the kernel prints while it runs:

- `console=ttyUSI0 earlycon=mlb_usio,0xe700010` — the node the device tree calls `e700010.usio_uart`, which the kernel probes as `ttyUSI0` at MMIO `0xe700010`.
- `root=/dev/mtdblock0` with `slram=slram0,0x4012A0000,+0x00400000,slram1,0x4016A0000,+0x02060000` — the two RAM disks the root filesystem is built from, at the addresses the kernel's `slram` driver is given.
- `rdinit=/sbin/finit` — the camera's init, which the kernel then reports as `Run /sbin/init as init process`.

With that line the kernel mounts the squashfs root read-only on device 31:0 and starts init. The `bootargs` property is fixed length, so the line has to fit: it is 150 bytes, and a longer one has to drop a disk or shorten `earlycon`.

## Still unknown

| What | What would settle it |
| --- | --- |
| NAND spare area: 64 or 128 bytes per page | The NAND controller's set-up in `loader1`, or the chip's ID and parameter page read on the camera |
| Every device on I2C channels 0 and 1 | Board photos; the console sweep skips both, because the driver keeps channel 0 busy and channel 1 carries the power ICs |
| Touch controller part, LCD driver, gyro, the other power ICs | Board photos lit from the side, or a board in hand |
| What the controller's input port bits and ADC channels 2 and 13 to 15 measure | The same readings with one thing changed at a time: USB cable, card door, battery level, lens |
| Which power IC is the MP8891, and what the other two do | The MP8891's register map compared with `loader1`'s writes; the other two parts |
| Whether the R2J30516 is SambaZ | The three blocks the application downloads to SambaZ, disassembled as H8S/2600 code |
| Lens interface | A logic analyser on the mount contacts |
| GC355 rounding, gradients, masks, the FILTER and SUBTRACT blends | More frames read off the camera's window buffers, compared pixel by pixel |
| Which layer DISP1's BLDCTL `0x2310` puts on top | A known frame on each graphics channel, read off the camera's screen |
| `loader2` and `loader3` in flash | A service-interface read of `0x2_0000` to `0x8_0000` |

## Sources

- Panasonic DC-S9 specifications (panasonic.com spec pages) and owner's manual DVQP3138.
- Panasonic's product photos of the black DC-S9 (rear, top, rear with the monitor open): control positions, mode dial order, and the GUI's measurements.
- DPReview, "Panasonic Lumix DC-S9 in-depth review", November 2024 (LCD resolution 960 x 640).
- Kolari Vision, "Panasonic Lumix S9 Teardown and Disassembly", November 2024.
- Sellers' photos of DC-S9 main boards: AliExpress items 1005013465441633 and 1005013525732328 (December 2026), the first also on eBay, and a top cover on Mercari (m60359761211). Copies are in `private/board/`.
- Datasheets for the parts on the board: Micron's Z42M LPDDR4X/LPDDR4 data sheet and its FBGA marking decoder, Kioxia's TC58NYG1S3HBAI6, ST's STM32F091xB/xC, MPS's MP8891 product page and Renesas's R2J30516 flyer.
- ShaoCI-Hz/lumix-fullframe-reverse on GitHub (CC BY-NC 4.0): UPD format, cross-model partition comparison, lens firmware analysis. We use its published facts, not its code.
- DC-S9 firmware 2.1: the kernel's and U-Boot's device trees, the kernel's embedded configuration, the root file systems, names in the application image, and the sub-microcontroller firmware in `usbcharge`.
- Service console captures from a DC-S9 running firmware 2.1: register dumps, the command list, and the NAND geometry from the service interface.
- Readings off the same DC-S9 with `camera_fetch.py` (December 2026): EEPROM copies, ADC levels, the CPU PLL, a timer's rate, the codec ID, DISP1's blend registers and a sweep of I2C channel 2. Copies are in `private/dumps/camera/`.
- Panasonic's open-source release for the DC-S9 (https://ospo.panasonic.com/oss/dsc/DC-S9.html): Linux 4.19.124 and U-Boot 2019.07 sources and configurations.
