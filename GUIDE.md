# simple guide: ASUS ROG laptop keyboard died

for people who aren't into computers. step by step, about 15 minutes. if something is unclear, ask in [issues](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/new/choose), I'll help.

[по-русски](GUIDE.ru.md) | [detailed version](README.md)

## Windows, the easy way

1. plug in the charger. no USB keyboard needed for this way, the touchpad is enough
2. download [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) and open it (double click, it's in your Downloads folder)
3. Windows will probably show a blue window "Windows protected your PC". click **More info**, then **Run anyway**. the program isn't signed, a certificate costs money every year
4. a window opens and checks the keyboard chip. if it says the chip is stuck in update mode, click **Repair keyboard**. it saves a backup, finds the right firmware and asks before writing: click **Write**. under a minute. don't close the lid, don't turn it off
5. when it says **Firmware written successfully**: hold **Shift** and click **Shut down**, wait 30 seconds, turn the laptop on
6. if it says **No changes were made** instead: click **Report a problem**. the issue opens with everything filled in, and next to it a folder with your backup, already zipped. drag the zip into the issue and send it, I'll have a look

pictures of every step are on the [website](https://teafaris.github.io/ite-upgrade-mode-fix/).

the exe doesn't start, the antivirus deleted it, or you're on Linux? then the steps below, they do the same with a terminal.

## what you need

- any USB keyboard, plug it into the laptop (the built-in one doesn't work, right)
- the charger, keep the laptop plugged in the whole time
- internet

## step 1. install the program

**Windows:**

1. right click the **Start** button (the Windows logo at the bottom)
2. pick **Terminal** (on older Windows it's called **Windows PowerShell**)
3. a window with text opens. copy this line:
   ```
   irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
   ```
4. right click inside the terminal window, the line gets pasted. press **Enter**
5. wait a few seconds. at the end it says `installed`
6. close the window and open the terminal again (like in 1 and 2)

**Linux:** open a terminal and paste
```
curl -fsSL https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.sh | sudo sh
```

## step 2. check it's this exact problem

type this and press Enter:
```
itefix status
```
on Linux: `sudo itefix status`

- it says **`stuck in ITE Upgrade Mode`**: that's it, go on
- it says **`runs normally`**: the keyboard controller is alive, so the problem is somewhere else (the keyboard itself, the cable). this program won't help, better go to a repair shop
- it says **`no ASUS N-KEY or ITE Upgrade Mode device found`**: also not this case

## step 3. fix it

type this and press Enter:
```
itefix fix
```
on Linux: `sudo itefix fix`

the program will:
1. read the keyboard chip and save a copy into your user folder (file `itefix-backup-...bin`)
2. decide what to write: your own firmware if it's still fine, or a clean one from this project. there is one for 47 ROG Strix models (G614, G615, G634, G635, G713P, G733, G814, G815, G834, G835), 9 Zephyrus G15 GA503 models, the Zephyrus G14 GA402XZ and GA401QM, the Zephyrus G16 GU605 and GU603VV, the Zephyrus M16 GU603ZM, the Zephyrus Duo 16 GX650PZ, the Flow X16 GV601RW and the ProArt P16 H7606WP
3. ask for permission. type **`YES`** in capitals and press Enter

while it writes (less than a minute): **don't close the lid, don't turn it off, don't pull the charger.**

## step 4. restart

when it says **`DONE`**: shut the laptop down completely, wait 30 seconds, turn it on. on Windows hold **Shift** while you click Shut down, a normal shut down there doesn't really turn things off.

keyboard works? fixed. one more thing: don't delete `itefix-backup-...bin`, put it in the cloud or on your phone. and if you can, [share it here](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/new/choose) ("share a dump" template, zip the file first), it helps the next person with the same laptop.

## if it didn't work

- **`no clean dump for ... yet`**: there is no clean firmware for your model yet, and the leaked bit is not one itefix can clear on its own (a bit that leaked into empty space it clears by itself). nothing was written, nothing broke. open an [issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/new/choose), paste all the text from the window and attach the backup file (`itefix-backup-...bin`) as a zip. on Windows there's also a `reg add` command under the error: it's for ASUS's own keyboard tool, worth a try (it got a GA503QR back in [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2))
- **`layout itefix doesn't know`**: you have a different controller, the program doesn't know it and leaves it alone on purpose. paste the text into an issue too
- **any other error, or the keyboard still doesn't work**: paste all the text from the window into an issue

## can it break my laptop?

the program never touches the part of the chip that is responsible for flashing it. so even if something goes wrong the chip stays in the same mode and you can try again. I tested writing on my own laptop on Linux. on Windows it does the same thing but I tested it less, so if you have a Linux USB stick, that's the safer way.
