---
title: How the ASUS ITE keyboard controller works and why it gets stuck in 048D:89DB
description: Flash map, slot table, checksum, boot flow and ISP protocol of the ITE8252 keyboard MCU in ASUS ROG laptops (GU605MI). Why the keyboard ends up in ITE Upgrade Mode.
---

# how it works

everything here is from my GU605MI (controller ITE8252, firmware `FGA00000.GU605  .415`). I read the chip, disassembled the bootloader and compared with official ASUS images for Strix G614. other models may differ in details, itefix checks the layout before it writes anything.

## the chip

the keyboard is not wired to the main EC. it has its own MCU (ITE IT8252, Andes NDS32 core) with 256 KiB of flash, sitting on USB as `0b05:19b6 N-KEY Device` when it runs normally. the main EC of the laptop is a different ITE chip (IT8856 on mine) and its firmware is in the BIOS image. the keyboard firmware is not in the BIOS, so a BIOS reflash doesn't touch it.

## flash map (GU605MI, fw .415)

| range | what |
|---|---|
| `0x00000-0x01FFF` | bootloader, string `IT8297-BOOT-V1.1`, ITE flash signature at `0x80` |
| `0x02000-0x1D7FF` | app A (keyboard firmware), base `0x2000` |
| `0x1E000-0x1FFFF` | ISP block `ITE8297-BBK`, this is what shows up as `048D:89DB ITE Upgrade Mode` |
| `0x20000-0x3B7FF` | app B, same code linked for `+0x1E000` |
| `0x3C000-0x3C3FF` | firmware name + slot table at `0x3C030` |
| `0x3C400-0x3D7FF` | settings the app saves at runtime |
| `0x3E000-0x3FFFF` | empty |

official Strix G614 images use a newer bootloader: slot table at `0x3C400`, apps end at `0x1DFFF` / `0x3BFFF`, plus a `$IEC` record at `0x3F800`.

## slot table

| offset | size | value on my chip |
|---|---|---|
| +0x00 | u32 | app A checksum start `0x2002` |
| +0x04 | u32 | app A end `0x1D7FF` |
| +0x08 | u32 | app A base `0x2000` |
| +0x0C | u32 | app B checksum start `0x20002` |
| +0x10 | u32 | app B end `0x3B7FF` |
| +0x14 | u32 | app B base `0x20000` |
| +0x18 | u8 | which slot to try first (0 = A) |
| +0x1A | u16 | chip id `0x8252` |

## checksum

the first two bytes of each app are a **big endian** u16. the app is valid when

```
stored == (-sum(bytes[start .. end])) & 0xFFFF
```

every official image I checked passes this for both slots.

## boot flow

bootloader (NDS32, disassemble with binutils 2.41 `objdump -b binary -m n1h_v3 -EB`):

1. `0x0000` jumps to `0x0C00`, init, then main at `0x1D32`
2. main reads the table at `0x3C000`, checks the chip id at `+0x4A`, picks the slot from `+0x48`
3. checksum routine at `0x0800`. pass: maps the last 1 KiB of the slot (`end - 0x3FF`, the vector page) to address 0 through registers `0xF01040-0xF01042` and jumps to 0, the keyboard app starts
4. fail: tries the other slot. both fail: jumps to the ISP block at `0x1E000`

ISP block (main at `0x1ED16`): enumerates as `048D:89DB`, waits `600000` ms for an updater, then resets the MCU. that's the 10 minute loop.

the app itself only jumps to the ISP block on HID command `0x09` from the host (the ASUS updater uses it, the app writes `0x99` to `0xF020FF` first so the ISP block knows it was asked).

## what happened to mine

- app B: checksum off by exactly `0x30`, two bits flipped 0 to 1 (one of them at `0x36C60`, `00` became `20`)
- app A: read fine through the ISP block at first. while I was working on it two more bits leaked: `0xAC4E` `d5` to `f5`, `0x11418` `00` to `40`
- every flip is 0 to 1. a programmed cell losing charge reads as 1, so this is charge loss (retention), not wear
- in october the bootloader read A wrong only on a cold start, and after the 10 minute ISP restart (chip warm) it read it fine, that's why the keyboard woke up after 10 minutes. later it failed every time

the ISP block reads slowly enough that weak cells still come out right. so a dump made in ISP mode can be cleaner than what the bootloader sees at boot. that's the whole trick: dump, verify the checksum on the PC, write the same bytes back so every cell gets a full charge again.

## other laptops (from the issues)

people sent dumps and results for models I don't have. what we know so far:

- **Zephyrus 2021-2023** (`FGA01200`: GA401Q, GA503, `FGA01300`: GA402R, GU603Z, `FGA01400`: GX650P, `ITE8259` in the strings): same `IT8297-BOOT-V1.1` bootloader build, byte for byte. slot table at `0x3FC00`, apps end at `0x1DFFF` / `0x3BFFF`, app B is empty (all FF), the chip id field says `0x19B6`. found by puneethsaiN in [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6). the official GA503 images ([#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2)) come without the ISP block, `0x1E000-0x1FFFF` is FF, probably programmed at the factory. itefix never writes there anyway, it only checks that the chip still has one
- **version branches.** on these the config record at `0x3C030` has a byte equal to the first digit of the version: `00` in GA503QR .009, `04` in .409 and in GU603ZW .404. the ASUS tool carries both branches for every GA503 model with the same bootloader, and versions go up inside one branch (.007 to .009, .416 to .419). so a branch looks like a keyboard variant, not older vs newer. itefix never writes another branch
- **the fallback to the other copy isn't the same everywhere.** on my GU605 a bad slot means the bootloader tries the other one. but [#4](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/4) (G713QR: A bad, B OK, table says A first) stays stuck, and [#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3) (H7606WI and H7606WP) only came back when A was complete again, even with B fine and selected. on the H7606WP it only happened at a real power on (hard power off, EC reset), never on a normal restart, and the 10 minute ISP timeout did start B once. [#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9) (GA402XZ) did boot from a fixed B with A still broken. so don't count on the second copy
- **ProArt P16 H7606**: ITE8252, slot table at `0x31830` (right after app B, the FGA name record is at `0x31800`), app A ends at `0x137FF`, app B at `0x317FF`. itefix reads it since 0.4.0. the official image is `H7606xx_REG.payload.bin` in the ASUS Component Firmware Update package that Windows installs, format in [firmware/README](../firmware/README.md)
- **leak spots.** GU605 `0x36C60` and GA402XZ `0x36C19`: both app B, both the `0x20` bit, both in a run of zeros, same sector. coincidence or a weak spot, don't know yet. GU603VV `0x272FF` is in the middle of code. GU603ZM `0x1918E`: app A, the `0x04` bit, in 33 KB of zeros near the end of A. GX650PZ `0x1038D`: app A, the `0x10` bit, in code: `sbi $r0, [$r6 + #0xa59]` that should be `#0xa49`, the same 16 bytes are in 67 other files, always with `49`. GA401QM `0x16900`: app A, the `0x20` bit, a lone byte in 40 KB of zeros after the code
- **a leaked bit in empty space** (since 1.0.0). most of a copy after the code is zeros. a byte with one bit set, alone between at least 1024 zero bytes on each side, is a leak: in the 106 files in [firmware/](../firmware/) a real byte never has more than 39 zeros on its shorter side, the leaks people had all had over 10000. `fix` clears these bytes on the chip's own firmware only if they add up to exactly what the checksum is off by, at most 4 of them, one bit each. anything less clear and it writes nothing. that would have repaired GU603ZM, GA402XZ and GA401QM without a clean file, not GU603VV or GX650PZ (in code)
- **finding a bit without a clean dump** ([#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11)). when the other copy is a different build, comparing bytes doesn't help. what worked: disassemble the broken copy, line it up instruction by instruction with the other copy and with the official images (branch targets masked), then for every unmatched instruction clear each bit that could have leaked and see if it turns into the instruction the references have. on GU603VV that gave `sethi $r3, #0xf01` that should be `sethi $r1`: the next three instructions read and write `[$r1 + 0x603]` and nothing uses r3, and the same 16 bytes are in the official images 1061 times, always with r1
- **ranking the candidates by the other firmware** (`itefix-tools leak`). what took hours by hand in #11 and #14 is now one command for me: for every byte that has the leaked bit set, clear the bit and look up the 16 bytes around it in all the clean firmware in [firmware/](../firmware/) and in the dump's own good copy. the leak is where those bytes are common with the bit cleared and exist nowhere as they are. with the model's own file left out, the bit from #11 comes first with 62 models against 17 for second place, the one from #14 with 59 against 29. on 630 random leaks in code, with the model's own files left out each time, the first place was right 590 times, so it's a list for a person to check, `fix` never writes from it. once the bit is known, `itefix clear 0x1038d:10` clears it on the chip
- **a bit that reads differently each time.** a cell that is almost out of charge can read 1 once and 0 the next time. when the two reads of the chip don't agree, itefix reads it twice more and lists the bytes that changed. the lower value of every such byte (the AND of all reads) is what was written. if that makes a broken copy's checksum exactly right, at most 8 bytes, `fix` writes it back
- **the official payload on the computer** (ProArt P16). on Windows `fix` looks for `MODEL_REG.payload.bin` in `C:\Windows\System32\DriverStore\FileRepository`, checks the model name and the version branch inside, and takes it only if both copies in it add up. it goes before anything `fix` would repair by itself
- **ASUS's own tool as the last thing to try.** when there is nothing clean to write, `fix` on Windows prints the `reg add` command from [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) with the version read from the chip. with that value in the registry the ASUS keyboard tool stops quitting with `GetASUSDevice fail` on a stuck chip
- **a sibling model of the same build** ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13)). GU603ZM .404 and GU603ZW .404 ([#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8)) are the same build: inside app A they differ only in the checksum, the name and one model id (`movi $r2, #0x402` vs `#0x403`). a plain byte compare left one extra bit at `0x1918E` (`04`, `00` on the ZW). the proof is the checksum: the one stored in the GU603ZM header (`0xd7f1`) is exactly the ZW one (`0xd7e6`) plus the name and the model id (`+10 +1`), so ASUS built it with `00` there. worth trying first when the same version exists for another model

## ISP protocol

HID feature reports, report id 0, 64 byte payload. same as the official "ROG Keyboard Firmware Update" tool, worked out by [fosfuchs/kbfw](https://github.com/fosfuchs/kbfw).

| command | payload | meaning |
|---|---|---|
| read | `D1 a0 a1 a2 n` then GET | reply `D1 a0 a1 a2 n data[n]`, n = 56 |
| erase | `C2 a0 a1 a2 01 00` | erase one 1 KiB sector (I checked: neighbours stay intact) |
| stage | `C1 off_lo off_hi n data[n]` x18 | fill the 1 KiB staging buffer, 57 bytes per frame (last one 55) |
| stage check | `D0 AC 02 39 data[0x2AC:+57]` then GET | reply byte 1-2 = 16 bit sum of the staging buffer |
| program | `C3 a0 a1 a2 00 04`, `C0 72 00 39 data[0x72:+57]` then GET | write the staged sector |
| reset | `C4` | restart the MCU (itefix doesn't use it, the 10 minute timeout does the same) |

`a0 a1 a2` is the flash address, low byte first.

## what itefix refresh does

1. reads bootloader and ISP block, must match your dump (otherwise wrong dump or other firmware, it stops)
2. reads every sector of the app slot. accepts only "0 in the dump, 1 on the chip" differences, at most 8 bits per sector
3. per sector: erase, poll until blank, stage, compare the staging sum, program, read back and compare, up to 4 tries
4. reads everything again and verifies
5. never writes below `0x2000` or inside `0x1E000-0x1FFFF`, there is a hard check in the code
