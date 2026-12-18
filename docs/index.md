---
title: ASUS ROG laptop keyboard not working, even in BIOS? Fix for ITE Upgrade Mode (048D:89DB)
tagline: the built-in keyboard died, the touchpad still works. why it happens and a free program that fixes it
description: Built-in keyboard of an ASUS ROG laptop (Zephyrus, Strix, ProArt) dead everywhere, even in BIOS, or it only wakes up after 10 minutes. Device Manager shows ITE Upgrade Mode, VID_048D&PID_89DB. Free fix for Windows and Linux.
lang: en
home: true
---

## is this your problem?

- the built-in keyboard doesn't work anywhere: Windows, BIOS, boot menu. not a few keys, all of them
- the touchpad and the power button still work
- the keyboard backlight is dead too
- sometimes it comes back by itself about **10 minutes** after you turn the laptop on, then works until the next power on
- Device Manager has a device with `HID\VID_048D&PID_89DB`, or "ITE Upgrade Mode", "ITE Tech. Inc." (on Linux `lsusb` shows `048d:89db`)
- the ASUS "ROG Keyboard Firmware Update" tool says `GetASUSDevice fail`
- drivers, BIOS update, Windows reinstall, MyASUS, Armoury Crate, holding the power button: nothing helps

if that's you, the keyboard itself is most likely fine. the little chip that runs it lost a few bits of its firmware and now sits in its update mode, waiting for an update that never comes. every 10 minutes it gives up, restarts and tries again. that's why it sometimes wakes up.

this happened to my ROG Zephyrus G16 (GU605MI). I fixed it by reading the chip and writing the same firmware back, and made a program out of it. since then people fixed their Zephyrus G14, G16 and M16 with it, and a ProArt P16 by hand. [list of models](models/)

## fix it on Windows

**1.** plug in the charger. download **[itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe)** and open it. no USB keyboard needed, the touchpad is enough.

**2.** Windows will probably say "Windows protected your PC". that's because the program isn't signed (a certificate costs money every year). click **More info**, then **Run anyway**.

![Windows protected your PC: click More info, then Run anyway](assets/smartscreen.svg)

**3.** the window checks the keyboard chip by itself. if it says the chip is stuck in update mode, click **Repair keyboard**. it reads the chip, saves a copy of it into your user folder (`itefix-backup-....bin`, keep it) and finds the right firmware.

![itefix: The keyboard controller is stuck in update mode, Repair keyboard](assets/window-en-1-stuck.png)

**4.** before it writes anything it asks. click **Write**. it takes under a minute. don't close the lid, don't turn it off.

![itefix asks before writing: Write or Cancel](assets/window-en-2-ask.png)

**5.** when it says "Firmware written successfully": hold **Shift** and click **Shut down** (a normal shut down on Windows doesn't really turn things off), wait 30 seconds, turn the laptop on.

![itefix: Firmware written successfully](assets/window-en-3-done.png)

what it can also say:

- **"The keyboard controller is working normally"**: the chip is alive, so it's not this problem. maybe the keys or the cable inside
- **"Keyboard controller not found"**: it didn't find the keyboard chip at all, neither working nor stuck. if Device Manager shows "ITE Upgrade Mode" anyway, [open an issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/new/choose)
- **"No changes were made"**: there is no clean firmware for your laptop in the project yet, and the damage is not one itefix can repair on its own. click **Report a problem**: the issue opens with everything filled in, and next to it the folder with your backup, already zipped. drag the zip into the issue. often I can find the leaked bit. **Details** also says how to try ASUS's own keyboard tool
- anything else: click **Report a problem**, the text is filled in already

**the exe doesn't start?** do it with PowerShell instead. right click the Start button, Terminal, paste this, Enter:

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
```

close the window, open the Terminal again and type `itefix fix`. that's the same program, for the terminal. if you like terminals: [itefix-cli.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest) on the releases page has the same commands without installing anything. [step by step guide](https://github.com/TeaFaris/ite-upgrade-mode-fix/blob/main/GUIDE.md)

## Linux

```
curl -fsSL https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.sh | sudo sh
sudo itefix fix
```

## questions

**my ASUS ROG keyboard only works after 10 minutes. same thing?**
yes, that's the early stage. that's exactly how mine started, a month before it died for good. fix it now while the firmware still reads fine. and make the backup either way.

**keyboard not working in BIOS, so it's hardware and needs a new top case?**
not necessarily. the keyboard controller is a chip with its own firmware, and it fails before Windows even starts, so BIOS can't see the keyboard either. services usually replace the whole top case. try this first, it costs nothing.

**the ASUS keyboard firmware tool says GetASUSDevice fail**
it looks for the normal keyboard device and doesn't find it, because the chip is stuck in update mode. for a lot of models ASUS doesn't publish the firmware at all. itefix talks to the chip in update mode directly.

**is it safe?**
it writes firmware, so there is some risk. it never touches the part of the chip that makes update mode work, so even if something goes wrong the chip comes back in update mode and you can try again. it saves a backup first, refuses to write anything that doesn't look like a repair, and asks before it writes. details in the [README](https://github.com/TeaFaris/ite-upgrade-mode-fix#is-it-safe).

**does it cost anything?**
no. it's open source, MIT license. if it saved your laptop and you want to say thanks: [paypal](https://paypal.me/FarisRustamov), totally optional.

**my model isn't on the list**
try it anyway. it reads the chip first, says what it can do and writes nothing without asking. if it says "no clean dump", open an issue with the backup file and I'll have a look.

---

[the full story](https://github.com/TeaFaris/ite-upgrade-mode-fix#readme) · [how the chip works](how-it-works.html) · [models](models/) · [source code](https://github.com/TeaFaris/ite-upgrade-mode-fix) · [issues](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues)
