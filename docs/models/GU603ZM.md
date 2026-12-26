---
title: "ASUS ROG Zephyrus M16 GU603ZM keyboard not working, ITE Upgrade Mode fix"
description: "ASUS ROG Zephyrus M16 GU603ZM built-in keyboard dead, even in BIOS, 048D:89DB ITE Upgrade Mode in Device Manager. what I know about this model and a free tool that fixes it on Windows and Linux."
tagline: "keyboard dead, even in BIOS? what I know about the GU603ZM and how to fix it"
lang: en
---

# ROG Zephyrus M16 GU603ZM: keyboard not working

the built-in keyboard of your GU603ZM is dead everywhere, even in BIOS, the touchpad still works, and Device Manager shows `HID\VID_048D&PID_89DB` ("ITE Upgrade Mode")? then the keyboard controller is stuck in its update mode. it often comes back by itself after about 10 minutes. why that happens is on the [main page](../).

## what I know about the GU603ZM

**clean firmware in this project.** `itefix fix` picks the right file by itself, even if the firmware on your chip is completely gone:

- .004: dump from a real laptop (#20), one leaked bit in app A fixed, booted, only app A is clean, only that copy is used ([file](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/firmware/GU603ZM/FGA01300.GU603ZM.004.bin))
- .404: dump from a real laptop (#13), one leaked bit in app A fixed, booted, only app A is clean, only that copy is used ([file](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/firmware/GU603ZM/FGA01300.GU603ZM.404.bin))

**fixed before:** one leaked bit in app A cleared: 0x1918E on the .404, found by comparing with the GU603ZW, and 0x37BD on the .004, a pop25 that didn't match its push25 ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13), [#20](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/20)).

## fix it on Windows

1. plug in the charger
2. download [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) and open it. if Windows says "Windows protected your PC": click **More info**, then **Run anyway** (the program isn't signed, that costs money every year)
3. the window checks the keyboard chip. click **Repair keyboard**, it saves a backup and asks before writing: click **Write**
4. when it's done: hold Shift, click Shut down, wait 30 s, turn on

Linux and the details: [step by step guide](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/GUIDE.md). if it doesn't work, [open an issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues), I'll help.

[all models](./)
