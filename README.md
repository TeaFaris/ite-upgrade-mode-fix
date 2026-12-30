# ASUS ROG keyboard dead, stuck in "ITE Upgrade Mode" (048D:89DB)? How I fixed mine

**Windows: [download itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe), open it, click Repair keyboard.** pictures of every step on the [website](https://teafaris.github.io/ite-upgrade-mode-fix/).

[Русская версия](README.ru.md) | not into computers? [simple step by step guide](GUIDE.md)

so the built-in keyboard on my ASUS ROG Zephyrus G16 (GU605MI) died. not a few keys, the whole thing, even in BIOS. touchpad and power button still worked. on Linux `lsusb` showed this

```
048d:89db Integrated Technology Express, Inc. ITE Upgrade Mode
```

instead of the normal `0b05:19b6 ASUSTek Computer, Inc. N-KEY Device`. on Windows the same thing is a device with hardware id `HID\VID_048D&PID_89DB` in Device Manager.

I fixed it myself. no service, no new keyboard. here is the story, what actually happens inside that chip, and a small tool called `itefix` (Linux + Windows) so you can check yours and maybe fix it too.

## is this your problem?

- internal keyboard doesn't work anywhere: Windows, Linux, BIOS, boot menu
- keyboard backlight / Aura dead too, touchpad works
- `048D:89DB`, `VID_048D&PID_89DB`, "ITE Upgrade Mode", "ITE Tech. Inc." shows up instead of the keyboard
- big hint: the keyboard comes back by itself about 10 minutes after power on, then works until the next boot (that was me for a whole month)
- the ASUS "ROG Keyboard Firmware Update" tool log says `GetASUSDevice fail` and `GetITEDevice`
- MyASUS, Armoury Crate, Windows Update, BIOS update, power drain, reinstalling drivers: nothing helps

if most of that sounds familiar, keep reading.

## tl;dr

the keyboard has its own little controller (ITE IT8252 in my laptop) with its own flash memory. that flash slowly loses charge, bits flip from 0 to 1. the bootloader checks a checksum of the keyboard firmware on every power on, sees garbage and jumps into update mode (that is the 048D:89DB device) waiting for an updater that never comes. after 10 minutes it gives up, restarts and tries again.

when I read the chip in update mode the firmware still came out correct. so I dumped it and wrote the exact same firmware back. cells charged again, checksum fine, keyboard alive, also from a cold boot.

## quick start

you need an external USB keyboard for this, obviously.

Linux:

```
curl -fsSL https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.sh | sudo sh
sudo itefix status
```

Windows: download [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) and open it. it's a window that does `status` and `fix` with one button and asks before writing. if it can't fix it, **Report a problem** opens an issue with everything filled in and the backup already zipped. it isn't signed, so Windows says "Windows protected your PC": More info, Run anyway. it's built from the code in this repo by GitHub itself ([the workflow](.github/workflows/release.yml)), the sha256 is next to it on the releases page. `itefix-cli.exe` on the [releases page](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest) is the same program with the commands below, for the terminal.

or with PowerShell, the same commands for the terminal (downloads itefix-cli.exe without the browser):

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
itefix status
```

then the easy way, one command that does everything (backup, picks the right firmware, asks before writing):

```
sudo itefix fix        # Linux
itefix fix             # Windows
```

it's one small program, nothing else to install. below is what `fix` does step by step, if you want to do it by hand.

## what to do if you have this

1. **check it's the same thing.** `itefix status` should say the controller is stuck in ITE Upgrade Mode (048D:89DB).
2. **try the boring safe stuff first.** full shutdown, unplug the charger, hold power 60 s. update BIOS. if ASUS has a "ROG Keyboard Firmware Update tool" for your exact model on its support page (Firmware section), run it in Windows. Strix G614 / G814 / G634 / G834 / G713 / G733 and Flow Z13 GZ302 have one. Zephyrus G16 GU605 doesn't, that's why I ended up here. if the tool quits with `GetASUSDevice fail`, try the registry trick from [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) (put your firmware version in `HKLM\SOFTWARE\ASUS\Nkey_info`, "FW version"), that got a GA503QR back. when `itefix fix` on Windows has nothing clean to write, it prints that command with your version filled in.
3. **dump the chip now.** this is read only and safe:
   ```
   sudo itefix dump -o mykeyboard.bin
   ```
   do it early. the leaks get worse, mine got 2 more bad bits in two hours. put that file in the cloud or on your phone, it's your only clean copy.
4. **look at it:** `itefix info mykeyboard.bin`
   - **app A: checksum OK**: good news, your firmware is still readable. fix:
     ```
     sudo itefix refresh --ref mykeyboard.bin
     ```
     then wait up to 10 minutes or power off and on. that's what fixed mine.
   - **app A bad** (B OK or both bad): don't write your own dump back. check [firmware/](firmware/) for a clean dump of your model and use that one (`refresh --ref` for the same version, `flash` for another one). nothing for your model yet: open an issue with the `itefix info` output, maybe someone has it.
   - **`boots slot B first`** in the `slot table` line: then B has to be good too, same steps with `--slots B`. and don't stop at one copy: some bootloaders stay stuck while A is broken even with B fine and selected ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3), [#4](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/4)). `fix` repairs every broken copy it has a clean source for
   - **sums 0x20 more than it should** (or 0x10, 0x40...): that's one leaked bit. if it sits in empty space, `fix` clears it by itself. if it's in the code it has to be found first: issue please, attach the dump as a zip, that's how [#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11) and [#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14) got theirs back. once the bit is known, one command clears it on the chip: `sudo itefix clear 0x1038d:10` (the address and the bit, it saves a backup and asks before writing). the older ITE8291 chip (Zephyrus S GX531GW, 2018, F0NK1100 firmware) has another layout: `fix` doesn't write to it, `clear` does, and there it rewrites only the 1 KiB with the bit ([#19](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/19)). if one erase there wipes more than that, it puts the rest back right away, and if a write gets cut off, the same command run again finishes it from the backup.
   - **slot table not found**: a layout itefix doesn't know (for example the 2025 Flow Z13). itefix won't write to it. issue please, with the info output.
5. **Linux bonus, auto repair next time:**
   ```
   sudo itefix install-auto --ref mykeyboard.bin
   ```
   when the controller shows up as 048D:89DB again it gets repaired from your dump on its own.
6. **nothing worked**: service. the controller or the keyboard/top case gets replaced.

## is it safe?

honest answer: it writes firmware into a chip, so there is some risk. this is what keeps it small:

- itefix never erases or writes the bootloader (0x0000-0x1FFF) or the update mode block (0x1E000-0x1FFFF). while those two are alive the chip always comes back as 048D:89DB and you can try again
- `refresh` only accepts differences that look like charge leaks (a 0 bit that reads as 1) between the chip and your dump. anything else and it stops before writing
- every sector: erase, check it's blank, write, read back, compare. 4 tries per sector
- it also refuses to write if the bootloader on the chip doesn't match the dump, so you can't flash a dump from a different firmware by accident
- `fix` only takes a file from the same version branch as your chip: .0xx stays .0xx, .4xx stays .4xx. ASUS ships both side by side for the same model with the same bootloader, they look like different keyboard variants, not older and newer
- I tested writing on my GU605MI on Linux. since then people fixed theirs from Windows too ([#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1) GA402XV, [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6) GA401QC), so the Windows part works on real hardware. a Linux live USB is still what I'd use
- keep the laptop on the charger and don't close the lid while it writes

`itefix selftest` runs all the write logic on a simulated chip, no hardware involved. it's written in Rust, to build it yourself: `cargo build --release`. `cargo test` replays 585 recorded runs of the old Python version on the simulated chip and checks that every byte sent to the chip and every line printed is the same.

## my story

- **2026-10-07.** the laptop hard powered off (got stuck going to sleep with RAM full). after that the keyboard was dead for exactly 10 minutes after every power on, then fine. lived like that for a month, waited or used an external keyboard.
- **2026-11-07, 03:18.** another hard power off. now the keyboard never came back at all. lsusb: 89db, every 10 minutes it reconnects and it's 89db again.
- tried a 60 s power drain. reflashed BIOS 329 with EZ Flash. installed Windows next to Linux just to run ASUS stuff: MyASUS, Armoury Crate, Windows Update. Armoury Crate even downloaded the ROG keyboard firmware tool and ran it. its log: product GU605MI, `GetASUSDevice fail`, `GetITEDevice`, done. there is no GU605 firmware in that package, ASUS just doesn't publish it for this model.
- side quest: Windows setup can't see the SSD when Intel VMD is on and the installer sits on the same disk, and my cheap USB stick turned out to be fake (returns garbage after a few GB). great day.
- found a GL703VD recovery repo, a Reddit post about a GU603ZW and the kbfw tool (links below). dumped my chip read only. inside: firmware `FGA00000.GU605 .415`, controller ITE8252, two copies of the keyboard app, A and B.
- disassembled the bootloader (it's an Andes NDS32 CPU, binutils 2.41 still has the disassembler). the bootloader checks a 16 bit checksum of the app copy. copy B was bad with two flipped bits. copy A was fine when read slowly in update mode, but the chip itself read it wrong at boot. and while I was digging, two more bits leaked in A (0xAC4E `d5` became `f5`, 0x11418 `00` became `40`).
- wrote A back from my dump, 110 sectors, 45 seconds. at the next update mode timeout the chip came back as `0b05:19b6`. rebooted twice, keyboard alive 1.2 seconds after power on. first time since october.
- why the flash leaks I don't know for sure. heat, a weak chip, maybe the cola I spilled on this keyboard a year ago. if it happens again the auto repair kicks in.

technical details (flash map, checksum, boot flow, protocol): [docs/how-it-works.md](docs/how-it-works.md)

## which laptops does itefix work on

**tested on real hardware:** ROG Zephyrus G16 **GU605MI** (2024, ITE8252, firmware .415). the other GU605M variants (GU605MV, GU605MY, GU605MZ, GU605MU) are most likely the same.

**fixed with itefix by other people:** Zephyrus G14 GA402XV ([#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1), Windows), G14 GA402XZ ([#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9)), G16 GU603VV ([#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11), Windows), M16 GU603ZM ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13), [#20](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/20), Windows), Duo 16 GX650PZ ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14), Linux), G14 GA401QM ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16), Windows), G14 GA401QC ([#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6), Windows, patched itefix), Flow X16 GV601RW ([#18](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/18), Windows).

**should work, not tested by me:** same ITE8252 chip and same bootloader. `itefix info` reads all 47 official ASUS keyboard images for these and both checksums pass, and kbfw already brought a G614PP back with the same protocol:

ROG Strix G16 / G18 / SCAR: G614FM, G614FP, G614FR, G614JI, G614JJ, G614JU, G614JV, G614JZ, G614PM, G614PP, G614PR, G615JM, G615JMR, G615JPR, G615LM, G615LP, G615LR, G615LW, G634JY, G634JZ, G635LR, G635LW, G635LX, G713PI, G713PU, G713PV, G733PY, G733PZ, G814FM, G814FP, G814JI, G814JU, G814JV, G814JZ, G814PM, G814PP, G815JMR, G815JPR, G815LM, G815LP, G815LR, G815LW, G834JY, G834JZ, G835LR, G835LW, G835LX

the official ASUS keyboard firmware for all of them is in [firmware/asus/](firmware/), taken unchanged from the ASUS "ROG Keyboard Firmware Update" packages. so even if the firmware on your chip is completely dead, `itefix fix` downloads the right file and puts it back, from Linux too, where the ASUS tool doesn't run. it picks the version whose bootloader matches your chip.

**Zephyrus 2021-2023, slot table at 0x3FC00:** firmware `FGA01200` / `FGA01300` / `FGA01400`, `ITE8259` in the chip strings (GA401Q, GA503, GA402R, GU603Z, GX650P). same bootloader, only the slot table sits at the end of the chip and app B is empty. puneethsaiN found it in [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6). fixed by people with itefix or by hand: G14 GA401QC ([#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6)), M16 GU603ZW ([#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8)), M16 GU603ZM ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13)), Duo 16 GX650PZ ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14)), G14 GA401QM ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16)). clean GU603ZM .404 and .004, GX650PZ .304 and GA401QM .005 are in [firmware/](firmware/). official ASUS firmware for GA503 (IC, IE, IH, IM, QC, QE, QM, QR, QS, .009 and .409) is in [firmware/asus/](firmware/), out of the ASUS tool, shared in [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2).

**not supported:** ROG Flow Z13 GZ302 (2025): itefix doesn't recognize the layout and refuses to write, nothing breaks. older GL703VD / GL502VMK: unknown.

**ProArt P16 H7606 (2024-25):** slot table at 0x31830, `itefix info` reads it since 0.4.0. there's a clean H7606WP .005 in [firmware/](firmware/). for the other P16 variants the official image is in Windows itself ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3)), `fix` on Windows finds it there and uses it.

## firmware in this repo

[firmware/](firmware/) has the official ASUS keyboard firmware for 47 Strix models and 9 Zephyrus G15 GA503 models, plus dumps from real laptops: my GU605 .415, GA402XZ .019 and GU603VV .419 (app B), GU603ZM .404 and .004, Duo 16 GX650PZ .304, G14 GA401QM .005, ProArt P16 H7606WP .005, Flow X16 GV601RW .402, 108 files, `itefix fix` picks from them automatically. no file for your model? if the leaked bit landed in empty space, where the firmware has only zeros (about a third of all leaks), `fix` clears it on your own firmware, no file needed. a bit in the code itself it won't guess: send me the backup, finding those got a lot quicker. **if itefix fixed your keyboard, send me your dump**: `itefix info` it, zip it, open an issue with the "share a dump" template and attach the zip. the next person with your model won't have to wait for ASUS.

## laptops with the same 048D:89DB symptom

| model | source | what helped |
|---|---|---|
| ROG Zephyrus G16 GU605MI | this repo | rewrote app A from own dump |
| ROG Zephyrus M16 GU603ZW | Reddit, u/franz13ade | kept own bootloader, app from GZ301 firmware |
| ROG Strix G16 G614PP | fosfuchs/kbfw | reflashed official G614PP firmware from Linux |
| ROG Strix G16 G614PR | ROG forum | official tool doesn't support it |
| ROG Flow Z13 GZ302EA | bazzite issue | official ROG Keyboard Firmware Update tool |
| ROG GL703VD | GitHub + iFixit guide | official tool with GL703GE firmware renamed |
| ROG GL502VMK | kbfw issue | kbfw with an extra erase step |
| ROG Zephyrus G15 GA503QR | [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) | official ROG keyboard tool, after adding the `Nkey_info` registry value |
| ROG Zephyrus G14 GA401QC | [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6) | app A from the official GA503QC .009 (same bootloader) |
| ROG Zephyrus G14 GA402XV | [#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1) | rewrote the one sector with a leaked bit, from Windows |
| ROG Zephyrus G14 GA402XZ | [#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9) | cleared one leaked bit in app B, `refresh --slots B` |
| ROG Zephyrus M16 GU603ZW | [#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8) | cleared one leaked bit in app A |
| ROG Zephyrus M16 GU603ZM | [#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13) | cleared one leaked bit in app A (0x1918E, found by comparing with the GU603ZW .404), `refresh --slots A` |
| ROG Zephyrus M16 GU603ZM | [#20](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/20) | cleared one leaked bit in app A of the .004 (0x37BD, a pop25 that didn't match its push25), `itefix clear` from Windows |
| ROG Flow X16 GV601RW | [#18](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/18) | cleared one leaked bit in app A (0x148C7, in a table that counts down, found by `itefix-tools leak`), `itefix clear` from Windows |
| ROG Zephyrus Duo 16 GX650PZ | [#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14) | cleared one leaked bit in app A (0x1038D, a wrong address in one instruction, found by lining the code up with the GU603ZM .404), `refresh --slots A` |
| ROG Zephyrus G14 GA401QM | [#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16) | cleared one leaked bit in app A (0x16900, a lone byte in empty space), `refresh --slots A` |
| ProArt P16 H7606WI | [#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3) | fixed one bit in B, rewrote the half written A from the official CFU payload |
| ProArt P16 H7606WP | [#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3) | A half written, B fine and selected, still stuck. rewrote A from the official CFU payload, survives cold boots |
| ROG Zephyrus G16 GU603VV | [#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11) | cleared one leaked bit in app B (0x272FF, found without a clean dump), `refresh --slots B` |
| ROG Strix G17 G713QR | [#4](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/4) | open: one leaked bit in app A, B fine |
| ROG Zephyrus G14 GA402RJ | [#7](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/7) | open |
| ROG Strix SCAR 15 G533QS | [#5](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/5) | open |

if yours is not here, open an issue, I'll add it.

## links that helped me

- [fosfuchs/kbfw](https://github.com/fosfuchs/kbfw): Linux flasher for these ITE keyboard chips, the protocol came from here
- [kbfw issue #1](https://github.com/fosfuchs/kbfw/issues/1): GL502VMK, erase before write
- [Reddit, r/ZephyrusM16: GU603ZW keyboard stuck in ITE Upgrade Mode, fixed by cross-flashing the keyboard MCU](https://www.reddit.com/r/ZephyrusM16/comments/1wkctzb/fixed_asus_rog_zephyrus_m16_gu603zw_internal/)
- [cmckenzie236-dot/GL703VD-keyboard-recovery](https://github.com/cmckenzie236-dot/GL703VD-keyboard-recovery) and the [iFixit guide](https://www.ifixit.com/Guide/ASUS+ROG+GL703VD+Dead+Keyboard+&+RGB+Firmware+Recovery/229696)
- [ublue-os/bazzite #4939](https://github.com/ublue-os/bazzite/issues/4939): Flow Z13 GZ302EA stuck in ITE bootloader mode
- [ROG forum: Strix G16 G614PR keyboard stopped working after BIOS 316](https://rog-forum.asus.com/t5/gaming-notebooks/rog-strix-g16-g614pr-built-in-keyboard-stopped-working-after/td-p/1153955)
- [linux-hardware.org: 048d:89db ITE Upgrade Mode](https://linux-hardware.org/?id=usb:048d-89db)

## support the project

itefix is free. if it brought your keyboard back and you want to say thanks: [paypal.me/FarisRustamov](https://paypal.me/FarisRustamov), any amount, totally optional.

what helps just as much: your dump (see [firmware in this repo](#firmware-in-this-repo)), and an issue when something didn't work. the next person with your laptop has it easier.

## license

MIT for the code, see [LICENSE](LICENSE). the files in firmware/ are ASUS firmware (official packages and dumps read out of the laptops' own chips), shared only so people can repair their own hardware.
