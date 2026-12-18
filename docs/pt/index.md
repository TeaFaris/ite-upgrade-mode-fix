---
title: Teclado do notebook ASUS ROG não funciona, nem na BIOS? ITE Upgrade Mode (048D:89DB), como resolver
tagline: o teclado integrado morreu, o touchpad funciona. por que acontece e um programa grátis que conserta
description: O teclado integrado de um notebook ASUS ROG (Zephyrus, Strix, ProArt) não funciona em lugar nenhum, nem na BIOS, ou só volta depois de 10 minutos. No Gerenciador de Dispositivos aparece ITE Upgrade Mode, VID_048D&PID_89DB. Solução grátis para Windows e Linux.
lang: pt
home: true
---

## é o seu caso?

- o teclado integrado não funciona em lugar nenhum: Windows, BIOS, menu de boot. não algumas teclas, todas
- o touchpad e o botão de ligar funcionam
- a luz do teclado também não acende
- às vezes ele volta sozinho uns **10 minutos** depois de ligar, e funciona até a próxima vez que liga
- no Gerenciador de Dispositivos tem um dispositivo `HID\VID_048D&PID_89DB` ou "ITE Upgrade Mode"
- a ferramenta "ROG Keyboard Firmware Update" da ASUS diz `GetASUSDevice fail`
- drivers, atualizar a BIOS, reinstalar o Windows, MyASUS, Armoury Crate: nada resolve

se é você, o teclado em si provavelmente está bom. o chip que controla ele perdeu alguns bits do firmware e fica no modo de atualização, esperando uma atualização que nunca vem. a cada 10 minutos ele desiste, reinicia e tenta de novo, por isso às vezes volta.

## consertar no Windows

**1.** ligue o carregador. baixe o **[itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe)** e abra. não precisa de teclado USB, o touchpad basta.

**2.** o Windows provavelmente vai dizer "O Windows protegeu o computador", porque o programa não é assinado (o certificado custa dinheiro todo ano). clique em **Mais informações** e depois em **Executar assim mesmo**.

![O Windows protegeu o computador: Mais informações, depois Executar assim mesmo](../assets/smartscreen.svg)

**3.** a janela verifica o chip do teclado sozinha. se disser que o chip está travado no modo de atualização, clique em **Reparar teclado**. ele lê o chip, salva uma cópia na sua pasta de usuário (`itefix-backup-....bin`, não apague) e acha o firmware certo.

![itefix: O controlador do teclado está preso, Reparar teclado](../assets/window-pt-1-stuck.png)

**4.** antes de gravar ele pergunta. clique em **Gravar**. leva menos de um minuto. não feche a tampa, não desligue.

![itefix pergunta antes de gravar: Gravar ou Cancelar](../assets/window-pt-2-ask.png)

**5.** quando aparecer "Firmware gravado com sucesso": segure **Shift** e clique em **Desligar** (o desligar normal do Windows não desliga de verdade), espere 30 segundos e ligue.

![itefix: Firmware gravado com sucesso](../assets/window-pt-3-done.png)

se algo der errado, clique em **Relatar um problema**: abre o issue com tudo já preenchido e a pasta com o backup, já compactado em zip. arraste o zip para o issue e envie.

**o exe não abre?** faça pelo PowerShell: clique direito no Iniciar, Terminal, cole isto, Enter:

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
```

feche a janela, abra o Terminal de novo e digite `itefix fix`.

se não funcionar, [abra um issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues) (em inglês ou português, tanto faz) e anexe o arquivo de backup num zip. [lista de modelos](../models/) · [a história completa, em inglês](https://github.com/TeaFaris/ite-upgrade-mode-fix#readme)

---

meus idiomas são russo e inglês, esta página e a janela do programa são traduzidas. se algo soar estranho, me avise nos issues.
