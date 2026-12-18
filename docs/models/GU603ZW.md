---
title: "ASUS ROG Zephyrus M16 GU603ZW keyboard not working, ITE Upgrade Mode fix"
description: "ASUS ROG Zephyrus M16 GU603ZW built-in keyboard dead, even in BIOS, 048D:89DB ITE Upgrade Mode in Device Manager. what I know about this model and a free tool that fixes it on Windows and Linux."
tagline: "keyboard dead, even in BIOS? what I know about the GU603ZW and how to fix it"
lang: en
---

# ROG Zephyrus M16 GU603ZW: keyboard not working

the built-in keyboard of your GU603ZW is dead everywhere, even in BIOS, the touchpad still works, and Device Manager shows `HID\VID_048D&PID_89DB` ("ITE Upgrade Mode")? then the keyboard controller is stuck in its update mode. it often comes back by itself after about 10 minutes. why that happens is on the [main page](../).

## what I know about the GU603ZW

**no clean firmware for this model in the project yet.** itefix still reads the chip first. if only one of the two copies on it leaked and the other is fine, it writes the good one back fresh, sometimes that's enough. a bit that leaked into empty space, where the firmware has only zeros, it clears by itself. if it says "no clean dump", nothing was written: open an issue with your backup file. the leaked bit can often be found by hand (like in [#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11), [#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13), [#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14)).

**fixed before:** one leaked bit in app A cleared ([#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8)).

## fix it on Windows

1. plug in the charger
2. download [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) and open it. if Windows says "Windows protected your PC": click **More info**, then **Run anyway** (the program isn't signed, that costs money every year)
3. the window checks the keyboard chip. click **Repair keyboard**, it saves a backup and asks before writing: click **Write**
4. when it's done: hold Shift, click Shut down, wait 30 s, turn on

Linux and the details: [step by step guide](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/GUIDE.md). if it doesn't work, [open an issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues), I'll help.

[all models](./)
