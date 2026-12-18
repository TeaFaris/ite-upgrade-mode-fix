---
title: 华硕 ROG 笔记本键盘失灵，连 BIOS 里都不能用？ITE Upgrade Mode (048D:89DB) 修复
tagline: 内置键盘坏了，触控板正常。原因和一个免费的修复程序
description: 华硕 ROG 笔记本（幻、枪神、魔霸、ProArt）内置键盘完全失灵，连 BIOS 里都不能用，或者开机 10 分钟后才恢复。设备管理器里出现 ITE Upgrade Mode、VID_048D&PID_89DB。Windows 和 Linux 免费修复。
lang: zh
home: true
---

## 是不是你的情况？

- 内置键盘在哪里都不能用：Windows、BIOS、启动菜单。不是几个键，是全部
- 触控板和电源键正常
- 键盘背光也不亮
- 有时开机大约 **10 分钟** 后自己恢复，一直到下次开机
- 设备管理器里有 `HID\VID_048D&PID_89DB` 或 "ITE Upgrade Mode"
- 华硕的 "ROG Keyboard Firmware Update" 工具提示 `GetASUSDevice fail`
- 驱动、更新 BIOS、重装 Windows、MyASUS、Armoury Crate：都没用

如果是这样，键盘本身多半是好的。控制键盘的小芯片丢了几位固件数据，停在升级模式里，等一个永远不会来的升级。每 10 分钟它放弃、重启、再试一次，所以键盘有时会自己恢复。

## 在 Windows 上修复

**1.** 插上充电器。下载 **[itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe)** 并打开。不需要 USB 键盘，用触控板就够了。

**2.** Windows 很可能提示 "Windows 已保护你的电脑"，因为程序没有签名（证书每年都要花钱）。点 **更多信息**，再点 **仍要运行**。

![Windows 已保护你的电脑：更多信息，然后仍要运行](../assets/smartscreen.svg)

**3.** 窗口会自己检查键盘芯片。如果显示芯片卡在升级模式里，点 **修复键盘**。程序会读取芯片，把备份存到你的用户文件夹（`itefix-backup-....bin`，别删），然后找到对应的固件。

![itefix：键盘控制器处于升级模式，修复键盘](../assets/window-zh-1-stuck.png)

**4.** 写入之前它会先问你。点 **写入**。不到一分钟。别合上盖子，别关机。

![itefix 写入前会先问你：写入或取消](../assets/window-zh-2-ask.png)

**5.** 显示"固件写入成功"以后：按住 **Shift** 点 **关机**（Windows 普通关机并不是真正断电），等 30 秒再开机。

![itefix：固件写入成功](../assets/window-zh-3-done.png)

如果出了问题，点 **报告问题**：会打开已经填好内容的 issue，以及备份文件所在的文件夹，备份已经打包成 zip。把 zip 拖进 issue 再提交。

**exe 打不开？** 用 PowerShell：右键开始按钮，终端，粘贴这一行，回车：

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
```

关掉窗口，重新打开终端，输入 `itefix fix`。

不行的话，[开一个 issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues)（英文或中文都行），把备份文件打成 zip 附上。[机型列表](../models/) · [完整经过（英文）](https://github.com/TeaFaris/ite-upgrade-mode-fix#readme)

---

我会的语言是俄语和英语，这一页和程序窗口都是翻译的。如果有读起来别扭的地方，请在 issues 里告诉我。
