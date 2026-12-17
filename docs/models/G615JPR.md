---
title: "ASUS ROG Strix G16 G615JPR keyboard not working, ITE Upgrade Mode fix"
description: "ASUS ROG Strix G16 G615JPR built-in keyboard dead, even in BIOS, 048D:89DB ITE Upgrade Mode in Device Manager. what I know about this model and a free tool that fixes it on Windows and Linux."
tagline: "keyboard dead, even in BIOS? what I know about the G615JPR and how to fix it"
lang: en
---

# ROG Strix G16 G615JPR: keyboard not working

the built-in keyboard of your G615JPR is dead everywhere, even in BIOS, the touchpad still works, and Device Manager shows `HID\VID_048D&PID_89DB` ("ITE Upgrade Mode")? then the keyboard controller is stuck in its update mode. it often comes back by itself after about 10 minutes. why that happens is on the [main page](../).

## what I know about the G615JPR

**clean firmware in this project.** `itefix fix` picks the right file by itself, even if the firmware on your chip is completely gone:

- .214: official ASUS firmware, both copies clean ([file](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/firmware/asus/G615JPR/FGA00000.G615JPR.214))
- .317: official ASUS firmware, both copies clean ([file](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/firmware/asus/G615JPR/FGA00000.G615JPR.317))

## fix it on Windows

1. plug in the charger
2. download [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) and open it. if Windows says "Windows protected your PC": click **More info**, then **Run anyway** (the program isn't signed, that costs money every year)
3. the window checks the keyboard chip. click **Repair keyboard**, it saves a backup and asks before writing: click **Write**
4. when it's done: hold Shift, click Shut down, wait 30 s, turn on

Linux and the details: [step by step guide](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/GUIDE.md). if it doesn't work, [open an issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues), I'll help.

[all models](./)
