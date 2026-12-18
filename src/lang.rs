//! the texts of the window, in the language of Windows: english, russian, spanish, portuguese, chinese

pub const LANGS: [&str; 5] = ["en", "ru", "es", "pt", "zh"];

pub const KEYS: [&str; 45] = [
    "title",
    "checking_h",
    "stuck_h",
    "stuck_p",
    "unreachable_h",
    "unreachable_p",
    "normal_h",
    "normal_p",
    "none_h",
    "none_p",
    "reading_h",
    "reading_p",
    "confirm_t",
    "confirm_p",
    "confirm_warn",
    "src_repo",
    "src_own",
    "src_fixed",
    "src_local",
    "writing_h",
    "writing_p",
    "done_h",
    "done_p",
    "cancelled_p",
    "noclean_h",
    "noclean_p",
    "failed_h",
    "failed_p",
    "changed_h",
    "changed_p",
    "error_h",
    "error_p",
    "offline_h",
    "offline_p",
    "btn_fix",
    "btn_again",
    "btn_retry",
    "btn_close",
    "btn_write",
    "btn_cancel",
    "btn_copy",
    "btn_issue",
    "details",
    "busy_close",
    "copied",
];

static TEXT: [[&str; 45]; 5] = [
    [
        "itefix {version}",
        "Checking the keyboard controller…",
        "The keyboard controller is stuck in update mode",
        "itefix can repair this. It will read the controller firmware, save a backup copy, find the matching firmware and ask for confirmation before writing anything. Connect the charger before you continue.",
        "The keyboard controller cannot be accessed",
        "The controller is in update mode (ITE Upgrade Mode), but the interface itefix needs is not available. No changes were made. Please report the problem and include the details.",
        "The keyboard controller is working normally",
        "No repair is needed. If the keys still do not respond, the cause is elsewhere, for example the keyboard itself or its internal cable. itefix cannot fix this.",
        "Keyboard controller not found",
        "itefix supports ASUS ROG laptops whose keyboard controller appears as ITE Upgrade Mode (048D:89DB). If Device Manager lists this device, please report the problem.",
        "Reading the keyboard controller…",
        "No changes are being made. A backup copy of the firmware is saved first.",
        "Write keyboard firmware?",
        "The following will be written:",
        "This takes less than a minute. Keep the charger connected, do not close the lid and do not turn off the computer until it is finished.",
        "Copy {slot}: verified firmware for {model} from the itefix repository",
        "Copy {slot}: the intact copy from this controller, written again",
        "Copy {slot}: the firmware from this controller with the damage repaired",
        "Copy {slot}: official ASUS firmware for {model} found on this computer",
        "Writing firmware…",
        "Do not turn off the computer or close the lid.",
        "Firmware written successfully",
        "To finish, shut down the computer completely: hold Shift while you click Shut down, wait 30 seconds, then turn the computer on again. If the keyboard responds, the repair was successful.\n\nKeep the backup copy of the firmware: {backup}",
        "Canceled. No changes were made.",
        "No changes were made",
        "No verified firmware for this laptop is available yet. Click Report a problem: the report opens with the details filled in, and the folder with the backup file packed as a ZIP archive opens next to it. Drag the ZIP archive into the report. A keyboard firmware update from ASUS for this model may also help, see Details.\n{backup}",
        "Some blocks could not be written",
        "No data was lost and update mode is still available. Click Try again. The backup made before writing is saved here: {backup}",
        "Unexpected change detected",
        "Do not turn off the computer. Report the problem immediately and include the details.",
        "An error occurred",
        "The details describe what happened. Please report the problem and include them.",
        "Could not download the firmware",
        "itefix downloads verified firmware from GitHub (raw.githubusercontent.com) and could not connect. No changes were made. Check your internet connection or try another network, then click Try again.",
        "Repair keyboard",
        "Check again",
        "Try again",
        "Close",
        "Write",
        "Cancel",
        "Copy details",
        "Report a problem",
        "Details",
        "The firmware is being written. Please wait until it is finished. If you close itefix now, the controller will be left partially written and the repair will have to be run again.",
        "Copied",
    ],
    [
        "itefix {version}",
        "Проверка контроллера клавиатуры…",
        "Контроллер клавиатуры находится в режиме обновления",
        "itefix может это исправить. Программа прочитает прошивку контроллера, сохранит резервную копию, найдёт подходящую прошивку и запросит подтверждение перед записью. Перед продолжением подключите зарядное устройство.",
        "Нет доступа к контроллеру клавиатуры",
        "Контроллер находится в режиме обновления (ITE Upgrade Mode), но нужный itefix интерфейс недоступен. Изменения не вносились. Сообщите о проблеме и приложите сведения из раздела «Подробности».",
        "Контроллер клавиатуры работает нормально",
        "Исправление не требуется. Если клавиши по-прежнему не реагируют, причина в другом, например в самой клавиатуре или её шлейфе. itefix не может это исправить.",
        "Контроллер клавиатуры не найден",
        "itefix поддерживает ноутбуки ASUS ROG, контроллер клавиатуры которых отображается как ITE Upgrade Mode (048D:89DB). Если это устройство есть в диспетчере устройств, сообщите о проблеме.",
        "Чтение контроллера клавиатуры…",
        "Изменения не вносятся. Сначала сохраняется резервная копия прошивки.",
        "Записать прошивку клавиатуры?",
        "Будет записано:",
        "Это займёт меньше минуты. Не отключайте зарядное устройство, не закрывайте крышку и не выключайте компьютер до завершения.",
        "Копия {slot}: проверенная прошивка для {model} из репозитория itefix",
        "Копия {slot}: исправная копия с этого контроллера, записанная повторно",
        "Копия {slot}: прошивка с этого контроллера, повреждение исправлено",
        "Копия {slot}: официальная прошивка ASUS для {model}, найденная на этом компьютере",
        "Запись прошивки…",
        "Не выключайте компьютер и не закрывайте крышку.",
        "Прошивка успешно записана",
        "Чтобы завершить, полностью выключите компьютер: удерживайте Shift и нажмите «Завершение работы», подождите 30 секунд и включите компьютер снова. Если клавиатура работает, исправление прошло успешно.\n\nСохраните резервную копию прошивки: {backup}",
        "Отменено. Изменения не вносились.",
        "Изменения не вносились",
        "Проверенной прошивки для этого ноутбука пока нет. Нажмите «Сообщить о проблеме»: откроется отчёт с уже заполненными сведениями и папка с резервной копией, упакованной в ZIP-архив. Перетащите ZIP-архив в отчёт. Также может помочь обновление прошивки клавиатуры от ASUS для этой модели, см. «Подробности».\n{backup}",
        "Не удалось записать часть блоков",
        "Данные не потеряны, режим обновления по-прежнему доступен. Нажмите «Повторить». Резервная копия, сделанная до записи: {backup}",
        "Обнаружено непредвиденное изменение",
        "Не выключайте компьютер. Немедленно сообщите о проблеме и приложите сведения из раздела «Подробности».",
        "Произошла ошибка",
        "В разделе «Подробности» описано, что произошло. Сообщите о проблеме и приложите эти сведения.",
        "Не удалось загрузить прошивку",
        "itefix загружает проверенную прошивку с GitHub (raw.githubusercontent.com), но подключиться не удалось. Изменения не вносились. Проверьте подключение к интернету или попробуйте другую сеть, затем нажмите «Повторить».",
        "Исправить клавиатуру",
        "Проверить снова",
        "Повторить",
        "Закрыть",
        "Записать",
        "Отмена",
        "Копировать сведения",
        "Сообщить о проблеме",
        "Подробности",
        "Идёт запись прошивки. Дождитесь завершения. Если закрыть itefix сейчас, контроллер останется записанным частично и исправление придётся запустить снова.",
        "Скопировано",
    ],
    [
        "itefix {version}",
        "Comprobando el controlador del teclado…",
        "El controlador del teclado está bloqueado en modo de actualización",
        "itefix puede solucionarlo. Leerá el firmware del controlador, guardará una copia de seguridad, buscará el firmware correspondiente y pedirá confirmación antes de escribir. Conecte el cargador antes de continuar.",
        "No se puede acceder al controlador del teclado",
        "El controlador está en modo de actualización (ITE Upgrade Mode), pero la interfaz que necesita itefix no está disponible. No se realizó ningún cambio. Informe del problema e incluya los detalles.",
        "El controlador del teclado funciona correctamente",
        "No es necesaria ninguna reparación. Si las teclas siguen sin responder, la causa es otra, por ejemplo el propio teclado o su cable interno. itefix no puede solucionarlo.",
        "No se encontró el controlador del teclado",
        "itefix es compatible con portátiles ASUS ROG cuyo controlador de teclado aparece como ITE Upgrade Mode (048D:89DB). Si el Administrador de dispositivos muestra este dispositivo, informe del problema.",
        "Leyendo el controlador del teclado…",
        "No se está realizando ningún cambio. Primero se guarda una copia de seguridad del firmware.",
        "¿Escribir el firmware del teclado?",
        "Se escribirá lo siguiente:",
        "Tardará menos de un minuto. Mantenga el cargador conectado, no cierre la tapa y no apague el equipo hasta que termine.",
        "Copia {slot}: firmware verificado para {model} del repositorio de itefix",
        "Copia {slot}: la copia intacta de este controlador, escrita de nuevo",
        "Copia {slot}: el firmware de este controlador con el daño reparado",
        "Copia {slot}: firmware oficial de ASUS para {model} encontrado en este equipo",
        "Escribiendo el firmware…",
        "No apague el equipo ni cierre la tapa.",
        "El firmware se escribió correctamente",
        "Para terminar, apague el equipo por completo: mantenga presionada la tecla Shift mientras hace clic en Apagar, espere 30 segundos y vuelva a encenderlo. Si el teclado responde, la reparación se realizó correctamente.\n\nConserve la copia de seguridad del firmware: {backup}",
        "Cancelado. No se realizó ningún cambio.",
        "No se realizó ningún cambio",
        "Todavía no hay firmware verificado para este portátil. Haga clic en Informar de un problema: se abrirá el informe con los detalles ya completados y la carpeta con la copia de seguridad comprimida en un archivo ZIP. Arrastre el archivo ZIP al informe. También puede ayudar una actualización del firmware del teclado de ASUS para este modelo, consulte Detalles.\n{backup}",
        "No se pudieron escribir algunos bloques",
        "No se perdieron datos y el modo de actualización sigue disponible. Haga clic en Reintentar. La copia de seguridad creada antes de escribir está aquí: {backup}",
        "Se detectó un cambio inesperado",
        "No apague el equipo. Informe del problema de inmediato e incluya los detalles.",
        "Se produjo un error",
        "Los detalles describen lo que ocurrió. Informe del problema e inclúyalos.",
        "No se pudo descargar el firmware",
        "itefix descarga el firmware verificado desde GitHub (raw.githubusercontent.com) y no pudo conectarse. No se realizó ningún cambio. Compruebe la conexión a Internet o pruebe con otra red y haga clic en Reintentar.",
        "Reparar teclado",
        "Volver a comprobar",
        "Reintentar",
        "Cerrar",
        "Escribir",
        "Cancelar",
        "Copiar detalles",
        "Informar de un problema",
        "Detalles",
        "Se está escribiendo el firmware. Espere a que termine. Si cierra itefix ahora, el controlador quedará escrito a medias y tendrá que volver a ejecutar la reparación.",
        "Copiado",
    ],
    [
        "itefix {version}",
        "Verificando o controlador do teclado…",
        "O controlador do teclado está preso no modo de atualização",
        "O itefix pode corrigir isso. Ele vai ler o firmware do controlador, salvar uma cópia de segurança, encontrar o firmware correspondente e pedir confirmação antes de gravar. Conecte o carregador antes de continuar.",
        "Não é possível acessar o controlador do teclado",
        "O controlador está no modo de atualização (ITE Upgrade Mode), mas a interface necessária para o itefix não está disponível. Nenhuma alteração foi feita. Relate o problema e inclua os detalhes.",
        "O controlador do teclado está funcionando normalmente",
        "Nenhum reparo é necessário. Se as teclas continuarem sem responder, a causa é outra, por exemplo o próprio teclado ou o cabo interno. O itefix não pode corrigir isso.",
        "Controlador do teclado não encontrado",
        "O itefix é compatível com notebooks ASUS ROG cujo controlador de teclado aparece como ITE Upgrade Mode (048D:89DB). Se o Gerenciador de Dispositivos mostrar esse dispositivo, relate o problema.",
        "Lendo o controlador do teclado…",
        "Nenhuma alteração está sendo feita. Primeiro é salva uma cópia de segurança do firmware.",
        "Gravar o firmware do teclado?",
        "Será gravado:",
        "Isso leva menos de um minuto. Mantenha o carregador conectado, não feche a tampa e não desligue o computador até terminar.",
        "Cópia {slot}: firmware verificado para {model} do repositório do itefix",
        "Cópia {slot}: a cópia intacta deste controlador, gravada novamente",
        "Cópia {slot}: o firmware deste controlador com o dano reparado",
        "Cópia {slot}: firmware oficial da ASUS para {model} encontrado neste computador",
        "Gravando o firmware…",
        "Não desligue o computador nem feche a tampa.",
        "Firmware gravado com sucesso",
        "Para concluir, desligue o computador por completo: mantenha a tecla Shift pressionada enquanto clica em Desligar, aguarde 30 segundos e ligue o computador novamente. Se o teclado responder, o reparo foi bem-sucedido.\n\nGuarde a cópia de segurança do firmware: {backup}",
        "Cancelado. Nenhuma alteração foi feita.",
        "Nenhuma alteração foi feita",
        "Ainda não há firmware verificado para este notebook. Clique em Relatar um problema: o relatório será aberto com os detalhes já preenchidos, junto com a pasta da cópia de segurança compactada em um arquivo ZIP. Arraste o arquivo ZIP para o relatório. Uma atualização do firmware do teclado da ASUS para este modelo também pode ajudar, consulte Detalhes.\n{backup}",
        "Não foi possível gravar alguns blocos",
        "Nenhum dado foi perdido e o modo de atualização continua disponível. Clique em Tentar novamente. A cópia de segurança feita antes da gravação está aqui: {backup}",
        "Alteração inesperada detectada",
        "Não desligue o computador. Relate o problema imediatamente e inclua os detalhes.",
        "Ocorreu um erro",
        "Os detalhes descrevem o que aconteceu. Relate o problema e inclua-os.",
        "Não foi possível baixar o firmware",
        "O itefix baixa o firmware verificado do GitHub (raw.githubusercontent.com) e não conseguiu se conectar. Nenhuma alteração foi feita. Verifique a conexão com a internet ou tente outra rede e clique em Tentar novamente.",
        "Reparar teclado",
        "Verificar novamente",
        "Tentar novamente",
        "Fechar",
        "Gravar",
        "Cancelar",
        "Copiar detalhes",
        "Relatar um problema",
        "Detalhes",
        "O firmware está sendo gravado. Aguarde até terminar. Se você fechar o itefix agora, o controlador ficará gravado pela metade e o reparo precisará ser executado novamente.",
        "Copiado",
    ],
    [
        "itefix {version}",
        "正在检查键盘控制器…",
        "键盘控制器处于升级模式",
        "itefix 可以修复此问题。程序将读取控制器固件、保存备份、查找匹配的固件，并在写入前请求确认。继续之前，请连接充电器。",
        "无法访问键盘控制器",
        "控制器处于升级模式（ITE Upgrade Mode），但 itefix 所需的接口不可用。未进行任何更改。请报告此问题并附上详细信息。",
        "键盘控制器工作正常",
        "无需修复。如果按键仍无反应，原因可能在其他地方，例如键盘本身或内部排线。itefix 无法修复此类问题。",
        "未找到键盘控制器",
        "itefix 支持键盘控制器显示为 ITE Upgrade Mode (048D:89DB) 的华硕 ROG 笔记本电脑。如果设备管理器中有此设备，请报告此问题。",
        "正在读取键盘控制器…",
        "当前不会进行任何更改。程序会先保存固件备份。",
        "写入键盘固件？",
        "将写入以下内容：",
        "此过程不到一分钟。完成之前，请保持充电器连接，不要合上屏幕，也不要关闭计算机。",
        "副本 {slot}：来自 itefix 仓库、经过验证的 {model} 固件",
        "副本 {slot}：此控制器上完好的副本，重新写入",
        "副本 {slot}：此控制器上的固件，损坏之处已修复",
        "副本 {slot}：在此计算机上找到的 {model} 官方 ASUS 固件",
        "正在写入固件…",
        "请勿关闭计算机或合上屏幕。",
        "固件写入成功",
        "最后一步，请完全关闭计算机：按住 Shift 键的同时点击“关机”，等待 30 秒后重新开机。如果键盘可以使用，说明修复成功。\n\n请妥善保存固件备份：{backup}",
        "已取消。未进行任何更改。",
        "未进行任何更改",
        "暂时没有适用于此笔记本电脑的已验证固件。请点击“报告问题”：将打开已填好详细信息的报告，以及包含 ZIP 格式备份文件的文件夹。请将 ZIP 文件拖到报告中。ASUS 提供的此型号键盘固件更新也可能有帮助，请参阅“详细信息”。\n{backup}",
        "部分数据块未能写入",
        "没有丢失任何数据，升级模式仍然可用。请点击“重试”。写入前创建的备份位于：{backup}",
        "检测到意外更改",
        "请勿关闭计算机。请立即报告此问题并附上详细信息。",
        "发生错误",
        "详细信息中说明了发生的情况。请报告此问题并附上这些信息。",
        "无法下载固件",
        "itefix 需要从 GitHub（raw.githubusercontent.com）下载已验证的固件，但无法连接。未进行任何更改。请检查网络连接或尝试其他网络，然后点击“重试”。",
        "修复键盘",
        "重新检查",
        "重试",
        "关闭",
        "写入",
        "取消",
        "复制详细信息",
        "报告问题",
        "详细信息",
        "正在写入固件。请等待完成。如果现在关闭 itefix，控制器将只写入一部分，需要重新运行修复。",
        "已复制",
    ],
];

/// a text of the window. panics on a key that doesn't exist (a typo is a bug, the tests read every key)
pub fn t(lang: usize, key: &str) -> &'static str {
    let k = KEYS.iter().position(|x| *x == key).unwrap_or_else(|| panic!("no text {key}"));
    TEXT[lang][k]
}

/// {name} replaced by value
pub fn fill(text: &str, vars: &[(&str, &str)]) -> String {
    let mut s = text.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub fn index(code: &str) -> Option<usize> {
    LANGS.iter().position(|l| *l == code)
}

/// ITEFIX_LANG, else the Windows display language, else LANG. anything not translated is English
pub fn detect_lang() -> usize {
    let mut code = std::env::var("ITEFIX_LANG").unwrap_or_default();
    #[cfg(windows)]
    if code.is_empty() {
        let prim = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF;
        code = match prim {
            0x09 => "en",
            0x19 => "ru",
            0x0A => "es",
            0x16 => "pt",
            0x04 => "zh",
            _ => "en",
        }
        .to_string();
    }
    if code.is_empty() {
        code = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "en".into());
    }
    let c: String = code.to_lowercase().chars().take(2).collect();
    index(&c).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_text() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s.split('{').skip(1).filter_map(|x| x.split('}').next()).map(String::from).collect();
            v.sort();
            v
        };
        for l in 0..LANGS.len() {
            for k in KEYS {
                let s = t(l, k);
                assert!(!s.is_empty(), "{} {k}", LANGS[l]);
                assert_eq!(holes(s), holes(t(0, k)), "{} {k}", LANGS[l]);
                assert!(!s.contains('\u{2014}'), "{} {k}", LANGS[l]);
            }
        }
    }
}
