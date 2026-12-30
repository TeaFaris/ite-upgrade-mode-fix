# Не работает клавиатура ASUS ROG, висит "ITE Upgrade Mode" (048D:89DB)? Как я свою починил

**винда: [скачай itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe), открой, нажми «Исправить клавиатуру».** все шаги с картинками на [сайте](https://teafaris.github.io/ite-upgrade-mode-fix/ru/).

[English version](README.md) | не шаришь в компах? [простой гайд по шагам](GUIDE.ru.md)

короче на моём ASUS ROG Zephyrus G16 (GU605MI) умерла встроенная клава. не пара клавиш, а вся, даже в биосе. тачпад и кнопка питания при этом работали. в линуксе `lsusb` показывал вот это

```
048d:89db Integrated Technology Express, Inc. ITE Upgrade Mode
```

вместо нормального `0b05:19b6 ASUSTek Computer, Inc. N-KEY Device`. в винде это устройство с ID `HID\VID_048D&PID_89DB` в диспетчере устройств.

починил сам, без сервиса и без замены клавы. тут моя история, что реально происходит внутри этого чипа, и маленькая утилита `itefix` под линукс и винду, чтобы ты проверил свою и может тоже починил.

## это твой случай?

- встроенная клава не работает вообще нигде: винда, линукс, биос, бут меню
- подсветка клавы тоже мёртвая, тачпад работает
- вместо клавы в системе висит `048D:89DB`, `VID_048D&PID_89DB`, "ITE Upgrade Mode", "ITE Tech. Inc."
- главный признак: клава оживает сама примерно через 10 минут после включения и дальше работает до следующего ребута (я так жил целый месяц)
- в логе асусовской утилиты "ROG Keyboard Firmware Update" написано `GetASUSDevice fail` и `GetITEDevice`
- MyASUS, Armoury Crate, Windows Update, обновление биоса, слив питания, переустановка драйверов не помогают

если почти всё совпало, читай дальше.

## коротко

у клавы свой маленький контроллер (у меня ITE IT8252) со своей флеш памятью. эта флешка потихоньку теряет заряд и биты переворачиваются из 0 в 1. загрузчик при каждом включении проверяет контрольную сумму прошивки клавы, видит мусор и уходит в режим обновления (это и есть устройство 048D:89DB), где ждёт прошивальщик, который никогда не придёт. через 10 минут сдаётся, перезапускается и пробует снова.

когда я читал чип в режиме обновления, прошивка читалась ещё правильно. я её сдампил и записал ту же самую обратно. ячейки снова заряжены, сумма сходится, клава живая, и с холодного старта тоже.

## быстрый старт

нужна внешняя USB клава, понятное дело.

линукс:

```
curl -fsSL https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.sh | sudo sh
sudo itefix status
```

винда: скачай [itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe) и открой. это окно, которое делает `status` и `fix` одной кнопкой и спрашивает перед записью. если починить не вышло, **Сообщить о проблеме** открывает issue, где всё уже заполнено, а бэкап уже запакован в zip. он не подписан, поэтому винда скажет "Система Windows защитила ваш компьютер": Подробнее, Выполнить в любом случае. собирает его сам GitHub из кода в этой репе ([workflow](.github/workflows/release.yml)), sha256 лежит рядом на странице релиза. `itefix-cli.exe` на [странице релиза](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest) это та же программа с командами ниже, для терминала.

или через PowerShell, те же команды для терминала (качает itefix-cli.exe без браузера):

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
itefix status
```

дальше самый простой путь, одна команда которая делает всё сама (бэкап, выбор прошивки, спрашивает перед записью):

```
sudo itefix fix        # линукс
itefix fix             # винда
```

это одна маленькая программа, больше ничего ставить не надо. ниже по шагам то же самое что делает `fix`, если хочешь руками.

## что делать если у тебя так же

1. **проверь что это оно.** `itefix status` должен сказать что контроллер висит в ITE Upgrade Mode (048D:89DB).
2. **сначала скучное и безопасное.** полностью выключи, вытащи зарядку, зажми питание на 60 секунд. обнови биос. если на сайте ASUS для твоей точной модели есть "ROG Keyboard Firmware Update tool" (раздел Firmware), запусти его в винде. у Strix G614 / G814 / G634 / G834 / G713 / G733 и Flow Z13 GZ302 он есть. у Zephyrus G16 GU605 нету, поэтому я тут и оказался. если утилита отваливается с `GetASUSDevice fail`, попробуй трюк с реестром из [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) (прописать свою версию прошивки в `HKLM\SOFTWARE\ASUS\Nkey_info`, "FW version"), так вернули GA503QR. если `itefix fix` в винде нечего записать, он сам пишет эту команду с твоей версией.
3. **сразу сдампи чип.** это только чтение, ничего не ломает:
   ```
   sudo itefix dump -o mykeyboard.bin
   ```
   не тяни. утечки становятся хуже, у меня за два часа утекло ещё 2 бита. файл закинь в облако или на телефон, это твоя единственная чистая копия.
4. **посмотри что внутри:** `itefix info mykeyboard.bin`
   - **app A: checksum OK**: отлично, прошивка ещё читается. чинится так:
     ```
     sudo itefix refresh --ref mykeyboard.bin
     ```
     потом подожди до 10 минут или выключи и включи ноут. у меня сработало именно это.
   - **app A bad** (B живая или обе битые): свой дамп обратно не пиши. глянь в [firmware/](firmware/), есть ли чистый дамп твоей модели, и бери его (`refresh --ref` если версия та же, `flash` если другая). для твоей модели пока ничего нет: открой issue с выводом `itefix info`, может у кого-то есть.
   - **`boots slot B first`** в строке `slot table`: тогда живой должна быть и B, те же шаги с `--slots B`. и одной копией не ограничивайся: некоторые загрузчики висят, пока битая A, даже если B живая и выбрана ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3), [#4](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/4)). `fix` чинит каждую битую копию, для которой есть чистая
   - **sums 0x20 more than it should** (или 0x10, 0x40...): это один утёкший бит. если он в пустом месте, `fix` уберёт его сам. если в коде, его сначала надо найти: кидай issue и прикрепи дамп в zip, так вернули клаву в [#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11) и [#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14). когда бит известен, его убирает одна команда: `sudo itefix clear 0x1038d:10` (адрес и бит, сначала бэкап, перед записью спросит). у старого чипа ITE8291 (Zephyrus S GX531GW, 2018, прошивка F0NK1100) другая раскладка: `fix` в него не пишет, `clear` пишет, и там перезаписывает только тот 1 КиБ, где бит ([#19](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/19)). если одно стирание там сносит больше, он сразу дописывает остальное обратно, а если запись оборвалась, та же команда ещё раз доделывает её из бэкапа.
   - **slot table not found**: разметка, которую itefix не знает (например Flow Z13 2025). itefix туда писать не будет. тоже кидай issue с выводом info.
5. **на линуксе можно автопочинку на будущее:**
   ```
   sudo itefix install-auto --ref mykeyboard.bin
   ```
   если контроллер опять вылезет как 048D:89DB, он сам починится из твоего дампа.
6. **ничего не помогло**: сервис. меняют контроллер или клаву/топкейс.

## это безопасно?

честно: оно пишет прошивку в чип, так что риск есть. вот что его уменьшает:

- itefix никогда не стирает и не пишет загрузчик (0x0000-0x1FFF) и блок режима обновления (0x1E000-0x1FFFF). пока они живые, чип всегда вернётся как 048D:89DB и можно пробовать снова
- `refresh` принимает только разницу похожую на утечку заряда (бит 0 читается как 1) между чипом и твоим дампом. если что-то другое, останавливается до записи
- каждый сектор: стереть, проверить что пустой, записать, прочитать обратно, сравнить. 4 попытки на сектор
- если загрузчик на чипе не совпадает с дампом, писать тоже откажется. так что прошивку от другой версии случайно не зальёшь
- `fix` берёт файл только той же ветки версии, что на чипе: .0xx остаётся .0xx, .4xx остаётся .4xx. асус кладёт обе рядом для одной модели с одинаковым загрузчиком, похоже это разные варианты клавы, а не старая и новая
- запись проверял на своём GU605MI под линуксом. с тех пор люди чинили и из винды ([#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1) GA402XV, [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6) GA401QC), так что виндовая часть на железе работает. я бы всё равно брал лайв флешку с линуксом
- ноут на зарядке и крышку пока пишет не закрывать

`itefix selftest` гоняет всю логику записи на симуляции чипа, без железа. написано на Rust, собрать самому: `cargo build --release`. `cargo test` прогоняет 585 записанных запусков старой версии на питоне на симуляции чипа и проверяет, что каждый байт в чип и каждая строка вывода те же самые.

## моя история

- **7 октября 2026.** ноут жёстко вырубился (завис при уходе в сон, оперативка была забита). после этого клава каждый раз после включения была мёртвой ровно 10 минут, потом норм. так и жил месяц, ждал или сидел с внешней клавой.
- **7 ноября 2026, 03:18.** ещё одно жёсткое выключение. теперь клава вообще не возвращалась. lsusb: 89db, каждые 10 минут переподключается и опять 89db.
- пробовал слив питания на 60 секунд. перешил биос 329 через EZ Flash. поставил винду рядом с линуксом только ради асусовских приблуд: MyASUS, Armoury Crate, Windows Update. Armoury Crate даже сам скачал утилиту прошивки клавы и запустил её. в её логе: модель GU605MI, `GetASUSDevice fail`, `GetITEDevice` и всё. прошивки для GU605 в этом пакете нет, асус её для этой модели просто не выкладывает.
- побочный квест: установщик винды не видит SSD когда включен Intel VMD а сам установщик лежит на том же диске, и ещё моя дешёвая флешка оказалась паленой (после пары гигов отдаёт мусор). отличный день.
- нашёл репу про восстановление GL703VD, пост на реддите про GU603ZW и утилиту kbfw (ссылки внизу). сдампил свой чип, только чтение. внутри прошивка `FGA00000.GU605 .415`, контроллер ITE8252 и две копии прошивки клавы, A и B.
- дизассемблировал загрузчик (там процессор Andes NDS32, в binutils 2.41 дизассемблер для него ещё есть). загрузчик проверяет 16 битную контрольную сумму копии. копия B была битая, два перевёрнутых бита. копия A при медленном чтении в режиме обновления была норм, но сам чип при загрузке читал её с ошибкой. а пока я копался, в A утекло ещё два бита (0xAC4E было `d5` стало `f5`, 0x11418 было `00` стало `40`).
- записал A обратно из своего дампа, 110 секторов, 45 секунд. на следующем таймауте режима обновления чип поднялся как `0b05:19b6`. два раза перезагрузился, клава живая через 1.2 секунды после включения. первый раз с октября.
- почему флешка течёт точно не знаю. жара, слабый чип, может кола которую я год назад пролил на эту клаву. если повторится, сработает автопочинка.

технические подробности (карта флешки, контрольная сумма, как грузится, протокол): [docs/how-it-works.md](docs/how-it-works.md)

## на каких ноутах работает itefix

**проверено на железе:** ROG Zephyrus G16 **GU605MI** (2024, ITE8252, прошивка .415). остальные GU605M (GU605MV, GU605MY, GU605MZ, GU605MU) скорее всего такие же.

**другие люди уже починили через itefix:** Zephyrus G14 GA402XV ([#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1), винда), G14 GA402XZ ([#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9)), G16 GU603VV ([#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11), винда), M16 GU603ZM ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13), [#20](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/20), винда), Duo 16 GX650PZ ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14), линукс), G14 GA401QM ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16), винда), G14 GA401QC ([#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6), винда, патченый itefix), Flow X16 GV601RW ([#18](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/18), винда).

**должно работать, сам не проверял:** тот же чип ITE8252 и тот же загрузчик. `itefix info` читает все 47 официальных прошивок клавы асуса для них и обе контрольные суммы сходятся, а kbfw этим же протоколом уже вернул G614PP:

ROG Strix G16 / G18 / SCAR: G614FM, G614FP, G614FR, G614JI, G614JJ, G614JU, G614JV, G614JZ, G614PM, G614PP, G614PR, G615JM, G615JMR, G615JPR, G615LM, G615LP, G615LR, G615LW, G634JY, G634JZ, G635LR, G635LW, G635LX, G713PI, G713PU, G713PV, G733PY, G733PZ, G814FM, G814FP, G814JI, G814JU, G814JV, G814JZ, G814PM, G814PP, G815JMR, G815JPR, G815LM, G815LP, G815LR, G815LW, G834JY, G834JZ, G835LR, G835LW, G835LX

официальные прошивки клавы от асуса для всех них лежат в [firmware/asus/](firmware/), без изменений из асусовских пакетов "ROG Keyboard Firmware Update". так что даже если прошивка в чипе совсем мёртвая, `itefix fix` сам скачает нужный файл и запишет обратно, и из линукса тоже, где асусовская утилита не работает. версию берёт ту, у которой загрузчик совпадает с твоим чипом.

**Zephyrus 2021-2023, таблица слотов на 0x3FC00:** прошивки `FGA01200` / `FGA01300` / `FGA01400`, в строках чипа `ITE8259` (GA401Q, GA503, GA402R, GU603Z, GX650P). загрузчик тот же, просто таблица лежит в конце чипа, а app B пустая. нашёл puneethsaiN в [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6). люди уже починили через itefix или руками: G14 GA401QC ([#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6)), M16 GU603ZW ([#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8)), M16 GU603ZM ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13)), Duo 16 GX650PZ ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14)), G14 GA401QM ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16)). чистые GU603ZM .404 и .004, GX650PZ .304 и GA401QM .005 лежат в [firmware/](firmware/). официальные прошивки асуса для GA503 (IC, IE, IH, IM, QC, QE, QM, QR, QS, .009 и .409) лежат в [firmware/asus/](firmware/), вытащены из асусовской утилиты, скинули в [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2).

**не поддерживается:** ROG Flow Z13 GZ302 (2025): itefix не узнаёт разметку и писать отказывается, ничего не сломается. старые GL703VD / GL502VMK: неизвестно.

**ProArt P16 H7606 (2024-25):** таблица на 0x31830, `itefix info` её читает с 0.4.0. в [firmware/](firmware/) есть чистый H7606WP .005. для остальных P16 официальный образ лежит в самой винде ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3)), `fix` в винде сам его там находит и берёт.

## прошивки в репе

в [firmware/](firmware/) лежат официальные прошивки клавы от асуса для 47 моделей Strix и 9 моделей Zephyrus G15 GA503, плюс дампы с живых ноутов: мой GU605 .415, GA402XZ .019 и GU603VV .419 (app B), GU603ZM .404 и .004, Duo 16 GX650PZ .304, G14 GA401QM .005, ProArt P16 H7606WP .005, Flow X16 GV601RW .402, 108 файлов, `itefix fix` выбирает из них сам. файла для твоей модели нет? если бит утёк в пустое место, где у прошивки одни нули (так примерно с третью всех утечек), `fix` убирает его на твоей же прошивке, файл не нужен. бит в самом коде он угадывать не будет: скинь бэкап, такие теперь находятся гораздо быстрее. **если itefix починил тебе клаву, скинь мне свой дамп**: проверь через `itefix info`, запакуй в zip, открой issue по шаблону "share a dump" и прикрепи. следующему с такой же моделью не придётся ждать асус.

## ноуты с тем же 048D:89DB

| модель | откуда | что помогло |
|---|---|---|
| ROG Zephyrus G16 GU605MI | эта репа | перезапись app A из своего дампа |
| ROG Zephyrus M16 GU603ZW | реддит, u/franz13ade | свой загрузчик + прошивка от GZ301 |
| ROG Strix G16 G614PP | fosfuchs/kbfw | официальная прошивка G614PP из линукса |
| ROG Strix G16 G614PR | форум ROG | официальная утилита его не поддерживает |
| ROG Flow Z13 GZ302EA | issue в bazzite | официальный ROG Keyboard Firmware Update tool |
| ROG GL703VD | GitHub + гайд на iFixit | официальная утилита с переименованной прошивкой GL703GE |
| ROG GL502VMK | issue в kbfw | kbfw с дополнительным стиранием |
| ROG Zephyrus G15 GA503QR | [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) | официальная утилита, после записи `Nkey_info` в реестр |
| ROG Zephyrus G14 GA401QC | [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6) | app A из официальной GA503QC .009 (загрузчик тот же) |
| ROG Zephyrus G14 GA402XV | [#1](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/1) | перезаписали один сектор с утёкшим битом, из винды |
| ROG Zephyrus G14 GA402XZ | [#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9) | убрали один утёкший бит в app B, `refresh --slots B` |
| ROG Zephyrus M16 GU603ZW | [#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8) | убрали один утёкший бит в app A |
| ROG Zephyrus M16 GU603ZM | [#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13) | убрали один утёкший бит в app A (0x1918E, нашёлся сравнением с GU603ZW .404), `refresh --slots A` |
| ROG Zephyrus M16 GU603ZM | [#20](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/20) | убрали один утёкший бит в app A на .004 (0x37BD, pop25 не совпадал со своим push25), `itefix clear` с винды |
| ROG Flow X16 GV601RW | [#18](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/18) | убрали один утёкший бит в app A (0x148C7, в убывающей таблице, нашёлся через `itefix-tools leak`), `itefix clear` с винды |
| ROG Zephyrus Duo 16 GX650PZ | [#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14) | убрали один утёкший бит в app A (0x1038D, неправильный адрес в одной инструкции, нашёлся сравнением кода с GU603ZM .404), `refresh --slots A` |
| ROG Zephyrus G14 GA401QM | [#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16) | убрали один утёкший бит в app A (0x16900, одинокий байт в пустом месте), `refresh --slots A` |
| ProArt P16 H7606WI | [#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3) | поправили бит в B, дописали недописанную A из официального CFU пакета |
| ProArt P16 H7606WP | [#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3) | A недописана, B живая и выбрана, всё равно висит. переписали A из официального CFU пакета, холодный старт переживает |
| ROG Zephyrus G16 GU603VV | [#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11) | убрали один утёкший бит в app B (0x272FF, нашёлся без чистого дампа), `refresh --slots B` |
| ROG Strix G17 G713QR | [#4](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/4) | открыто: один утёкший бит в app A, B живая |
| ROG Zephyrus G14 GA402RJ | [#7](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/7) | открыто |
| ROG Strix SCAR 15 G533QS | [#5](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/5) | открыто |

если твоей модели нет, открой issue, добавлю.

## что мне помогло разобраться

- [fosfuchs/kbfw](https://github.com/fosfuchs/kbfw): прошивальщик этих ITE чипов под линукс, протокол отсюда
- [kbfw issue #1](https://github.com/fosfuchs/kbfw/issues/1): GL502VMK, стирание перед записью
- [реддит, r/ZephyrusM16: GU603ZW, клава висела в ITE Upgrade Mode, починили перепрошивкой контроллера](https://www.reddit.com/r/ZephyrusM16/comments/1wkctzb/fixed_asus_rog_zephyrus_m16_gu603zw_internal/)
- [cmckenzie236-dot/GL703VD-keyboard-recovery](https://github.com/cmckenzie236-dot/GL703VD-keyboard-recovery) и [гайд на iFixit](https://www.ifixit.com/Guide/ASUS+ROG+GL703VD+Dead+Keyboard+&+RGB+Firmware+Recovery/229696)
- [ublue-os/bazzite #4939](https://github.com/ublue-os/bazzite/issues/4939): Flow Z13 GZ302EA застрял в загрузчике ITE
- [форум ROG: Strix G16 G614PR, клава умерла после биоса 316](https://rog-forum.asus.com/t5/gaming-notebooks/rog-strix-g16-g614pr-built-in-keyboard-stopped-working-after/td-p/1153955)
- [linux-hardware.org: 048d:89db ITE Upgrade Mode](https://linux-hardware.org/?id=usb:048d-89db)

## поддержать проект

itefix бесплатный. если он вернул тебе клаву и хочешь сказать спасибо: [paypal.me/FarisRustamov](https://paypal.me/FarisRustamov), любая сумма, по желанию.

помогает не меньше: твой дамп (смотри [прошивки в репе](#прошивки-в-репе)) и issue, если что-то не сработало. следующему с таким же ноутом будет проще.

## лицензия

MIT для кода, см. [LICENSE](LICENSE). файлы в firmware/ это прошивка асуса (официальные пакеты и дампы, считанные из чипов самих ноутов), выложены только чтобы люди могли починить своё железо.
