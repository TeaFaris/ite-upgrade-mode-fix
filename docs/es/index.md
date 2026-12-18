---
title: El teclado de mi portátil ASUS ROG no funciona, ni en la BIOS. ITE Upgrade Mode (048D:89DB), solución
tagline: el teclado integrado murió, el touchpad funciona. por qué pasa y un programa gratis que lo arregla
description: El teclado integrado de un portátil ASUS ROG (Zephyrus, Strix, ProArt) no funciona en ningún lado, ni en la BIOS, o solo vuelve después de 10 minutos. En el Administrador de dispositivos aparece ITE Upgrade Mode, VID_048D&PID_89DB. Solución gratis para Windows y Linux.
lang: es
home: true
---

## ¿es tu caso?

- el teclado integrado no funciona en ningún lado: Windows, BIOS, menú de arranque. no unas teclas, todo
- el touchpad y el botón de encendido funcionan
- la luz del teclado tampoco
- a veces vuelve solo unos **10 minutos** después de encender, y funciona hasta el siguiente encendido
- en el Administrador de dispositivos hay un dispositivo `HID\VID_048D&PID_89DB` o "ITE Upgrade Mode"
- la herramienta "ROG Keyboard Firmware Update" de ASUS dice `GetASUSDevice fail`
- drivers, actualizar la BIOS, reinstalar Windows, MyASUS, Armoury Crate: nada ayuda

si es tu caso, el teclado en sí probablemente está bien. el chip que lo controla perdió unos bits de su firmware y se queda en modo de actualización, esperando una actualización que nunca llega. cada 10 minutos se rinde, se reinicia y lo intenta otra vez, por eso a veces vuelve.

## arreglarlo en Windows

**1.** conecta el cargador. descarga **[itefix.exe](https://github.com/TeaFaris/ite-upgrade-mode-fix/releases/latest/download/itefix.exe)** y ábrelo. no hace falta un teclado USB, el touchpad alcanza.

**2.** Windows seguramente dirá "Windows protegió su PC", porque el programa no está firmado (un certificado cuesta dinero cada año). haz clic en **Más información** y luego en **Ejecutar de todas formas**.

![Windows protegió su PC: Más información, luego Ejecutar de todas formas](../assets/smartscreen.svg)

**3.** la ventana revisa el chip del teclado sola. si dice que el chip está atascado en modo de actualización, haz clic en **Reparar teclado**. lee el chip, guarda una copia en tu carpeta de usuario (`itefix-backup-....bin`, no la borres) y busca el firmware correcto.

![itefix: El controlador del teclado está bloqueado, Reparar teclado](../assets/window-es-1-stuck.png)

**4.** antes de escribir pregunta. haz clic en **Escribir**. tarda menos de un minuto. no cierres la tapa, no lo apagues.

![itefix pregunta antes de escribir: Escribir o Cancelar](../assets/window-es-2-ask.png)

**5.** cuando diga "El firmware se escribió correctamente": mantén **Shift** y haz clic en **Apagar** (el apagado normal de Windows no apaga del todo), espera 30 segundos y enciende.

![itefix: El firmware se escribió correctamente](../assets/window-es-3-done.png)

si algo sale mal, haz clic en **Informar de un problema**: se abre el issue con todo ya rellenado y la carpeta con la copia de seguridad, ya comprimida en zip. arrastra el zip al issue y envíalo.

**¿el exe no arranca?** hazlo con PowerShell: clic derecho en Inicio, Terminal, pega esto, Enter:

```
irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
```

cierra la ventana, abre la Terminal otra vez y escribe `itefix fix`.

si no funciona, [abre un issue](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues) (en inglés o español, da igual) y adjunta el archivo de copia en un zip. [lista de modelos](../models/) · [la historia completa, en inglés](https://github.com/TeaFaris/ite-upgrade-mode-fix#readme)

---

mis idiomas son el ruso y el inglés, esta página y la ventana del programa están traducidas. si algo suena raro, avísame en issues.
