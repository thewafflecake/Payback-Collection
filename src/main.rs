#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{Context, Result, bail};
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use zip::ZipArchive;
mod emulator;
#[cfg(windows)]
mod emulator_window;
use emulator::{GameEmulator, Profile};

const PACKAGE_NAME: &str = "net.apex_designs.payback2";
const ACCENT: Color32 = Color32::from_rgb(231, 43, 43);
const PANEL: Color32 = Color32::from_rgb(29, 34, 44);
const MUTED: Color32 = Color32::from_rgb(156, 158, 164);
const APKPURE_PAGE: &str =
    "https://apkpure.net/payback-2-the-battle-sandbox-app/net.apex_designs.payback2/versions";
const APKMIRROR_PAGE: &str =
    "https://www.apkmirror.com/apk/apex-designs-entertainment-ltd/payback-2-the-battle-sandbox/";
const SOURCE_VERSIONS: &[&str] = &[
    "2.106.18", "2.106.17", "2.106.16", "2.106.15", "2.106.14", "2.106.13", "2.106.12", "2.106.11",
    "2.106.10",
];

fn apkpure_download(version: &str) -> Option<(&'static str, &'static str)> {
    match version {
        "2.106.18" => Some((
            "https://d.apkpure.net/b/XAPK/net.apex_designs.payback2?version=latest",
            "2fedd0ae49ed63377374c4766ef5883ac06955cf615fb8ff02905c034adc1d20",
        )),
        "2.106.17" => Some((
            "https://d.apkpure.net/b/XAPK/net.apex_designs.payback2?nc=arm64-v8a&sv=32&versionCode=183",
            "37c67e4fa6f38bcbd2d335e7924e24837454fafa13c840da0ca0e0ac6333c87d",
        )),
        _ => None,
    }
}

fn release_page(mirror: bool, version: &str) -> String {
    if mirror {
        format!(
            "{APKMIRROR_PAGE}payback-2-the-battle-sandbox-{}-release/",
            version.replace('.', "-")
        )
    } else if version == "2.106.18" {
        format!("{}/download", APKPURE_PAGE.trim_end_matches("/versions"))
    } else {
        format!(
            "{}/download/{version}",
            APKPURE_PAGE.trim_end_matches("/versions")
        )
    }
}

const MGBA_INSTALLER_URL: &str =
    "https://github.com/mgba-emu/mgba/releases/download/0.10.5/mGBA-0.10.5-win64-installer.exe";
const MGBA_INSTALLER_SHA256: &str =
    "edd0454b8fe69f20dc2f0b47f2cfc32a14e3848550762ffbb3d782e649669c6b";

fn default_package_format() -> String {
    "xapk".into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Game {
    Payback,
    Payback2,
    Payback3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Language {
    English,
    Spanish,
    #[default]
    Russian,
    Ukrainian,
    French,
    German,
    Portuguese,
    Polish,
    Italian,
    Turkish,
    Japanese,
    Chinese,
}

impl Language {
    const ALL: [Self; 12] = [
        Self::English,
        Self::Spanish,
        Self::Russian,
        Self::Ukrainian,
        Self::French,
        Self::German,
        Self::Portuguese,
        Self::Polish,
        Self::Italian,
        Self::Turkish,
        Self::Japanese,
        Self::Chinese,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Español",
            Self::Russian => "Русский",
            Self::Ukrainian => "Українська",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Portuguese => "Português",
            Self::Polish => "Polski",
            Self::Italian => "Italiano",
            Self::Turkish => "Türkçe",
            Self::Japanese => "日本語",
            Self::Chinese => "简体中文",
        }
    }
}

fn tr(language: Language, key: &str) -> &'static str {
    let i = Language::ALL
        .iter()
        .position(|v| *v == language)
        .unwrap_or(2);
    let values: &[&str] = match key {
        "screen" => &[
            "Controls & display",
            "Controles y pantalla",
            "Управление и экран",
            "Керування й екран",
            "Commandes et écran",
            "Steuerung & Anzeige",
            "Controles e tela",
            "Sterowanie i ekran",
            "Comandi e schermo",
            "Kontroller ve ekran",
            "操作と画面",
            "操作与显示",
        ],
        "resolution" => &[
            "Game window size",
            "Tamaño de ventana",
            "Размер окна игры",
            "Розмір вікна гри",
            "Taille de la fenêtre",
            "Spielfenstergröße",
            "Tamanho da janela",
            "Rozmiar okna gry",
            "Dimensioni finestra",
            "Pencere boyutu",
            "ゲーム画面サイズ",
            "游戏窗口大小",
        ],
        "fullscreen" => &[
            "Start in fullscreen",
            "Iniciar en pantalla completa",
            "Запускать на весь экран",
            "Запускати на весь екран",
            "Démarrer en plein écran",
            "Im Vollbild starten",
            "Iniciar em tela cheia",
            "Uruchom na pełnym ekranie",
            "Avvia a schermo intero",
            "Tam ekranda başlat",
            "全画面で起動",
            "全屏启动",
        ],
        "settings" => &[
            "Settings",
            "Ajustes",
            "Настройки",
            "Налаштування",
            "Paramètres",
            "Einstellungen",
            "Configurações",
            "Ustawienia",
            "Impostazioni",
            "Ayarlar",
            "設定",
            "设置",
        ],
        "settings_subtitle" => &[
            "Controls, platforms and game versions in one place",
            "Controles, plataformas y versiones en un solo lugar",
            "Управление, платформы и версии игр в одном месте",
            "Керування, платформи та версії ігор в одному місці",
            "Commandes, plateformes et versions au même endroit",
            "Steuerung, Plattformen und Versionen an einem Ort",
            "Controles, plataformas e versões em um só lugar",
            "Sterowanie, platformy i wersje w jednym miejscu",
            "Comandi, piattaforme e versioni in un unico posto",
            "Kontroller, platformlar ve sürümler tek yerde",
            "操作、平台和游戏版本，一处管理",
            "控制、平台和游戏版本，一处管理",
        ],
        "back_games" => &[
            "Back to games",
            "Volver a juegos",
            "К играм",
            "До ігор",
            "Retour aux jeux",
            "Zurück zu Spielen",
            "Voltar aos jogos",
            "Wróć do gier",
            "Torna ai giochi",
            "Oyunlara dön",
            "ゲームに戻る",
            "返回游戏",
        ],
        "controls_tab" => &[
            "Controls",
            "Controles",
            "Управление",
            "Керування",
            "Commandes",
            "Steuerung",
            "Controles",
            "Sterowanie",
            "Comandi",
            "Kontroller",
            "操作",
            "控制",
        ],
        "platforms_tab" => &[
            "Platforms",
            "Plataformas",
            "Платформы",
            "Платформи",
            "Plateformes",
            "Plattformen",
            "Plataformas",
            "Platformy",
            "Piattaforme",
            "Platformlar",
            "プラットフォーム",
            "平台",
        ],
        "updates_tab" => &[
            "Versions & downloads",
            "Versiones y descargas",
            "Версии и загрузки",
            "Версії та завантаження",
            "Versions et téléchargements",
            "Versionen & Downloads",
            "Versões e downloads",
            "Wersje i pobieranie",
            "Versioni e download",
            "Sürümler ve indirmeler",
            "バージョンとダウンロード",
            "版本与下载",
        ],
        "control_title" => &[
            "Payback 2 controls",
            "Controles de Payback 2",
            "Раскладка Payback 2",
            "Розкладка Payback 2",
            "Commandes de Payback 2",
            "Payback-2-Steuerung",
            "Controles do Payback 2",
            "Sterowanie Payback 2",
            "Comandi di Payback 2",
            "Payback 2 kontrolleri",
            "Payback 2 の操作",
            "Payback 2 控制",
        ],
        "control_note" => &[
            "The profile is saved here. Keyboard-to-touch mapping will be enabled after the Android layout is verified.",
            "El perfil se guarda aquí. La conversión de teclado a toque se activará tras verificar la disposición de Android.",
            "Профиль сохраняется здесь. Перевод клавиш в касания Android появится после проверки расположения кнопок.",
            "Профіль зберігається тут. Перетворення клавіш на дотики Android з’явиться після перевірки розташування кнопок.",
            "Le profil est enregistré ici. La conversion clavier-tactile sera activée après vérification de l’interface Android.",
            "Das Profil wird hier gespeichert. Tastatur-zu-Touch wird nach Prüfung der Android-Anordnung aktiviert.",
            "O perfil é salvo aqui. O mapeamento teclado-toque será ativado após verificar os controles no Android.",
            "Profil jest zapisywany tutaj. Mapowanie klawiatury na dotyk włączymy po sprawdzeniu układu Androida.",
            "Il profilo viene salvato qui. La mappatura tastiera-tocco sarà attivata dopo aver verificato i comandi Android.",
            "Profil burada kaydedilir. Klavyeden dokunmaya eşleme Android düzeni doğrulandıktan sonra etkinleştirilecek.",
            "設定はここに保存されます。Android の配置確認後、キーからタッチへの変換を有効にします。",
            "配置保存在此处。确认 Android 控件布局后启用键盘触控映射。",
        ],
        "action" => &[
            "ACTION",
            "ACCIÓN",
            "ДЕЙСТВИЕ",
            "ДІЯ",
            "ACTION",
            "AKTION",
            "AÇÃO",
            "AKCJA",
            "AZIONE",
            "EYLEM",
            "操作",
            "操作",
        ],
        "key_button" => &[
            "KEY / BUTTON",
            "TECLA / BOTÓN",
            "КЛАВИША / КНОПКА",
            "КЛАВІША / КНОПКА",
            "TOUCHE / BOUTON",
            "TASTE / TASTE",
            "TECLA / BOTÃO",
            "KLAWISZ / PRZYCISK",
            "TASTO / PULSANTE",
            "TUŞ / DÜĞME",
            "キー / ボタン",
            "按键 / 按钮",
        ],
        "mouse_sensitivity" => &[
            "Mouse sensitivity",
            "Sensibilidad del ratón",
            "Чувствительность мыши",
            "Чутливість миші",
            "Sensibilité de la souris",
            "Mausempfindlichkeit",
            "Sensibilidade do mouse",
            "Czułość myszy",
            "Sensibilità del mouse",
            "Fare hassasiyeti",
            "マウス感度",
            "鼠标灵敏度",
        ],
        "invert_y" => &[
            "Invert vertical axis",
            "Invertir eje vertical",
            "Инвертировать вертикальную ось",
            "Інвертувати вертикальну вісь",
            "Inverser l’axe vertical",
            "Vertikale Achse umkehren",
            "Inverter eixo vertical",
            "Odwróć oś pionową",
            "Inverti asse verticale",
            "Dikey ekseni ters çevir",
            "垂直軸を反転",
            "反转垂直轴",
        ],
        "paths_title" => &[
            "Launch setup",
            "Configuración de inicio",
            "Пути запуска",
            "Шляхи запуску",
            "Configuration de lancement",
            "Startkonfiguration",
            "Configuração de execução",
            "Konfiguracja uruchamiania",
            "Configurazione avvio",
            "Başlatma ayarları",
            "起動設定",
            "启动设置",
        ],
        "paths_note" => &[
            "Uses installed emulators. Firmware, operating systems and game files must be supplied by you.",
            "Usa emuladores instalados. Debes aportar el firmware, los sistemas y los archivos del juego.",
            "Используются установленные эмуляторы. Файлы прошивки, системы и игры нужно добавить самостоятельно.",
            "Використовуються встановлені емулятори. Файли прошивки, систем і гри потрібно додати самостійно.",
            "Utilise les émulateurs installés. Vous devez fournir firmware, systèmes et jeux.",
            "Verwendet installierte Emulatoren. Firmware, Systeme und Spiele musst du selbst bereitstellen.",
            "Usa emuladores instalados. Firmware, sistemas e jogos devem ser fornecidos por você.",
            "Używa zainstalowanych emulatorów. Firmware, systemy i gry musisz dostarczyć samodzielnie.",
            "Usa emulatori installati. Firmware, sistemi e giochi devono essere forniti da te.",
            "Yüklü emülatörleri kullanır. Firmware, sistemler ve oyun dosyalarını sen sağlamalısın.",
            "インストール済みエミュレーターを使用します。ファームウェア、OS、ゲームはご自身で用意してください。",
            "使用已安装的模拟器。固件、操作系统和游戏文件需自行提供。",
        ],
        "android" => &[
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
            "ANDROID · PAYBACK 2",
        ],
        "device" => &[
            "Device (AVD)",
            "Dispositivo (AVD)",
            "Устройство (AVD)",
            "Пристрій (AVD)",
            "Appareil (AVD)",
            "Gerät (AVD)",
            "Dispositivo (AVD)",
            "Urządzenie (AVD)",
            "Dispositivo (AVD)",
            "Cihaz (AVD)",
            "デバイス (AVD)",
            "设备 (AVD)",
        ],
        "refresh" => &[
            "Refresh list",
            "Actualizar lista",
            "Обновить список",
            "Оновити список",
            "Actualiser la liste",
            "Liste aktualisieren",
            "Atualizar lista",
            "Odśwież listę",
            "Aggiorna elenco",
            "Listeyi yenile",
            "一覧を更新",
            "刷新列表",
        ],
        "prepare_android" => &[
            "Prepare Android now",
            "Preparar Android ahora",
            "Подготовить Android заранее",
            "Підготувати Android заздалегідь",
            "Préparer Android",
            "Android vorbereiten",
            "Preparar Android",
            "Przygotuj Androida",
            "Prepara Android",
            "Android'ı hazırla",
            "Android を準備",
            "准备 Android",
        ],
        "emulator" => &[
            "Emulator",
            "Emulador",
            "Эмулятор",
            "Емулятор",
            "Émulateur",
            "Emulator",
            "Emulador",
            "Emulator",
            "Emulatore",
            "Emülatör",
            "エミュレーター",
            "模拟器",
        ],
        "choose" => &[
            "Browse",
            "Elegir",
            "Выбрать",
            "Вибрати",
            "Parcourir",
            "Durchsuchen",
            "Procurar",
            "Wybierz",
            "Sfoglia",
            "Göz at",
            "参照",
            "浏览",
        ],
        "game_file" => &[
            "Game file",
            "Archivo del juego",
            "Файл игры",
            "Файл гри",
            "Fichier du jeu",
            "Spieldatei",
            "Arquivo do jogo",
            "Plik gry",
            "File di gioco",
            "Oyun dosyası",
            "ゲームファイル",
            "游戏文件",
        ],
        "arguments" => &[
            "Arguments",
            "Argumentos",
            "Аргументы",
            "Аргументи",
            "Arguments",
            "Argumente",
            "Argumentos",
            "Argumenty",
            "Argomenti",
            "Bağımsız değişkenler",
            "引数",
            "参数",
        ],
        "amiga_profile" => &[
            "WinUAE profile: Amiga 1200 / PPC (WarpOS)",
            "Perfil WinUAE: Amiga 1200 / PPC (WarpOS)",
            "Профиль WinUAE: Amiga 1200 / PPC (WarpOS)",
            "Профіль WinUAE: Amiga 1200 / PPC (WarpOS)",
            "Profil WinUAE : Amiga 1200 / PPC (WarpOS)",
            "WinUAE-Profil: Amiga 1200 / PPC (WarpOS)",
            "Perfil WinUAE: Amiga 1200 / PPC (WarpOS)",
            "Profil WinUAE: Amiga 1200 / PPC (WarpOS)",
            "Profilo WinUAE: Amiga 1200 / PPC (WarpOS)",
            "WinUAE profili: Amiga 1200 / PPC (WarpOS)",
            "WinUAE プロファイル: Amiga 1200 / PPC (WarpOS)",
            "WinUAE 配置：Amiga 1200 / PPC (WarpOS)",
        ],
        "mac_profile" => &[
            "SheepShaver profile: classic PowerPC Mac OS",
            "Perfil SheepShaver: Mac OS clásico para PowerPC",
            "Профиль SheepShaver: классическая Mac OS для PowerPC",
            "Профіль SheepShaver: класична Mac OS для PowerPC",
            "Profil SheepShaver : Mac OS classique PowerPC",
            "SheepShaver-Profil: klassisches PowerPC-Mac OS",
            "Perfil SheepShaver: Mac OS clássico PowerPC",
            "Profil SheepShaver: klasyczny Mac OS PowerPC",
            "Profilo SheepShaver: Mac OS classico PowerPC",
            "SheepShaver profili: klasik PowerPC Mac OS",
            "SheepShaver プロファイル: クラシック PowerPC Mac OS",
            "SheepShaver 配置：经典 PowerPC Mac OS",
        ],
        "amiga_note" => &[
            "WinUAE supports A1200 and PPC boards. You still need a licensed Kickstart/AmigaOS setup and a game copy; no verified one-click profile can be made without those files.",
            "WinUAE admite A1200 y placas PPC. Aún necesitas Kickstart/AmigaOS con licencia y una copia del juego; sin esos archivos no se puede preparar un perfil automático verificado.",
            "WinUAE поддерживает A1200 и платы PPC. Нужны свои Kickstart/AmigaOS и файлы игры; без них нельзя честно обещать готовый профиль одним нажатием.",
            "WinUAE підтримує A1200 і плати PPC. Потрібні власні Kickstart/AmigaOS та файли гри; без них не можна гарантувати готовий профіль в один клік.",
            "WinUAE prend en charge A1200 et PPC. Il faut votre Kickstart/AmigaOS et le jeu; sans ces fichiers, aucun profil automatique vérifié n’est possible.",
            "WinUAE unterstützt A1200 und PPC-Karten. Du brauchst eigenes Kickstart/AmigaOS und das Spiel; ohne diese Dateien ist kein geprüftes Ein-Klick-Profil möglich.",
            "WinUAE aceita A1200 e placas PPC. Você precisa do seu Kickstart/AmigaOS e do jogo; sem esses arquivos não há perfil automático verificado.",
            "WinUAE obsługuje A1200 i karty PPC. Potrzebujesz własnego Kickstart/AmigaOS i gry; bez tych plików nie da się przygotować sprawdzonego profilu jednym kliknięciem.",
            "WinUAE supporta A1200 e schede PPC. Servono Kickstart/AmigaOS e gioco propri; senza questi file non è possibile un profilo automatico verificato.",
            "WinUAE A1200 ve PPC kartlarını destekler. Kendi Kickstart/AmigaOS ve oyun dosyaların gerekir; bunlar olmadan doğrulanmış tek tık profili hazırlanamaz.",
            "WinUAE は A1200 と PPC ボードに対応します。正規の Kickstart/AmigaOS とゲームが必要で、これらなしでは検証済みワンクリック設定はできません。",
            "WinUAE 支持 A1200 和 PPC 扩展卡。仍需自备合法 Kickstart/AmigaOS 和游戏文件；缺少这些文件无法提供已验证的一键配置。",
        ],
        "mac_note" => &[
            "SheepShaver runs Mac OS 7.5.2–9.0.4, not Mac OS X. Payback's Mac release needs a classic Mac OS/PowerPC setup; provide your own ROM, system image and game.",
            "SheepShaver ejecuta Mac OS 7.5.2–9.0.4, no Mac OS X. Payback requiere un entorno clásico Mac OS/PowerPC; aporta tu ROM, sistema y juego.",
            "SheepShaver запускает Mac OS 7.5.2–9.0.4, но не Mac OS X. Для Payback нужны свои ROM, образ классической Mac OS и файлы игры.",
            "SheepShaver запускає Mac OS 7.5.2–9.0.4, але не Mac OS X. Для Payback потрібні власні ROM, образ класичної Mac OS і файли гри.",
            "SheepShaver exécute Mac OS 7.5.2–9.0.4, pas Mac OS X. Payback exige votre ROM, système classique et copie du jeu.",
            "SheepShaver läuft mit Mac OS 7.5.2–9.0.4, nicht Mac OS X. Für Payback brauchst du eigenes ROM, klassisches System und Spiel.",
            "SheepShaver executa Mac OS 7.5.2–9.0.4, não Mac OS X. Payback exige ROM, sistema clássico e jogo próprios.",
            "SheepShaver obsługuje Mac OS 7.5.2–9.0.4, nie Mac OS X. Do Payback potrzebujesz własnego ROM-u, klasycznego systemu i gry.",
            "SheepShaver esegue Mac OS 7.5.2–9.0.4, non Mac OS X. Per Payback servono ROM, sistema classico e gioco propri.",
            "SheepShaver Mac OS 7.5.2–9.0.4 çalıştırır, Mac OS X değil. Payback için kendi ROM, klasik sistem ve oyun dosyaların gerekir.",
            "SheepShaver は Mac OS 7.5.2–9.0.4 対応で、Mac OS X は非対応です。Payback には ROM、クラシック Mac OS、ゲームが必要です。",
            "SheepShaver 可运行 Mac OS 7.5.2–9.0.4，不支持 Mac OS X。Payback 需要自备 ROM、经典系统镜像和游戏。",
        ],
        "versions_title" => &[
            "Versions and updates",
            "Versiones y actualizaciones",
            "Версии и обновления",
            "Версії та оновлення",
            "Versions et mises à jour",
            "Versionen und Updates",
            "Versões e atualizações",
            "Wersje i aktualizacje",
            "Versioni e aggiornamenti",
            "Sürümler ve güncellemeler",
            "バージョンと更新",
            "版本与更新",
        ],
        "download" => &[
            "Download mGBA installer",
            "Descargar instalador de mGBA",
            "Скачать установщик mGBA",
            "Завантажити інсталятор mGBA",
            "Télécharger mGBA",
            "mGBA-Installer herunterladen",
            "Baixar instalador mGBA",
            "Pobierz instalator mGBA",
            "Scarica installer mGBA",
            "mGBA yükleyicisini indir",
            "mGBA をダウンロード",
            "下载 mGBA 安装程序",
        ],
        "retro_description" => &[
            "Original game  ·  Amiga / Macintosh / GBA",
            "Juego original  ·  Amiga / Macintosh / GBA",
            "Оригинальная игра  ·  Amiga / Macintosh / GBA",
            "Оригінальна гра  ·  Amiga / Macintosh / GBA",
            "Jeu original  ·  Amiga / Macintosh / GBA",
            "Originalspiel  ·  Amiga / Macintosh / GBA",
            "Jogo original  ·  Amiga / Macintosh / GBA",
            "Oryginalna gra  ·  Amiga / Macintosh / GBA",
            "Gioco originale  ·  Amiga / Macintosh / GBA",
            "Orijinal oyun  ·  Amiga / Macintosh / GBA",
            "オリジナルゲーム  ·  Amiga / Macintosh / GBA",
            "原版游戏  ·  Amiga / Macintosh / GBA",
        ],
        "android_description" => &[
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
            "The Battle Sandbox  ·  Android",
        ],
        "next_chapter" => &[
            "The next chapter",
            "El próximo capítulo",
            "Следующая глава серии",
            "Наступна глава серії",
            "Le prochain chapitre",
            "Das nächste Kapitel",
            "O próximo capítulo",
            "Kolejny rozdział",
            "Il prossimo capitolo",
            "Serinin yeni bölümü",
            "次の章",
            "系列新篇章",
        ],
        "retro_detail" => &[
            "Choose a platform and add your own game files in Settings.",
            "Elige una plataforma y añade tus archivos del juego en Ajustes.",
            "Выбери платформу и укажи свои файлы игры в настройках.",
            "Вибери платформу й додай власні файли гри в налаштуваннях.",
            "Choisissez une plateforme et ajoutez vos fichiers du jeu dans les paramètres.",
            "Wähle eine Plattform und füge deine Spieldateien in den Einstellungen hinzu.",
            "Escolha uma plataforma e adicione seus arquivos do jogo nas configurações.",
            "Wybierz platformę i dodaj własne pliki gry w ustawieniach.",
            "Scegli una piattaforma e aggiungi i tuoi file di gioco nelle impostazioni.",
            "Platform seçin ve kendi oyun dosyalarınızı Ayarlar'dan ekleyin.",
            "設定でプラットフォームを選び、ご自身のゲームファイルを指定してください。",
            "请在设置中选择平台并添加自己的游戏文件。",
        ],
        "android_detail" => &[
            "Choose a version and launch it in the Android environment.",
            "Elige una versión y ejecútala en el entorno Android.",
            "Выбери версию и запускай игру в Android-среде Windows.",
            "Вибери версію та запускай гру в Android-середовищі Windows.",
            "Choisissez une version et lancez-la dans l’environnement Android.",
            "Wähle eine Version und starte sie in der Android-Umgebung.",
            "Escolha uma versão e execute-a no ambiente Android.",
            "Wybierz wersję i uruchom ją w środowisku Android.",
            "Scegli una versione e avviala nell’ambiente Android.",
            "Bir sürüm seçip Android ortamında çalıştırın.",
            "バージョンを選び、Android 環境で起動します。",
            "选择版本并在 Android 环境中启动。",
        ],
        "coming_detail" => &[
            "Not available yet. This space is ready for a future release.",
            "Aún no disponible. Esta sección está lista para una futura versión.",
            "Игра пока недоступна. Этот раздел готов к будущему выпуску.",
            "Гра поки недоступна. Розділ готовий до майбутнього випуску.",
            "Pas encore disponible. Cette section attend une future sortie.",
            "Noch nicht verfügbar. Dieser Bereich ist für eine spätere Veröffentlichung bereit.",
            "Ainda indisponível. Esta área está pronta para um lançamento futuro.",
            "Jeszcze niedostępna. To miejsce jest gotowe na przyszłą premierę.",
            "Non ancora disponibile. Questa sezione è pronta per un’uscita futura.",
            "Henüz mevcut değil. Bu bölüm gelecek sürüm için hazır.",
            "尚未推出。此区域已为未来版本预留。",
            "尚未推出。此区域已为未来版本预留。",
        ],
        "playing" => &[
            "PLAY",
            "JUGAR",
            "ИГРАТЬ",
            "ГРАТИ",
            "JOUER",
            "SPIELEN",
            "JOGAR",
            "GRAJ",
            "GIOCA",
            "OYNA",
            "プレイ",
            "开始游戏",
        ],
        "add_package" => &[
            "＋  ADD PACKAGE",
            "＋  AÑADIR PAQUETE",
            "＋  ДОБАВИТЬ ПАКЕТ",
            "＋  ДОДАТИ ПАКЕТ",
            "＋  AJOUTER UN PAQUET",
            "＋  PAKET HINZUFÜGEN",
            "＋  ADICIONAR PACOTE",
            "＋  DODAJ PAKIET",
            "＋  AGGIUNGI PACCHETTO",
            "＋  PAKET EKLE",
            "＋  パッケージ追加",
            "＋  添加安装包",
        ],
        "soon" => &[
            "SOON",
            "PRONTO",
            "СКОРО",
            "НЕЗАБАРОМ",
            "BIENTÔT",
            "BALD",
            "EM BREVE",
            "WKRÓTCE",
            "PRESTO",
            "YAKINDA",
            "近日公開",
            "即将推出",
        ],
        "ready" => &[
            "READY TO PLAY",
            "LISTO PARA JUGAR",
            "ГОТОВО К ЗАПУСКУ",
            "ГОТОВО ДО ЗАПУСКУ",
            "PRÊT À JOUER",
            "SPIELBEREIT",
            "PRONTO PARA JOGAR",
            "GOTOWE DO GRY",
            "PRONTO PER GIOCARE",
            "OYUNA HAZIR",
            "プレイ可能",
            "准备就绪",
        ],
        "working" => &[
            "WORKING",
            "EN CURSO",
            "ВЫПОЛНЯЕТСЯ",
            "ВИКОНУЄТЬСЯ",
            "EN COURS",
            "IN ARBEIT",
            "EM ANDAMENTO",
            "W TOKU",
            "IN CORSO",
            "ÇALIŞIYOR",
            "処理中",
            "正在处理",
        ],
        "version_prefix" => &[
            "Version",
            "Versión",
            "Версия",
            "Версія",
            "Version",
            "Version",
            "Versão",
            "Wersja",
            "Versione",
            "Sürüm",
            "バージョン",
            "版本",
        ],
        "versions_note" => &[
            "Choose a source, then add a package or a direct link with its checksum.",
            "Elige una fuente y añade el paquete o un enlace directo con su suma de verificación.",
            "Выбери источник, затем добавь пакет или прямую ссылку с контрольной суммой.",
            "Вибери джерело, потім додай пакет або пряме посилання з контрольною сумою.",
            "Choisissez une source, puis ajoutez un paquet ou un lien direct avec sa somme de contrôle.",
            "Wähle eine Quelle und füge ein Paket oder einen direkten Link samt Prüfsumme hinzu.",
            "Escolha uma fonte e adicione o pacote ou um link direto com sua soma de verificação.",
            "Wybierz źródło, a następnie dodaj pakiet lub bezpośredni link z sumą kontrolną.",
            "Scegli una fonte e aggiungi il pacchetto o un link diretto con checksum.",
            "Kaynak seçin, ardından paketi veya sağlama toplamlı doğrudan bağlantıyı ekleyin.",
            "配布元を選び、パッケージまたはチェックサム付きの直接リンクを追加します。",
            "选择来源，然后添加安装包或带校验和的直链。",
        ],
        "added_versions" => &[
            "ADDED VERSIONS",
            "VERSIONES AÑADIDAS",
            "ДОБАВЛЕННЫЕ ВЕРСИИ",
            "ДОДАНІ ВЕРСІЇ",
            "VERSIONS AJOUTÉES",
            "HINZUGEFÜGTE VERSIONEN",
            "VERSÕES ADICIONADAS",
            "DODANE WERSJE",
            "VERSIONI AGGIUNTE",
            "EKLENEN SÜRÜMLER",
            "追加済みバージョン",
            "已添加版本",
        ],
        "no_versions" => &[
            "No local packages yet.",
            "Aún no hay paquetes locales.",
            "Пока нет локальных пакетов.",
            "Локальних пакетів поки немає.",
            "Aucun paquet local pour l’instant.",
            "Noch keine lokalen Pakete.",
            "Ainda não há pacotes locais.",
            "Brak lokalnych pakietów.",
            "Nessun pacchetto locale.",
            "Henüz yerel paket yok.",
            "ローカルパッケージはまだありません。",
            "尚无本地安装包。",
        ],
        "system_ready_note" => &[
            "Google Play sign-in requires an Android system image with Google Play. A dedicated Payback 2 environment is still a separate setup step.",
            "Para iniciar sesión en Google Play se necesita una imagen de Android con Google Play. El entorno dedicado de Payback 2 aún requiere configuración.",
            "Для входа в Google Play нужен системный образ Android с Google Play. Отдельная среда Payback 2 ещё требует настройки.",
            "Для входу в Google Play потрібен системний образ Android із Google Play. Окреме середовище Payback 2 ще треба налаштувати.",
            "La connexion à Google Play exige une image Android avec Google Play. L’environnement dédié à Payback 2 reste à configurer.",
            "Für die Google-Play-Anmeldung wird ein Android-Systemimage mit Google Play benötigt. Eine eigene Payback-2-Umgebung muss noch eingerichtet werden.",
            "O login do Google Play exige uma imagem Android com Google Play. O ambiente dedicado ao Payback 2 ainda precisa ser configurado.",
            "Logowanie do Google Play wymaga obrazu Androida z Google Play. Dedykowane środowisko Payback 2 trzeba jeszcze skonfigurować.",
            "L’accesso a Google Play richiede un’immagine Android con Google Play. L’ambiente dedicato a Payback 2 va ancora configurato.",
            "Google Play oturumu için Google Play içeren bir Android sistem görüntüsü gerekir. Payback 2 ortamının ayrıca kurulması gerekir.",
            "Google Play へのログインには Google Play 対応 Android イメージが必要です。Payback 2 専用環境は別途設定が必要です。",
            "登录 Google Play 需要包含 Google Play 的 Android 系统镜像。Payback 2 专用环境仍需单独配置。",
        ],
        "show_file" => &[
            "Show file",
            "Mostrar archivo",
            "Показать файл",
            "Показати файл",
            "Afficher le fichier",
            "Datei anzeigen",
            "Mostrar arquivo",
            "Pokaż plik",
            "Mostra file",
            "Dosyayı göster",
            "ファイルを表示",
            "显示文件",
        ],
        "remove" => &[
            "Remove",
            "Eliminar",
            "Удалить",
            "Видалити",
            "Supprimer",
            "Entfernen",
            "Remover",
            "Usuń",
            "Rimuovi",
            "Kaldır",
            "削除",
            "移除",
        ],
        "import_packages" => &[
            "＋  Import APK / XAPK / APKM",
            "＋  Importar APK / XAPK / APKM",
            "＋  Импортировать APK / XAPK / APKM с диска",
            "＋  Імпортувати APK / XAPK / APKM з диска",
            "＋  Importer APK / XAPK / APKM",
            "＋  APK / XAPK / APKM importieren",
            "＋  Importar APK / XAPK / APKM",
            "＋  Importuj APK / XAPK / APKM",
            "＋  Importa APK / XAPK / APKM",
            "＋  APK / XAPK / APKM içe aktar",
            "＋  APK / XAPK / APKM をインポート",
            "＋  导入 APK / XAPK / APKM",
        ],
        "update_source" => &[
            "UPDATE SOURCE",
            "ORIGEN DE ACTUALIZACIONES",
            "ИСТОЧНИК ОБНОВЛЕНИЙ",
            "ДЖЕРЕЛО ОНОВЛЕНЬ",
            "SOURCE DES MISES À JOUR",
            "UPDATE-QUELLE",
            "FONTE DE ATUALIZAÇÃO",
            "ŹRÓDŁO AKTUALIZACJI",
            "FONTE AGGIORNAMENTI",
            "GÜNCELLEME KAYNAĞI",
            "更新元",
            "更新来源",
        ],
        "supported_formats" => &[
            "APKPure XAPK and APKMirror APKM are supported. Google Play verifies the app signature during installation.",
            "Se admiten APKPure XAPK y APKMirror APKM. Google Play verifica la firma de la aplicación al instalar.",
            "Поддерживаются APKPure XAPK и APKMirror APKM. Google Play проверяет подпись приложения при установке.",
            "Підтримуються APKPure XAPK і APKMirror APKM. Google Play перевіряє підпис застосунку під час встановлення.",
            "APKPure XAPK et APKMirror APKM sont pris en charge. Google Play vérifie la signature de l’application à l’installation.",
            "APKPure XAPK und APKMirror APKM werden unterstützt. Google Play prüft bei der Installation die App-Signatur.",
            "APKPure XAPK e APKMirror APKM são compatíveis. O Google Play verifica a assinatura do app na instalação.",
            "Obsługiwane są APKPure XAPK i APKMirror APKM. Google Play sprawdza podpis aplikacji podczas instalacji.",
            "Sono supportati APKPure XAPK e APKMirror APKM. Google Play verifica la firma dell’app durante l’installazione.",
            "APKPure XAPK ve APKMirror APKM desteklenir. Google Play yükleme sırasında uygulama imzasını doğrular.",
            "APKPure XAPK と APKMirror APKM に対応。インストール時に Google Play がアプリ署名を検証します。",
            "支持 APKPure XAPK 和 APKMirror APKM。Google Play 会在安装时验证应用签名。",
        ],
        "website" => &[
            "Website",
            "Sitio web",
            "Сайт",
            "Сайт",
            "Site web",
            "Website",
            "Site",
            "Witryna",
            "Sito web",
            "Web sitesi",
            "ウェブサイト",
            "网站",
        ],
        "open" => &[
            "Open",
            "Abrir",
            "Открыть",
            "Відкрити",
            "Ouvrir",
            "Öffnen",
            "Abrir",
            "Otwórz",
            "Apri",
            "Aç",
            "開く",
            "打开",
        ],
        "https_only" => &[
            "A secure HTTPS link is required.",
            "Se requiere un enlace HTTPS seguro.",
            "Для сайта нужна HTTPS-ссылка.",
            "Потрібне захищене HTTPS-посилання.",
            "Un lien HTTPS sécurisé est requis.",
            "Ein sicherer HTTPS-Link ist erforderlich.",
            "É necessário um link HTTPS seguro.",
            "Wymagany jest bezpieczny link HTTPS.",
            "È richiesto un link HTTPS sicuro.",
            "Güvenli bir HTTPS bağlantısı gerekir.",
            "安全な HTTPS リンクが必要です。",
            "需要安全的 HTTPS 链接。",
        ],
        "expected_sha" => &[
            "Expected SHA-256",
            "SHA-256 esperado",
            "Ожидаемый SHA-256",
            "Очікуваний SHA-256",
            "SHA-256 attendu",
            "Erwartete SHA-256",
            "SHA-256 esperado",
            "Oczekiwana suma SHA-256",
            "SHA-256 previsto",
            "Beklenen SHA-256",
            "期待する SHA-256",
            "预期 SHA-256",
        ],
        "download_verify" => &[
            "Download and verify file",
            "Descargar y verificar archivo",
            "Скачать и проверить файл",
            "Завантажити й перевірити файл",
            "Télécharger et vérifier",
            "Datei herunterladen und prüfen",
            "Baixar e verificar arquivo",
            "Pobierz i sprawdź plik",
            "Scarica e verifica il file",
            "Dosyayı indir ve doğrula",
            "ダウンロードして検証",
            "下载并校验文件",
        ],
        "download_progress" => &[
            "Downloading and verifying…",
            "Descargando y verificando…",
            "Скачивание и проверка…",
            "Завантаження й перевірка…",
            "Téléchargement et vérification…",
            "Download und Prüfung…",
            "Baixando e verificando…",
            "Pobieranie i weryfikacja…",
            "Download e verifica…",
            "İndiriliyor ve doğrulanıyor…",
            "ダウンロードと検証中…",
            "正在下载并校验…",
        ],
        "verify_install_note" => &[
            "A verified package is added to the version list. Installation starts only after you select Play. A direct HTTPS link and the file's SHA-256 are required.",
            "El paquete verificado se añade a la lista. La instalación comienza solo al pulsar Jugar. Se requiere un enlace HTTPS directo y el SHA-256 del archivo.",
            "Проверенный пакет добавится в список версий; установка начнётся только после нажатия «Играть». Нужны прямая HTTPS-ссылка и SHA-256 файла.",
            "Перевірений пакет додасться до списку версій; встановлення почнеться лише після натискання «Грати». Потрібні пряме HTTPS-посилання та SHA-256 файлу.",
            "Le paquet vérifié est ajouté à la liste. L’installation ne démarre qu’après avoir choisi Jouer. Un lien HTTPS direct et le SHA-256 sont requis.",
            "Ein geprüftes Paket erscheint in der Versionsliste. Installiert wird erst nach Klick auf Spielen. Direkter HTTPS-Link und SHA-256 sind erforderlich.",
            "O pacote verificado entra na lista. A instalação só começa ao selecionar Jogar. É necessário um link HTTPS direto e o SHA-256 do arquivo.",
            "Zweryfikowany pakiet trafi na listę. Instalacja zacznie się dopiero po wybraniu Graj. Wymagany jest bezpośredni link HTTPS i SHA-256 pliku.",
            "Il pacchetto verificato viene aggiunto all’elenco. L’installazione parte solo dopo aver scelto Gioca. Servono un link HTTPS diretto e lo SHA-256.",
            "Doğrulanan paket sürüm listesine eklenir. Yükleme yalnızca Oyna seçildiğinde başlar. Doğrudan HTTPS bağlantısı ve SHA-256 gerekir.",
            "検証済みパッケージは一覧に追加されます。「プレイ」を選ぶまでインストールしません。直接 HTTPS リンクと SHA-256 が必要です。",
            "校验通过的安装包会加入版本列表。只有选择“开始游戏”后才安装。需要直链 HTTPS 和文件 SHA-256。",
        ],
        "direct_link" => &[
            "Direct HTTPS link to .",
            "Enlace HTTPS directo a .",
            "Прямая HTTPS-ссылка на .",
            "Пряме HTTPS-посилання на .",
            "Lien HTTPS direct vers .",
            "Direkter HTTPS-Link zu .",
            "Link HTTPS direto para .",
            "Bezpośredni link HTTPS do .",
            "Link HTTPS diretto a .",
            ". için doğrudan HTTPS bağlantısı",
            ". への直接 HTTPS リンク",
            "直链 HTTPS：",
        ],
        "bind_forward" => &[
            "Accelerate / forward",
            "Acelerar / adelante",
            "Вперёд / газ",
            "Вперед / газ",
            "Avancer / accélérer",
            "Vorwärts / Gas",
            "Avançar / acelerar",
            "Naprzód / gaz",
            "Avanti / accelera",
            "İleri / gaz",
            "前進 / アクセル",
            "前进 / 加速",
        ],
        "bind_back" => &[
            "Brake / reverse",
            "Frenar / marcha atrás",
            "Назад / тормоз",
            "Назад / гальмо",
            "Freiner / marche arrière",
            "Bremsen / rückwärts",
            "Frear / ré",
            "Hamulec / wstecz",
            "Frena / retromarcia",
            "Fren / geri",
            "ブレーキ / 後退",
            "刹车 / 后退",
        ],
        "bind_left" => &[
            "Steer left",
            "Girar a la izquierda",
            "Влево",
            "Ліворуч",
            "Tourner à gauche",
            "Nach links lenken",
            "Virar à esquerda",
            "Skręć w lewo",
            "Sterza a sinistra",
            "Sola yönel",
            "左へ",
            "向左",
        ],
        "bind_right" => &[
            "Steer right",
            "Girar a la derecha",
            "Вправо",
            "Праворуч",
            "Tourner à droite",
            "Nach rechts lenken",
            "Virar à direita",
            "Skręć w prawo",
            "Sterza a destra",
            "Sağa yönel",
            "右へ",
            "向右",
        ],
        "bind_fire" => &[
            "Fire",
            "Disparar",
            "Огонь",
            "Вогонь",
            "Tirer",
            "Feuern",
            "Atirar",
            "Strzał",
            "Spara",
            "Ateş",
            "射撃",
            "开火",
        ],
        "bind_aim" => &[
            "Aim",
            "Apuntar",
            "Прицел",
            "Приціл",
            "Viser",
            "Zielen",
            "Mirar",
            "Celuj",
            "Mira",
            "Nişan al",
            "照準",
            "瞄准",
        ],
        "bind_handbrake" => &[
            "Handbrake",
            "Freno de mano",
            "Ручной тормоз",
            "Ручне гальмо",
            "Frein à main",
            "Handbremse",
            "Freio de mão",
            "Hamulec ręczny",
            "Freno a mano",
            "El freni",
            "ハンドブレーキ",
            "手刹",
        ],
        "bind_menu" => &[
            "Menu",
            "Menú",
            "Меню",
            "Меню",
            "Menu",
            "Menü",
            "Menu",
            "Menu",
            "Menu",
            "Menü",
            "メニュー",
            "菜单",
        ],
        "source_page_note" => &[
            "This opens the site's normal page. The launcher does not bypass sign-in, CAPTCHA or download rules.",
            "Se abre la página normal del sitio. El lanzador no evita el inicio de sesión, CAPTCHA ni las reglas de descarga.",
            "Откроется обычная страница сайта. Лаунчер не обходит вход, CAPTCHA или правила загрузки.",
            "Відкриється звичайна сторінка сайту. Лаунчер не обходить вхід, CAPTCHA чи правила завантаження.",
            "La page normale du site s’ouvre. Le lanceur ne contourne ni connexion, CAPTCHA ni règles de téléchargement.",
            "Die normale Website wird geöffnet. Der Launcher umgeht weder Anmeldung noch CAPTCHA oder Downloadregeln.",
            "A página normal do site será aberta. O launcher não ignora login, CAPTCHA nem regras de download.",
            "Otworzy się zwykła strona witryny. Launcher nie omija logowania, CAPTCHA ani zasad pobierania.",
            "Si apre la pagina normale del sito. Il launcher non aggira accessi, CAPTCHA o regole di download.",
            "Sitenin normal sayfası açılır. Başlatıcı giriş, CAPTCHA veya indirme kurallarını atlatmaz.",
            "通常のウェブページを開きます。ログイン、CAPTCHA、ダウンロード規則は回避しません。",
            "将打开网站普通页面。启动器不会绕过登录、验证码或下载规则。",
        ],
        "language_label" => &[
            "Language", "Idioma", "Язык", "Мова", "Langue", "Sprache", "Idioma", "Język", "Lingua",
            "Dil", "言語", "语言",
        ],
        "apps_filter" => &[
            "Applications",
            "Programas",
            "Программы",
            "Програми",
            "Applications",
            "Programme",
            "Programas",
            "Programy",
            "Programmi",
            "Uygulamalar",
            "アプリ",
            "应用程序",
        ],
        "games_filter" => &[
            "Game files",
            "Archivos de juego",
            "Файлы игры",
            "Файли гри",
            "Fichiers de jeu",
            "Spieldateien",
            "Arquivos do jogo",
            "Pliki gry",
            "File di gioco",
            "Oyun dosyaları",
            "ゲームファイル",
            "游戏文件",
        ],
        "avd_not_loaded" => &[
            "Device list has not been loaded yet.",
            "Aún no se ha cargado la lista de dispositivos.",
            "Список устройств пока не загружен.",
            "Список пристроїв ще не завантажено.",
            "La liste des appareils n’a pas encore été chargée.",
            "Die Geräteliste wurde noch nicht geladen.",
            "A lista de dispositivos ainda não foi carregada.",
            "Lista urządzeń nie została jeszcze wczytana.",
            "L’elenco dei dispositivi non è ancora stato caricato.",
            "Cihaz listesi henüz yüklenmedi.",
            "デバイス一覧はまだ読み込まれていません。",
            "设备列表尚未加载。",
        ],
        "avd_refreshed" => &[
            "Device list refreshed.",
            "Lista de dispositivos actualizada.",
            "Список устройств обновлён.",
            "Список пристроїв оновлено.",
            "Liste des appareils actualisée.",
            "Geräteliste aktualisiert.",
            "Lista de dispositivos atualizada.",
            "Lista urządzeń odświeżona.",
            "Elenco dispositivi aggiornato.",
            "Cihaz listesi yenilendi.",
            "デバイス一覧を更新しました。",
            "设备列表已刷新。",
        ],
        "winuae_link" => &[
            "WinUAE · official website",
            "WinUAE · sitio oficial",
            "WinUAE · официальный сайт",
            "WinUAE · офіційний сайт",
            "WinUAE · site officiel",
            "WinUAE · offizielle Website",
            "WinUAE · site oficial",
            "WinUAE · oficjalna strona",
            "WinUAE · sito ufficiale",
            "WinUAE · resmî site",
            "WinUAE · 公式サイト",
            "WinUAE · 官方网站",
        ],
        "sheepshaver_link" => &[
            "SheepShaver · setup and downloads",
            "SheepShaver · instalación y descargas",
            "SheepShaver · установка и загрузки",
            "SheepShaver · налаштування й завантаження",
            "SheepShaver · installation et téléchargements",
            "SheepShaver · Einrichtung und Downloads",
            "SheepShaver · instalação e downloads",
            "SheepShaver · konfiguracja i pobieranie",
            "SheepShaver · installazione e download",
            "SheepShaver · kurulum ve indirmeler",
            "SheepShaver · 設定とダウンロード",
            "SheepShaver · 设置与下载",
        ],
        "gba_rom_note" => &[
            "Add a ROM from your own copy. The launcher does not distribute commercial games.",
            "Añade una ROM de tu propia copia. El lanzador no distribuye juegos comerciales.",
            "Добавляй ROM из собственной копии игры. Лаунчер не распространяет коммерческие игры.",
            "Додавай ROM зі своєї копії гри. Лаунчер не поширює комерційні ігри.",
            "Ajoutez une ROM de votre propre copie. Le lanceur ne distribue pas de jeux commerciaux.",
            "Füge ein ROM aus deiner eigenen Kopie hinzu. Der Launcher verbreitet keine kommerziellen Spiele.",
            "Adicione uma ROM da sua própria cópia. O launcher não distribui jogos comerciais.",
            "Dodaj ROM z własnej kopii gry. Launcher nie rozpowszechnia komercyjnych gier.",
            "Aggiungi una ROM dalla tua copia. Il launcher non distribuisce giochi commerciali.",
            "Kendi kopyanızdan bir ROM ekleyin. Başlatıcı ticari oyun dağıtmaz.",
            "ご自身のゲームから ROM を追加してください。ランチャーは商用ゲームを配布しません。",
            "请从自己的游戏副本添加 ROM。启动器不会分发商业游戏。",
        ],
        "status_ready" => &[
            "Ready to launch",
            "Listo para iniciar",
            "Готов к запуску",
            "Готово до запуску",
            "Prêt à lancer",
            "Startbereit",
            "Pronto para iniciar",
            "Gotowe do uruchomienia",
            "Pronto per l’avvio",
            "Başlatmaya hazır",
            "起動準備完了",
            "准备启动",
        ],
        "status_open_play" => &[
            "Opening Google Play…",
            "Abriendo Google Play…",
            "Открываю Google Play…",
            "Відкриваю Google Play…",
            "Ouverture de Google Play…",
            "Google Play wird geöffnet…",
            "Abrindo o Google Play…",
            "Otwieranie Google Play…",
            "Apertura di Google Play…",
            "Google Play açılıyor…",
            "Google Play を開いています…",
            "正在打开 Google Play…",
        ],
        "status_install_from_play" => &[
            "Install Payback 2 in Google Play, then press PLAY",
            "Instala Payback 2 en Google Play y pulsa JUGAR",
            "Установи Payback 2 в Google Play, затем нажми PLAY",
            "Установи Payback 2 у Google Play, потім натисни ГРАТИ",
            "Installez Payback 2 sur Google Play, puis appuyez sur Jouer",
            "Installiere Payback 2 über Google Play und drücke Spielen",
            "Instale Payback 2 pelo Google Play e pressione Jogar",
            "Zainstaluj Payback 2 z Google Play, a następnie naciśnij Graj",
            "Installa Payback 2 da Google Play, poi premi Gioca",
            "Payback 2’yi Google Play’den yükle ve Oyna’ya bas",
            "Google Play で Payback 2 をインストールし、プレイを押してください",
            "在 Google Play 中安装 Payback 2，然后点击开始游戏",
        ],
        "status_play_open" => &[
            "Google Play is open in Android.",
            "Google Play está abierto en Android.",
            "Google Play открыт в Android.",
            "Google Play відкрито в Android.",
            "Google Play est ouvert dans Android.",
            "Google Play ist in Android geöffnet.",
            "Google Play está aberto no Android.",
            "Google Play jest otwarte w Androidzie.",
            "Google Play è aperto in Android.",
            "Google Play Android'de açıldı.",
            "Google Play を Android で開きました。",
            "Google Play 已在 Android 中打开。",
        ],
        "status_prepare_android" => &[
            "Preparing Android…",
            "Preparando Android…",
            "Подготавливаю Android…",
            "Готую Android…",
            "Préparation d’Android…",
            "Android wird vorbereitet…",
            "Preparando o Android…",
            "Przygotowywanie Androida…",
            "Preparazione di Android…",
            "Android hazırlanıyor…",
            "Android を準備しています…",
            "正在准备 Android…",
        ],
        "status_android_ready" => &[
            "Android is ready; the game can launch.",
            "Android está listo; el juego puede iniciarse.",
            "Android загружен, игра готова к запуску.",
            "Android завантажено, гру можна запускати.",
            "Android est prêt ; le jeu peut être lancé.",
            "Android ist bereit; das Spiel kann starten.",
            "Android está pronto; o jogo pode iniciar.",
            "Android jest gotowy; można uruchomić grę.",
            "Android è pronto; il gioco può avviarsi.",
            "Android hazır; oyun başlatılabilir.",
            "Android の準備ができました。ゲームを起動できます。",
            "Android 已就绪，可以启动游戏。",
        ],
        "status_download_mgba" => &[
            "Downloading mGBA…",
            "Descargando mGBA…",
            "Скачиваю mGBA…",
            "Завантажую mGBA…",
            "Téléchargement de mGBA…",
            "mGBA wird heruntergeladen…",
            "Baixando mGBA…",
            "Pobieranie mGBA…",
            "Download di mGBA…",
            "mGBA indiriliyor…",
            "mGBA をダウンロード中…",
            "正在下载 mGBA…",
        ],
        "status_mgba_open" => &[
            "mGBA installer opened.",
            "Instalador de mGBA abierto.",
            "Установщик mGBA открыт.",
            "Інсталятор mGBA відкрито.",
            "Installateur mGBA ouvert.",
            "mGBA-Installer geöffnet.",
            "Instalador do mGBA aberto.",
            "Instalator mGBA został otwarty.",
            "Installer di mGBA aperto.",
            "mGBA yükleyicisi açıldı.",
            "mGBA インストーラーを開きました。",
            "mGBA 安装程序已打开。",
        ],
        "status_android_launch" => &[
            "Starting Android Emulator…",
            "Iniciando Android Emulator…",
            "Запуск Android Emulator…",
            "Запуск Android Emulator…",
            "Démarrage d’Android Emulator…",
            "Android Emulator wird gestartet…",
            "Iniciando o Android Emulator…",
            "Uruchamianie Android Emulator…",
            "Avvio di Android Emulator…",
            "Android Emulator başlatılıyor…",
            "Android Emulator を起動中…",
            "正在启动 Android Emulator…",
        ],
        "status_game_started" => &[
            "Payback 2 launched.",
            "Payback 2 se ha iniciado.",
            "Payback 2 запущен.",
            "Payback 2 запущено.",
            "Payback 2 est lancé.",
            "Payback 2 wurde gestartet.",
            "Payback 2 iniciado.",
            "Payback 2 uruchomiono.",
            "Payback 2 avviato.",
            "Payback 2 başlatıldı.",
            "Payback 2 を起動しました。",
            "Payback 2 已启动。",
        ],
        "status_emulator_started" => &[
            "Emulator launched.",
            "Emulador iniciado.",
            "Эмулятор запущен.",
            "Емулятор запущено.",
            "Émulateur lancé.",
            "Emulator gestartet.",
            "Emulador iniciado.",
            "Emulator uruchomiony.",
            "Emulatore avviato.",
            "Emülatör başlatıldı.",
            "エミュレーターを起動しました。",
            "模拟器已启动。",
        ],
        "status_need_package" => &[
            "Add a game package first.",
            "Añade primero el paquete del juego.",
            "Сначала добавь пакет игры.",
            "Спочатку додай пакет гри.",
            "Ajoutez d’abord le paquet du jeu.",
            "Füge zuerst ein Spielepaket hinzu.",
            "Adicione primeiro o pacote do jogo.",
            "Najpierw dodaj pakiet gry.",
            "Aggiungi prima il pacchetto del gioco.",
            "Önce oyun paketini ekleyin.",
            "先にゲームパッケージを追加してください。",
            "请先添加游戏安装包。",
        ],
        "status_choose_emulator" => &[
            "Choose the emulator executable.",
            "Elige el ejecutable del emulador.",
            "Выбери исполняемый файл эмулятора.",
            "Вибери виконуваний файл емулятора.",
            "Choisissez le programme de l’émulateur.",
            "Wähle die Emulator-Anwendung aus.",
            "Escolha o executável do emulador.",
            "Wybierz plik emulatora.",
            "Scegli l’eseguibile dell’emulatore.",
            "Emülatör uygulamasını seçin.",
            "エミュレーターの実行ファイルを選択してください。",
            "请选择模拟器程序文件。",
        ],
        "status_choose_game" => &[
            "Choose your own Payback game file for this platform.",
            "Elige tu propio archivo de Payback para esta plataforma.",
            "Выбери собственный файл Payback для этой платформы.",
            "Вибери власний файл Payback для цієї платформи.",
            "Choisissez votre propre fichier Payback pour cette plateforme.",
            "Wähle deine eigene Payback-Spieldatei für diese Plattform.",
            "Escolha seu próprio arquivo Payback para esta plataforma.",
            "Wybierz własny plik Payback dla tej platformy.",
            "Scegli il tuo file Payback per questa piattaforma.",
            "Bu platform için kendi Payback oyun dosyanızı seçin.",
            "このプラットフォーム用の Payback ゲームファイルを選択してください。",
            "请选择此平台对应的 Payback 游戏文件。",
        ],
        "status_downloaded_verified" => &[
            "File downloaded; SHA-256 matches: ",
            "Archivo descargado; SHA-256 coincide: ",
            "Файл скачан, SHA-256 совпал: ",
            "Файл завантажено, SHA-256 збігся: ",
            "Fichier téléchargé ; SHA-256 correspondant : ",
            "Datei geladen; SHA-256 stimmt überein: ",
            "Arquivo baixado; SHA-256 corresponde: ",
            "Pobrano plik; SHA-256 jest zgodny: ",
            "File scaricato; SHA-256 corrisponde: ",
            "Dosya indirildi; SHA-256 eşleşti: ",
            "ファイルをダウンロードしました。SHA-256 一致: ",
            "文件已下载，SHA-256 匹配：",
        ],
        "status_add_duplicate" => &[
            "This version was already added.",
            "Esta versión ya se había añadido.",
            "Эта версия уже была добавлена.",
            "Цю версію вже додано.",
            "Cette version a déjà été ajoutée.",
            "Diese Version wurde bereits hinzugefügt.",
            "Esta versão já foi adicionada.",
            "Ta wersja została już dodana.",
            "Questa versione è già stata aggiunta.",
            "Bu sürüm zaten eklendi.",
            "このバージョンはすでに追加されています。",
            "此版本已添加。",
        ],
        "status_package_added" => &[
            "Package added to the version list.",
            "Paquete añadido a la lista de versiones.",
            "Пакет добавлен в список версий.",
            "Пакет додано до списку версій.",
            "Paquet ajouté à la liste des versions.",
            "Paket zur Versionsliste hinzugefügt.",
            "Pacote adicionado à lista de versões.",
            "Pakiet dodano do listy wersji.",
            "Pacchetto aggiunto all’elenco versioni.",
            "Paket sürüm listesine eklendi.",
            "パッケージをバージョン一覧に追加しました。",
            "安装包已添加到版本列表。",
        ],
        "status_versions_refreshed" => &[
            "Version list refreshed.",
            "Lista de versiones actualizada.",
            "Список устройств обновлён.",
            "Список пристроїв оновлено.",
            "Liste des versions actualisée.",
            "Versionsliste aktualisiert.",
            "Lista de versões atualizada.",
            "Lista wersji odświeżona.",
            "Elenco versioni aggiornato.",
            "Sürüm listesi yenilendi.",
            "バージョン一覧を更新しました。",
            "版本列表已刷新。",
        ],
        "status_verified_build" => &[
            "Verified build added to versions.",
            "Versión verificada añadida.",
            "Проверенная сборка добавлена в версии.",
            "Перевірену збірку додано до версій.",
            "Version vérifiée ajoutée.",
            "Geprüfter Build hinzugefügt.",
            "Versão verificada adicionada.",
            "Zweryfikowana wersja dodana.",
            "Versione verificata aggiunta.",
            "Doğrulanmış sürüm eklendi.",
            "検証済みビルドを追加しました。",
            "已添加通过验证的版本。",
        ],
        "status_android_boot" => &[
            "Starting Android Emulator…",
            "Iniciando Android Emulator…",
            "Загружаю Android Emulator…",
            "Завантажую Android Emulator…",
            "Démarrage d’Android Emulator…",
            "Android Emulator wird gestartet…",
            "Iniciando o Android Emulator…",
            "Uruchamianie Android Emulator…",
            "Avvio di Android Emulator…",
            "Android Emulator başlatılıyor…",
            "Android Emulator を起動中…",
            "正在启动 Android Emulator…",
        ],
        "status_android_wait" => &[
            "Waiting for Android to boot…",
            "Esperando a que Android inicie…",
            "Жду загрузку Android…",
            "Очікую на завантаження Android…",
            "En attente du démarrage d’Android…",
            "Warte auf Android-Start…",
            "Aguardando a inicialização do Android…",
            "Oczekiwanie na uruchomienie Androida…",
            "In attesa dell’avvio di Android…",
            "Android'in açılması bekleniyor…",
            "Android の起動を待っています…",
            "正在等待 Android 启动…",
        ],
        "status_install_apks" => &[
            "Installing APK bundle…",
            "Instalando el paquete APK…",
            "Устанавливаю APK-комплект…",
            "Встановлюю комплект APK…",
            "Installation du paquet APK…",
            "APK-Paket wird installiert…",
            "Instalando o pacote APK…",
            "Instalowanie pakietu APK…",
            "Installazione del pacchetto APK…",
            "APK paketi yükleniyor…",
            "APK セットをインストール中…",
            "正在安装 APK 组合包…",
        ],
        "status_starting_game" => &[
            "Starting Payback 2…",
            "Iniciando Payback 2…",
            "Запускаю Payback 2…",
            "Запускаю Payback 2…",
            "Lancement de Payback 2…",
            "Payback 2 wird gestartet…",
            "Iniciando Payback 2…",
            "Uruchamianie Payback 2…",
            "Avvio di Payback 2…",
            "Payback 2 başlatılıyor…",
            "Payback 2 を起動中…",
            "正在启动 Payback 2…",
        ],
        "status_checking_sha" => &[
            "Checking SHA-256…",
            "Comprobando SHA-256…",
            "Проверяю SHA-256…",
            "Перевіряю SHA-256…",
            "Vérification du SHA-256…",
            "SHA-256 wird geprüft…",
            "Verificando SHA-256…",
            "Sprawdzanie SHA-256…",
            "Verifica SHA-256…",
            "SHA-256 doğrulanıyor…",
            "SHA-256 を確認中…",
            "正在校验 SHA-256…",
        ],
        "error_open_play" => &[
            "Could not open Google Play",
            "No se pudo abrir Google Play",
            "Не удалось открыть Google Play",
            "Не вдалося відкрити Google Play",
            "Impossible d’ouvrir Google Play",
            "Google Play konnte nicht geöffnet werden",
            "Não foi possível abrir o Google Play",
            "Nie udało się otworzyć Google Play",
            "Impossibile aprire Google Play",
            "Google Play açılamadı",
            "Google Play を開けませんでした",
            "无法打开 Google Play",
        ],
        "error_prepare_android" => &[
            "Could not prepare Android",
            "No se pudo preparar Android",
            "Не удалось подготовить Android",
            "Не вдалося підготувати Android",
            "Impossible de préparer Android",
            "Android konnte nicht vorbereitet werden",
            "Não foi possível preparar o Android",
            "Nie udało się przygotować Androida",
            "Impossibile preparare Android",
            "Android hazırlanamadı",
            "Android を準備できませんでした",
            "无法准备 Android",
        ],
        "error_download_mgba" => &[
            "Could not download mGBA",
            "No se pudo descargar mGBA",
            "Не удалось скачать mGBA",
            "Не вдалося завантажити mGBA",
            "Impossible de télécharger mGBA",
            "mGBA konnte nicht heruntergeladen werden",
            "Não foi possível baixar o mGBA",
            "Nie udało się pobrać mGBA",
            "Impossibile scaricare mGBA",
            "mGBA indirilemedi",
            "mGBA をダウンロードできませんでした",
            "无法下载 mGBA",
        ],
        "error_installer_open" => &[
            "Installer downloaded but could not be opened",
            "El instalador se descargó, pero no se pudo abrir",
            "Установщик скачан, но не открылся",
            "Інсталятор завантажено, але він не відкрився",
            "Installateur téléchargé mais impossible à ouvrir",
            "Installer geladen, aber konnte nicht geöffnet werden",
            "Instalador baixado, mas não foi possível abri-lo",
            "Instalator pobrano, ale nie można go otworzyć",
            "Installer scaricato ma non è stato possibile aprirlo",
            "Yükleyici indirildi ancak açılamadı",
            "インストーラーはダウンロードされましたが開けません",
            "安装程序已下载，但无法打开",
        ],
        "error_download" => &[
            "Download error",
            "Error de descarga",
            "Ошибка загрузки",
            "Помилка завантаження",
            "Erreur de téléchargement",
            "Downloadfehler",
            "Erro de download",
            "Błąd pobierania",
            "Errore di download",
            "İndirme hatası",
            "ダウンロードエラー",
            "下载错误",
        ],
        "error_launch" => &[
            "Could not launch",
            "No se pudo iniciar",
            "Не удалось запустить",
            "Не вдалося запустити",
            "Impossible de lancer",
            "Start fehlgeschlagen",
            "Não foi possível iniciar",
            "Nie udało się uruchomić",
            "Impossibile avviare",
            "Başlatılamadı",
            "起動できませんでした",
            "无法启动",
        ],
        "error_emulator_open" => &[
            "Could not open emulator",
            "No se pudo abrir el emulador",
            "Не удалось открыть эмулятор",
            "Не вдалося відкрити емулятор",
            "Impossible d’ouvrir l’émulateur",
            "Emulator konnte nicht geöffnet werden",
            "Não foi possível abrir o emulador",
            "Nie udało się otworzyć emulatora",
            "Impossibile aprire l’emulatore",
            "Emülatör açılamadı",
            "エミュレーターを開けませんでした",
            "无法打开模拟器",
        ],
        "error_arguments" => &[
            "Argument error",
            "Error de argumentos",
            "Ошибка в аргументах",
            "Помилка в аргументах",
            "Erreur d’arguments",
            "Argumentfehler",
            "Erro nos argumentos",
            "Błąd argumentów",
            "Errore negli argomenti",
            "Bağımsız değişken hatası",
            "引数エラー",
            "参数错误",
        ],
        "error_add_package" => &[
            "Could not add package",
            "No se pudo añadir el paquete",
            "Не удалось добавить пакет",
            "Не вдалося додати пакет",
            "Impossible d’ajouter le paquet",
            "Paket konnte nicht hinzugefügt werden",
            "Não foi possível adicionar o pacote",
            "Nie udało się dodać pakietu",
            "Impossibile aggiungere il pacchetto",
            "Paket eklenemedi",
            "パッケージを追加できませんでした",
            "无法添加安装包",
        ],
        "error_avd_list" => &[
            "Could not get AVD list",
            "No se pudo obtener la lista de AVD",
            "Не удалось получить AVD",
            "Не вдалося отримати список AVD",
            "Impossible d’obtenir la liste AVD",
            "AVD-Liste konnte nicht abgerufen werden",
            "Não foi possível obter a lista de AVD",
            "Nie udało się pobrać listy AVD",
            "Impossibile ottenere l’elenco AVD",
            "AVD listesi alınamadı",
            "AVD 一覧を取得できませんでした",
            "无法获取 AVD 列表",
        ],
        "error_metadata" => &[
            "Package downloaded but metadata validation failed",
            "Paquete descargado, pero falló la validación de metadatos",
            "Пакет скачан, но метаданные не прошли проверку",
            "Пакет завантажено, але метадані не пройшли перевірку",
            "Paquet téléchargé, mais validation des métadonnées échouée",
            "Paket geladen, Metadatenprüfung fehlgeschlagen",
            "Pacote baixado, mas a validação dos metadados falhou",
            "Pakiet pobrano, ale weryfikacja metadanych nie powiodła się",
            "Pacchetto scaricato, ma la verifica dei metadati non è riuscita",
            "Paket indirildi ancak meta veriler doğrulanamadı",
            "パッケージをダウンロードしましたがメタデータ検証に失敗しました",
            "安装包已下载，但元数据验证失败",
        ],
        "error_mgba_installer" => &[
            "Installer downloaded but failed to open",
            "Instalador descargado, pero no se pudo abrir",
            "Установщик скачан, но не открылся",
            "Інсталятор завантажено, але він не відкрився",
            "Installateur téléchargé, mais impossible à ouvrir",
            "Installer geladen, konnte aber nicht geöffnet werden",
            "Instalador baixado, mas não foi possível abri-lo",
            "Instalator pobrano, ale nie udało się go otworzyć",
            "Installer scaricato, ma non è stato possibile aprirlo",
            "Yükleyici indirildi ancak açılamadı",
            "インストーラーをダウンロードしましたが開けませんでした",
            "安装程序已下载，但无法打开",
        ],
        "error_generic" => &[
            "Error",
            "Error",
            "Ошибка",
            "Помилка",
            "Erreur",
            "Fehler",
            "Erro",
            "Błąd",
            "Errore",
            "Hata",
            "エラー",
            "错误",
        ],
        "download_only" => &[
            "Downloading",
            "Descargando",
            "Скачивание",
            "Завантаження",
            "Téléchargement",
            "Wird heruntergeladen",
            "Baixando",
            "Pobieranie",
            "Download",
            "İndiriliyor",
            "ダウンロード中",
            "正在下载",
        ],
        _ => return "Unknown text",
    };
    values[i]
}

fn localize_message(language: Language, message: &str) -> String {
    if language == Language::Russian || message.is_empty() {
        return message.to_owned();
    }
    let key = match message {
        "Готов к запуску" => Some("status_ready"),
        "Открываю Google Play…" => Some("status_open_play"),
        "Установи Payback 2 в Google Play, затем нажми PLAY" => {
            Some("status_install_from_play")
        }
        "Google Play открыт в Android" => Some("status_play_open"),
        "Подготавливаю Android…" => Some("status_prepare_android"),
        "Android загружен, игра готова к запуску" => {
            Some("status_android_ready")
        }
        "Скачиваю mGBA…" => Some("status_download_mgba"),
        "Установщик mGBA открыт" => Some("status_mgba_open"),
        "Запуск Android Emulator…" => Some("status_android_launch"),
        "Payback 2 запущен" => Some("status_game_started"),
        "Эмулятор запущен" => Some("status_emulator_started"),
        "Сначала добавь пакет игры" => Some("status_need_package"),
        "Выбери исполняемый файл эмулятора" => {
            Some("status_choose_emulator")
        }
        "Выбери собственный файл Payback для этой платформы" => {
            Some("status_choose_game")
        }
        "Эта версия уже была добавлена" => Some("status_add_duplicate"),
        "Пакет добавлен в список версий" => Some("status_package_added"),
        "Список устройств обновлён" => Some("avd_refreshed"),
        "Проверенная сборка добавлена в версии" => {
            Some("status_verified_build")
        }
        "Загружаю Android Emulator…" => Some("status_android_boot"),
        "Жду загрузку Android…" => Some("status_android_wait"),
        "Устанавливаю APK-комплект…" => Some("status_install_apks"),
        "Запускаю Payback 2…" => Some("status_starting_game"),
        "Проверяю SHA-256…" => Some("status_checking_sha"),
        _ => None,
    };
    if let Some(key) = key {
        return tr(language, key).to_owned();
    }

    let prefixes = [
        ("Не удалось открыть Google Play: ", "error_open_play"),
        ("Не удалось подготовить Android: ", "error_prepare_android"),
        ("Не удалось скачать mGBA: ", "error_download_mgba"),
        (
            "Установщик скачан, но не открылся: ",
            "error_installer_open",
        ),
        ("Ошибка загрузки: ", "error_download"),
        ("Не удалось запустить: ", "error_launch"),
        ("Не удалось открыть эмулятор: ", "error_emulator_open"),
        ("Ошибка в аргументах: ", "error_arguments"),
        ("Не удалось добавить пакет: ", "error_add_package"),
        ("Не удалось получить AVD: ", "error_avd_list"),
        (
            "Пакет скачан, но метаданные не прошли проверку: ",
            "error_metadata",
        ),
        (
            "Файл скачан, SHA-256 совпал: ",
            "status_downloaded_verified",
        ),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = message.strip_prefix(prefix) {
            if detail
                .chars()
                .any(|ch| ('\u{0400}'..='\u{052f}').contains(&ch))
            {
                return tr(language, key).to_owned();
            }
            return format!("{}: {detail}", tr(language, key));
        }
    }

    if let Some(progress) = message.strip_prefix("mGBA: ") {
        return format!(
            "{}: {}",
            tr(language, "status_download_mgba"),
            progress.replace("МБ", "MB")
        );
    }
    if let Some(progress) = message.strip_prefix("Загрузка: ") {
        return format!(
            "{}: {}",
            tr(language, "download_only"),
            progress.replace("МБ", "MB")
        );
    }
    if message
        .chars()
        .any(|ch| ('\u{0400}'..='\u{052f}').contains(&ch))
    {
        tr(language, "error_generic").to_owned()
    } else {
        message.to_owned()
    }
}

struct GameTransition {
    to: Game,
    started: Instant,
    switched: bool,
}

impl Game {
    fn index(self) -> usize {
        match self {
            Self::Payback => 0,
            Self::Payback2 => 1,
            Self::Payback3 => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Library,
    Controls,
    Platforms,
    Updates,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetroPlatform {
    Amiga,
    Macintosh,
    GameBoyAdvance,
}

#[derive(Clone, Serialize, Deserialize)]
struct VersionEntry {
    label: String,
    version: String,
    #[serde(default)]
    version_code: String,
    #[serde(default = "default_package_format")]
    package_format: String,
    package_path: String,
    sha256: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct KeyBind {
    action: String,
    key: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    language: Language,
    ldplayer_console: String,
    game_resolution: u16,
    game_fullscreen: bool,
    versions: Vec<VersionEntry>,
    selected_version: usize,
    google_play_selected: Option<bool>,
    update_page: String,
    update_format: String,
    update_file_url: String,
    update_sha256: String,
    amiga_emulator: String,
    amiga_game_file: String,
    amiga_args: String,
    mac_emulator: String,
    mac_game_file: String,
    mac_args: String,
    gba_emulator: String,
    gba_game_file: String,
    gba_args: String,
    mouse_sensitivity: f32,
    invert_mouse_y: bool,
    binds: Vec<KeyBind>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: Language::default(),
            ldplayer_console: String::new(),
            game_resolution: 1366,
            game_fullscreen: true,
            versions: Vec::new(),
            selected_version: 0,
            google_play_selected: None,
            update_page: APKPURE_PAGE.into(),
            update_format: "xapk".into(),
            update_file_url: String::new(),
            update_sha256: String::new(),
            amiga_emulator: String::new(),
            amiga_game_file: String::new(),
            amiga_args: "-0 {game}".into(),
            mac_emulator: String::new(),
            mac_game_file: String::new(),
            mac_args: String::new(),
            gba_emulator: String::new(),
            gba_game_file: String::new(),
            gba_args: "{game}".into(),
            mouse_sensitivity: 1.0,
            invert_mouse_y: false,
            binds: vec![
                KeyBind {
                    action: "Вперёд / газ".into(),
                    key: "W".into(),
                },
                KeyBind {
                    action: "Назад / тормоз".into(),
                    key: "S".into(),
                },
                KeyBind {
                    action: "Влево".into(),
                    key: "A".into(),
                },
                KeyBind {
                    action: "Вправо".into(),
                    key: "D".into(),
                },
                KeyBind {
                    action: "Огонь".into(),
                    key: "ЛКМ".into(),
                },
                KeyBind {
                    action: "Прицел".into(),
                    key: "ПКМ".into(),
                },
                KeyBind {
                    action: "Ручной тормоз".into(),
                    key: "Пробел".into(),
                },
                KeyBind {
                    action: "Меню".into(),
                    key: "Esc".into(),
                },
            ],
        }
    }
}

impl Config {
    fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        let mut config: Self = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if !matches!(config.game_resolution, 1366 | 1600 | 1920 | 2560) {
            config.game_resolution = 1366;
        }
        if config.update_page == "https://apkpure.com/" {
            config.update_page = APKPURE_PAGE.into();
            config.update_format = "xapk".into();
        }
        if config.amiga_args.trim() == "{game}" {
            config.amiga_args = "-0 {game}".into();
        }
        if config.mac_args.trim() == "{game}" {
            config.mac_args.clear();
        }
        config
    }

    fn save(&self) {
        let Some(path) = config_path() else { return };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(tmp, path);
            }
        }
    }
}

fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|p| p.join("PaybackCollection").join("config.json"))
}

fn configure_language_font(ctx: &egui::Context, language: Language) {
    let mut fonts = egui::FontDefinitions::default();
    let font_path = match language {
        Language::Chinese => Path::new(r"C:\Windows\Fonts\msyh.ttc"),
        Language::Japanese => Path::new(r"C:\Windows\Fonts\YuGothM.ttc"),
        _ => Path::new(r"C:\Windows\Fonts\YuGothM.ttc"),
    };
    if let Ok(bytes) = fs::read(font_path) {
        fonts.font_data.insert(
            "launcher_locale_fallback".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.push("launcher_locale_fallback".into());
        }
    }
    ctx.set_fonts(fonts);
}

fn load_texture(cc: &eframe::CreationContext<'_>, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let decoded = image::load_from_memory(bytes)
        .expect("embedded launcher image is valid")
        .to_rgba8();
    let size = [decoded.width() as usize, decoded.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw());
    cc.egui_ctx
        .load_texture(name, color_image, egui::TextureOptions::LINEAR)
}

fn load_video_frames(bytes: &'static [u8]) -> Vec<Vec<u8>> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).expect("embedded background archive is valid");
    let mut frames = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut frame = archive
            .by_index(i)
            .expect("embedded background frame exists");
        let mut bytes = Vec::with_capacity(frame.size() as usize);
        frame
            .read_to_end(&mut bytes)
            .expect("embedded background frame is readable");
        frames.push(bytes);
    }
    frames
}

struct LauncherApp {
    config: Config,
    game: Game,
    shown_game: Game,
    transition: Option<GameTransition>,
    retro_platform: RetroPlatform,
    page: Page,
    status: Arc<Mutex<String>>,
    busy: Arc<AtomicBool>,
    version_picker: Option<usize>,
    notice: String,
    last_saved_config: String,
    game_logos: [egui::TextureHandle; 3],
    game_icons: [egui::TextureHandle; 3],
    video_frames: [Vec<Vec<u8>>; 3],
    video_texture: egui::TextureHandle,
    video_started: Instant,
    video_frame: usize,
    video_blurred: bool,
    download_completed: Arc<Mutex<Option<PathBuf>>>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgb(25, 26, 28);
        style.visuals.window_fill = PANEL;
        style.visuals.widgets.active.bg_fill = ACCENT;
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(194, 34, 34);
        style.spacing.item_spacing = Vec2::new(12.0, 10.0);
        cc.egui_ctx.set_style(style);
        let config = Config::load();
        configure_language_font(&cc.egui_ctx, config.language);
        let last_saved_config = serde_json::to_string(&config).unwrap_or_default();
        let version_picker = (!config.google_play_selected.unwrap_or(false))
            .then(|| {
                config
                    .selected_version
                    .min(config.versions.len().saturating_sub(1))
            })
            .filter(|&index| index < config.versions.len());
        let game_logos = [
            load_texture(
                cc,
                "payback1-logo",
                include_bytes!("../assets/payback1-logo.png"),
            ),
            load_texture(
                cc,
                "payback2-logo",
                include_bytes!("../assets/payback2-logo.png"),
            ),
            load_texture(
                cc,
                "payback3-logo",
                include_bytes!("../assets/payback3-logo.png"),
            ),
        ];
        let game_icons = [
            load_texture(
                cc,
                "game-icon-1",
                include_bytes!("../assets/game-icon-1.jpg"),
            ),
            load_texture(
                cc,
                "game-icon-2",
                include_bytes!("../assets/game-icon-2.jpg"),
            ),
            load_texture(
                cc,
                "game-icon-3",
                include_bytes!("../assets/game-icon-3.jpg"),
            ),
        ];
        let video_frames = [
            load_video_frames(include_bytes!("../assets/background-1.zip")),
            load_video_frames(include_bytes!("../assets/background-2.zip")),
            load_video_frames(include_bytes!("../assets/background-3.zip")),
        ];
        let video_texture = load_texture(cc, "video-background", &video_frames[1][0]);
        Self {
            config,
            game: Game::Payback2,
            shown_game: Game::Payback2,
            transition: None,
            retro_platform: RetroPlatform::Amiga,
            page: Page::Library,
            status: Arc::new(Mutex::new("Готов к запуску".into())),
            busy: Arc::new(AtomicBool::new(false)),
            version_picker,
            notice: String::new(),
            last_saved_config,
            game_logos,
            game_icons,
            video_frames,
            video_texture,
            video_started: Instant::now(),
            video_frame: usize::MAX,
            video_blurred: false,
            download_completed: Arc::new(Mutex::new(None)),
        }
    }

    fn update_video(&mut self, ctx: &egui::Context) {
        let blurred = self.page != Page::Library;
        let frames = &self.video_frames[self.shown_game.index()];
        if frames.is_empty() {
            return;
        }
        // Both pages read from the same clock/frame index; settings only
        // changes the texture treatment, never the clip's playback position.
        let frame = ((self.video_started.elapsed().as_secs_f32() * 24.0) as usize) % frames.len();
        if frame != self.video_frame || blurred != self.video_blurred {
            if let Ok(decoded) = image::load_from_memory(&frames[frame]) {
                let rgba = if blurred {
                    let small = decoded
                        .resize_exact(480, 361, image::imageops::FilterType::Triangle)
                        .to_rgba8();
                    image::imageops::blur(&small, 2.0)
                } else {
                    decoded.to_rgba8()
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                self.video_texture.set(image, egui::TextureOptions::LINEAR);
                self.video_frame = frame;
                self.video_blurred = blurred;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(35));
    }

    fn paint_video_background(&self, ui: &egui::Ui, darken: u8) {
        let screen = ui.max_rect();
        let size = self.video_texture.size_vec2();
        let target_aspect = screen.width() / screen.height().max(1.0);
        let image_aspect = size.x / size.y.max(1.0);
        let uv = if image_aspect < target_aspect {
            let visible = image_aspect / target_aspect;
            egui::Rect::from_min_max(
                egui::pos2(0.0, (1.0 - visible) * 0.5),
                egui::pos2(1.0, (1.0 + visible) * 0.5),
            )
        } else {
            let visible = target_aspect / image_aspect;
            egui::Rect::from_min_max(
                egui::pos2((1.0 - visible) * 0.5, 0.0),
                egui::pos2((1.0 + visible) * 0.5, 1.0),
            )
        };
        ui.painter()
            .image(self.video_texture.id(), screen, uv, Color32::WHITE);
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha(darken));
    }

    fn paint_branding(painter: &egui::Painter, origin: egui::Pos2) {
        painter.text(
            egui::pos2(origin.x, origin.y + 43.0),
            egui::Align2::LEFT_CENTER,
            "PAYBACK",
            FontId::proportional(27.0),
            Color32::WHITE,
        );
        painter.text(
            egui::pos2(origin.x + 2.0, origin.y + 65.0),
            egui::Align2::LEFT_CENTER,
            "C O L L E C T I O N",
            FontId::proportional(10.0),
            Color32::from_rgb(240, 73, 73),
        );
    }

    fn open_google_play(&self, ctx: egui::Context) {
        let config = self.config.clone();
        self.start_job(ctx, "Открываю Google Play…", move |status| {
            let result = (|| -> Result<()> {
                let target = GameEmulator::prepare(&config, Profile::GooglePlay, &status)?;
                target.open_google_sign_in()?;
                target.present("Google Play", false)
            })();
            match result {
                Ok(()) => set_status(&status, "Google Play открыт в Android"),
                Err(e) => set_status(&status, format!("Не удалось открыть Google Play: {e:#}")),
            }
        });
    }

    fn prepare_android(&self, ctx: egui::Context) {
        let config = self.config.clone();
        let profile = if self.version_picker.is_none() {
            Profile::GooglePlay
        } else {
            Profile::Local
        };
        self.start_job(ctx, "Подготавливаю Android…", move |status| {
            match GameEmulator::prepare(&config, profile, &status) {
                Ok(_) => set_status(&status, "Android загружен, игра готова к запуску"),
                Err(e) => set_status(&status, format!("Не удалось подготовить Android: {e:#}")),
            }
        });
    }

    fn render_console_library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut fade = 0.0_f32;
        if let Some(transition) = &mut self.transition {
            let progress = (transition.started.elapsed().as_secs_f32() / 0.72).min(1.0);
            if progress >= 0.5 && !transition.switched {
                self.shown_game = transition.to;
                self.video_started = Instant::now();
                self.video_frame = usize::MAX;
                transition.switched = true;
            }
            fade = (1.0 - (2.0 * progress - 1.0).abs()).powf(1.5);
            if progress >= 1.0 {
                self.transition = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        self.update_video(ctx);
        let screen = ui.max_rect();
        let painter = ui.painter().clone();
        self.paint_video_background(ui, 0);
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(167));
        painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(11, 16, 29, 60));
        if fade > 0.0 {
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha((255.0 * fade) as u8));
        }
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(screen.left(), screen.bottom() - 166.0),
                screen.max,
            ),
            0.0,
            Color32::from_black_alpha(110),
        );

        let left = screen.left() + 46.0;
        let top = screen.top();
        Self::paint_branding(&painter, egui::pos2(left, top));
        painter.line_segment(
            [
                egui::pos2(left, top + 84.0),
                egui::pos2(screen.right() - 45.0, top + 84.0),
            ],
            Stroke::new(1.0_f32, Color32::from_white_alpha(43)),
        );

        let account_rect = egui::Rect::from_min_size(
            egui::pos2(screen.right() - 201.0, top + 25.0),
            Vec2::new(106.0, 40.0),
        );
        if ui
            .put(
                account_rect,
                egui::Button::new(RichText::new("G  Google Play").size(12.0))
                    .fill(Color32::from_black_alpha(65))
                    .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(60))),
            )
            .clicked()
        {
            self.open_google_play(ctx.clone());
        }
        let settings_rect = egui::Rect::from_min_size(
            egui::pos2(screen.right() - 84.0, top + 25.0),
            Vec2::new(40.0, 40.0),
        );
        if ui
            .put(
                settings_rect,
                egui::Button::new(RichText::new("⚙").size(23.0))
                    .fill(Color32::from_black_alpha(65))
                    .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(60))),
            )
            .clicked()
        {
            self.page = Page::Controls;
        }

        let mut x = left;
        let mut picked = None;
        for game in [Game::Payback, Game::Payback2, Game::Payback3] {
            let index = game.index();
            let selected = self.game == game;
            let expansion = ctx.animate_bool_with_time_and_easing(
                egui::Id::new(("game_tile", index)),
                selected,
                0.38,
                egui::emath::easing::cubic_in_out,
            );
            let edge = 86.0 + 34.0 * expansion;
            let rect = egui::Rect::from_min_size(egui::pos2(x, top + 116.0), Vec2::splat(edge));
            let glow = rect.expand(5.0 * expansion);
            if selected {
                painter.rect_filled(glow, 17.0, Color32::from_white_alpha(32));
                painter.rect_stroke(
                    glow,
                    17.0,
                    Stroke::new(2.0_f32, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            painter.rect_filled(rect, 15.0, Color32::from_rgb(24, 27, 35));
            let response = ui.put(
                rect.shrink(2.0),
                egui::Image::new((self.game_icons[index].id(), rect.shrink(2.0).size()))
                    .corner_radius(13.0)
                    .sense(egui::Sense::click()),
            );
            painter.rect_stroke(
                rect,
                15.0,
                Stroke::new(
                    1.0_f32,
                    Color32::from_white_alpha(if selected { 160 } else { 42 }),
                ),
                egui::StrokeKind::Inside,
            );
            if response.clicked() && game != self.game {
                picked = Some(game);
            }
            x += edge + 25.0;
        }
        if let Some(game) = picked {
            self.game = game;
            self.transition = Some(GameTransition {
                to: game,
                started: Instant::now(),
                switched: false,
            });
            self.notice.clear();
        }

        let index = self.shown_game.index();
        let logo = &self.game_logos[index];
        let source_size = logo.size_vec2();
        // The three supplied logo canvases are all 1280×294 and share the
        // same internal alignment. Keep one fixed display box so they swap
        // without changing size or apparent position. Payback 2 has 100 px
        // of transparent canvas on its left, so offset the shared canvas by
        // that amount at display scale to align the visible logo with text.
        let logo_width = 520.0;
        let logo_height = logo_width * source_size.y / source_size.x;
        let logo_left_inset = logo_width * 100.0 / source_size.x;
        let logo_rect = egui::Rect::from_center_size(
            egui::pos2(left + 2.0 - logo_left_inset + logo_width * 0.5, top + 382.0),
            Vec2::new(logo_width, logo_height),
        );
        painter.image(
            logo.id(),
            logo_rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::from_white_alpha((255.0 * (1.0 - fade)) as u8),
        );
        let language = self.config.language;
        let description = match self.shown_game {
            Game::Payback => tr(language, "retro_description"),
            Game::Payback2 => tr(language, "android_description"),
            Game::Payback3 => tr(language, "next_chapter"),
        };
        painter.text(
            egui::pos2(left + 2.0, top + 449.0),
            egui::Align2::LEFT_CENTER,
            description,
            FontId::proportional(16.0),
            Color32::from_white_alpha(204),
        );
        let detail = match self.shown_game {
            Game::Payback => tr(language, "retro_detail"),
            Game::Payback2 => tr(language, "android_detail"),
            Game::Payback3 => tr(language, "coming_detail"),
        };
        painter.text(
            egui::pos2(left + 2.0, top + 480.0),
            egui::Align2::LEFT_CENTER,
            detail,
            FontId::proportional(12.0),
            Color32::from_white_alpha(143),
        );

        let footer_top = screen.bottom() - 143.0;
        painter.line_segment(
            [
                egui::pos2(left, footer_top),
                egui::pos2(screen.right() - 45.0, footer_top),
            ],
            Stroke::new(1.0_f32, Color32::from_white_alpha(52)),
        );
        let busy = self.busy.load(Ordering::Relaxed);
        painter.text(
            egui::pos2(left, footer_top + 29.0),
            egui::Align2::LEFT_CENTER,
            if busy {
                tr(language, "working")
            } else {
                tr(language, "ready")
            },
            FontId::proportional(11.0),
            Color32::from_white_alpha(140),
        );
        let bar_rect =
            egui::Rect::from_min_size(egui::pos2(left, footer_top + 46.0), Vec2::new(361.0, 3.0));
        painter.rect_filled(bar_rect, 2.0, Color32::from_white_alpha(40));
        if busy {
            let phase = (ctx.input(|i| i.time) as f32 * 0.8).fract();
            painter.rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(bar_rect.left() + phase * 270.0, bar_rect.top()),
                    Vec2::new(91.0, 3.0),
                ),
                2.0,
                ACCENT,
            );
        } else {
            painter.rect_filled(bar_rect, 2.0, Color32::from_rgb(112, 190, 149));
        }
        painter.text(
            egui::pos2(left, footer_top + 71.0),
            egui::Align2::LEFT_CENTER,
            self.status(),
            FontId::proportional(11.0),
            Color32::from_white_alpha(157),
        );
        if !self.notice.is_empty() {
            let notice = localize_message(self.config.language, &self.notice);
            painter.text(
                egui::pos2(left, footer_top + 91.0),
                egui::Align2::LEFT_CENTER,
                notice,
                FontId::proportional(11.0),
                Color32::from_rgb(245, 180, 180),
            );
        }

        let play_rect = egui::Rect::from_min_size(
            egui::pos2(screen.right() - 249.0, footer_top + 38.0),
            Vec2::new(204.0, 56.0),
        );
        match self.game {
            Game::Payback2 => {
                if self.config.versions.is_empty() {
                    if ui
                        .put(
                            play_rect,
                            egui::Button::new(
                                RichText::new(tr(language, "add_package"))
                                    .size(15.0)
                                    .strong(),
                            )
                            .fill(ACCENT)
                            .corner_radius(10.0),
                        )
                        .clicked()
                    {
                        self.import_package();
                    }
                } else if ui
                    .put(
                        play_rect,
                        egui::Button::new(
                            RichText::new(tr(language, "playing")).size(17.0).strong(),
                        )
                        .fill(ACCENT)
                        .corner_radius(10.0),
                    )
                    .clicked()
                {
                    self.launch_android(ctx.clone());
                }
                {
                    let version_rect = egui::Rect::from_min_size(
                        egui::pos2(screen.right() - 468.0, footer_top + 49.0),
                        Vec2::new(205.0, 36.0),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(version_rect), |ui| {
                        let current = self
                            .version_picker
                            .and_then(|index| self.config.versions.get(index))
                            .map(|v| format!("{} {}", tr(language, "version_prefix"), v.version))
                            .unwrap_or_else(|| "Google Play".into());
                        let mirror = self.config.update_page == APKMIRROR_PAGE;
                        let source = if mirror { "APKMirror" } else { "APKPure" };
                        egui::ComboBox::from_id_salt("home_version_picker")
                            .width(185.0)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(&mut self.version_picker, None, "Google Play")
                                    .clicked()
                                {
                                    ui.close_menu();
                                }
                                ui.separator();
                                ui.strong(tr(language, "added_versions"));
                                if ui.button("+ APK / XAPK / APKM").clicked() {
                                    self.import_package();
                                    ui.close_menu();
                                }
                                for (i, version) in self.config.versions.iter().enumerate() {
                                    if ui
                                        .selectable_value(
                                            &mut self.version_picker,
                                            Some(i),
                                            format!("{} · {}", version.version, version.label),
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                ui.strong(source);
                                for version in SOURCE_VERSIONS {
                                    ui.horizontal(|ui| {
                                        if !mirror {
                                            if let Some((url, hash)) = apkpure_download(version) {
                                                if ui
                                                    .add_enabled(!busy, egui::Button::new(*version))
                                                    .on_hover_text(tr(language, "download_verify"))
                                                    .clicked()
                                                {
                                                    self.download_version(
                                                        ctx.clone(),
                                                        url.into(),
                                                        hash.into(),
                                                        "xapk".into(),
                                                    );
                                                    ui.close_menu();
                                                }
                                            } else {
                                                ui.label(*version);
                                            }
                                        } else {
                                            ui.label(*version);
                                        }
                                        if ui
                                            .small_button("↗")
                                            .on_hover_text(tr(language, "open"))
                                            .clicked()
                                        {
                                            if let Err(error) =
                                                open::that(release_page(mirror, version))
                                            {
                                                self.notice = error.to_string();
                                            }
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                    });
                }
            }
            Game::Payback => {
                if ui
                    .put(
                        play_rect,
                        egui::Button::new(
                            RichText::new(tr(language, "playing")).size(17.0).strong(),
                        )
                        .fill(ACCENT)
                        .corner_radius(10.0),
                    )
                    .clicked()
                {
                    self.launch_external(self.retro_platform);
                }
                let amiga_rect = egui::Rect::from_min_size(
                    egui::pos2(screen.right() - 464.0, footer_top + 48.0),
                    Vec2::new(62.0, 36.0),
                );
                let mac_rect = amiga_rect.translate(Vec2::new(68.0, 0.0));
                let gba_rect = amiga_rect.translate(Vec2::new(136.0, 0.0));
                if ui
                    .put(
                        amiga_rect,
                        egui::Button::new("Amiga")
                            .selected(self.retro_platform == RetroPlatform::Amiga),
                    )
                    .clicked()
                {
                    self.retro_platform = RetroPlatform::Amiga;
                }
                if ui
                    .put(
                        mac_rect,
                        egui::Button::new("Mac")
                            .selected(self.retro_platform == RetroPlatform::Macintosh),
                    )
                    .clicked()
                {
                    self.retro_platform = RetroPlatform::Macintosh;
                }
                if ui
                    .put(
                        gba_rect,
                        egui::Button::new("GBA")
                            .selected(self.retro_platform == RetroPlatform::GameBoyAdvance),
                    )
                    .clicked()
                {
                    self.retro_platform = RetroPlatform::GameBoyAdvance;
                }
            }
            Game::Payback3 => {
                ui.put(
                    play_rect,
                    egui::Button::new(RichText::new(tr(language, "soon")).size(16.0).strong())
                        .fill(Color32::from_rgb(65, 68, 75))
                        .corner_radius(10.0),
                );
            }
        }
    }

    fn status(&self) -> String {
        let raw = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        localize_message(self.config.language, &raw)
    }

    fn set_status(&self, value: impl Into<String>) {
        if let Ok(mut s) = self.status.lock() {
            *s = value.into();
        }
    }

    fn start_job<F>(&self, ctx: egui::Context, label: &'static str, job: F)
    where
        F: FnOnce(Arc<Mutex<String>>) + Send + 'static,
    {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(mut s) = self.status.lock() {
            *s = label.into();
        }
        let status = self.status.clone();
        let busy = self.busy.clone();
        thread::spawn(move || {
            job(status.clone());
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    fn import_package(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Android package", &["apk", "xapk", "apkm"])
            .pick_file()
        else {
            return;
        };
        match describe_package(&path) {
            Ok(entry) => {
                if let Some(index) = self
                    .config
                    .versions
                    .iter()
                    .position(|v| v.sha256 == entry.sha256)
                {
                    self.config.versions[index] = entry;
                    self.version_picker = Some(index);
                    self.notice = "Эта версия уже была добавлена".into();
                } else {
                    self.config.versions.push(entry);
                    self.version_picker = Some(self.config.versions.len() - 1);
                    self.notice = "Пакет добавлен в список версий".into();
                }
                self.save_version_selection();
            }
            Err(e) => self.notice = format!("Не удалось добавить пакет: {e:#}"),
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.update_video(ctx);
        let screen = ui.max_rect();
        self.paint_video_background(ui, 198);
        Self::paint_branding(ui.painter(), egui::pos2(screen.left() + 46.0, screen.top()));
        let mut content_ui =
            ui.new_child(egui::UiBuilder::new().max_rect(screen.shrink2(Vec2::new(42.0, 18.0))));
        let ui = &mut content_ui;
        ui.add_space(13.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_sized(
                        [142.0, 38.0],
                        egui::Button::new(tr(self.config.language, "back_games"))
                            .fill(Color32::from_rgb(32, 38, 49))
                            .corner_radius(10.0),
                    )
                    .clicked()
                {
                    self.page = Page::Library;
                }
            });
        });
        ui.add_space(26.0);
        ui.label(
            RichText::new(tr(self.config.language, "settings"))
                .size(31.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.label(
            RichText::new(tr(self.config.language, "settings_subtitle"))
                .size(13.0)
                .color(MUTED),
        );
        ui.add_space(12.0);
        let previous_language = self.config.language;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(self.config.language, "language_label")).color(MUTED));
            egui::ComboBox::from_id_salt("launcher_language")
                .selected_text(self.config.language.label())
                .show_ui(ui, |ui| {
                    for language in Language::ALL {
                        ui.selectable_value(&mut self.config.language, language, language.label());
                    }
                });
        });
        if previous_language != self.config.language {
            configure_language_font(ctx, self.config.language);
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            for (page, title) in [
                (Page::Controls, tr(self.config.language, "screen")),
                (Page::Platforms, tr(self.config.language, "platforms_tab")),
                (Page::Updates, tr(self.config.language, "updates_tab")),
            ] {
                let selected = self.page == page;
                if ui
                    .add_sized(
                        [170.0, 39.0],
                        egui::Button::new(RichText::new(title).size(13.0))
                            .fill(if selected {
                                Color32::from_rgb(88, 34, 41)
                            } else {
                                Color32::from_rgb(27, 32, 42)
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if selected {
                                    ACCENT
                                } else {
                                    Color32::from_rgb(64, 69, 78)
                                },
                            ))
                            .corner_radius(9.0),
                    )
                    .clicked()
                {
                    self.page = page;
                }
            }
        });
        ui.add_space(18.0);
        ui.separator();
        ui.add_space(13.0);
        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((screen.width() - 84.0).max(620.0));
                match self.page {
                    Page::Controls => self.render_controls(ui, self.config.language),
                    Page::Platforms => self.render_platforms(ui, self.config.language),
                    Page::Updates => self.render_updates(ui, ctx, self.config.language),
                    Page::Library => {}
                }
                ui.add_space(20.0);
            });
    }

    fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(57, 58, 62)))
            .inner_margin(16.0)
            .corner_radius(14.0)
            .show(ui, add_contents);
    }

    fn render_controls(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.label(
            RichText::new(tr(language, "control_title"))
                .size(27.0)
                .strong(),
        );
        {
            Self::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr(language, "resolution"));
                    egui::ComboBox::from_id_salt("game_resolution")
                        .selected_text(format!(
                            "{} × {}",
                            self.config.game_resolution,
                            self.config.game_resolution * 9 / 16
                        ))
                        .show_ui(ui, |ui| {
                            for width in [1366, 1600, 1920, 2560] {
                                ui.selectable_value(
                                    &mut self.config.game_resolution,
                                    width,
                                    format!("{width} × {}", width * 9 / 16),
                                );
                            }
                        });
                });
                ui.checkbox(&mut self.config.game_fullscreen, tr(language, "fullscreen"));
                if ui
                    .button(if language == Language::Russian {
                        "Настройка клавиш в LDPlayer"
                    } else {
                        "LDPlayer keyboard mapping"
                    })
                    .clicked()
                {
                    let _ = open::that(
                        "https://www.ldplayer.net/support/introduction-to-keyboard-mapping.html",
                    );
                }
            });
            ui.add_space(12.0);
        }
        ui.label(RichText::new(tr(language, "control_note")).color(MUTED));
        ui.add_space(18.0);
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(language, "action"))
                        .size(10.0)
                        .strong()
                        .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(tr(language, "key_button"))
                            .size(10.0)
                            .strong()
                            .color(MUTED),
                    );
                });
            });
            ui.separator();
            for (index, binding) in self.config.binds.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let action = match index {
                        0 => tr(language, "bind_forward"),
                        1 => tr(language, "bind_back"),
                        2 => tr(language, "bind_left"),
                        3 => tr(language, "bind_right"),
                        4 => tr(language, "bind_fire"),
                        5 => tr(language, "bind_aim"),
                        6 => tr(language, "bind_handbrake"),
                        7 => tr(language, "bind_menu"),
                        _ => binding.action.as_str(),
                    };
                    ui.label(action);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_sized(
                            [150.0, 28.0],
                            egui::TextEdit::singleline(&mut binding.key)
                                .horizontal_align(egui::Align::Center),
                        );
                    });
                });
            }
        });
        ui.add_space(14.0);
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr(language, "mouse_sensitivity"));
                ui.add(
                    egui::Slider::new(&mut self.config.mouse_sensitivity, 0.25..=3.0).step_by(0.05),
                );
            });
            ui.checkbox(&mut self.config.invert_mouse_y, tr(language, "invert_y"));
        });
    }

    fn render_platforms(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.label(
            RichText::new(tr(language, "paths_title"))
                .size(27.0)
                .strong(),
        );
        ui.label(RichText::new(tr(language, "paths_note")).color(MUTED));
        ui.add_space(16.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new("ANDROID · PAYBACK 2")
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(8.0);
            ui.label(if language == Language::Russian {
                "Отдельный профиль Payback Collection в LDPlayer 9. При первом запуске лаунчер загрузит официальный установщик."
            } else {
                "Dedicated Payback Collection profile in LDPlayer 9. The launcher downloads the official installer on first use."
            });
            ui.horizontal(|ui| {
                ui.label("ldconsole.exe");
                ui.text_edit_singleline(&mut self.config.ldplayer_console);
                if ui.button(tr(language, "choose")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ldconsole.exe", &["exe"])
                        .pick_file()
                    {
                        self.config.ldplayer_console = path.display().to_string();
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.busy.load(Ordering::Relaxed),
                    egui::Button::new(tr(language, "prepare_android")),
                )
                .clicked()
            {
                self.prepare_android(ui.ctx().clone());
            }
            ui.label(RichText::new(self.status()).size(11.0).color(MUTED));
        });
        ui.add_space(12.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new("PAYBACK · AMIGA")
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(6.0);
            path_field(
                ui,
                tr(language, "emulator"),
                &mut self.config.amiga_emulator,
                Some(tr(language, "choose")),
                language,
            );
            path_field(
                ui,
                tr(language, "game_file"),
                &mut self.config.amiga_game_file,
                Some(tr(language, "choose")),
                language,
            );
            ui.horizontal(|ui| {
                ui.label(tr(language, "arguments"));
                ui.text_edit_singleline(&mut self.config.amiga_args);
            });
            ui.label(
                RichText::new(tr(language, "amiga_note"))
                    .size(11.0)
                    .color(MUTED),
            );
            if ui.button(tr(language, "winuae_link")).clicked() {
                let _ = open::that("https://www.winuae.net/");
            }
        });
        ui.add_space(12.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new("PAYBACK · MACINTOSH")
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(6.0);
            path_field(
                ui,
                tr(language, "emulator"),
                &mut self.config.mac_emulator,
                Some(tr(language, "choose")),
                language,
            );
            path_field(
                ui,
                tr(language, "game_file"),
                &mut self.config.mac_game_file,
                Some(tr(language, "choose")),
                language,
            );
            ui.horizontal(|ui| {
                ui.label(tr(language, "arguments"));
                ui.text_edit_singleline(&mut self.config.mac_args);
            });
            ui.label(
                RichText::new(tr(language, "mac_note"))
                    .size(11.0)
                    .color(MUTED),
            );
            if ui.button(tr(language, "sheepshaver_link")).clicked() {
                let _ = open::that("https://www.emaculation.com/doku.php/sheepshaver_setup");
            }
        });
        ui.add_space(12.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new("PAYBACK · GAME BOY ADVANCE")
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(6.0);
            path_field(
                ui,
                tr(language, "emulator"),
                &mut self.config.gba_emulator,
                Some(tr(language, "choose")),
                language,
            );
            path_field(
                ui,
                tr(language, "game_file"),
                &mut self.config.gba_game_file,
                Some(tr(language, "choose")),
                language,
            );
            ui.horizontal(|ui| {
                ui.label(tr(language, "arguments"));
                ui.text_edit_singleline(&mut self.config.gba_args);
            });
            if ui.button(tr(language, "download")).clicked() {
                self.start_job(ui.ctx().clone(), "Скачиваю mGBA…", move |status| {
                    match download_mgba_installer(&status) {
                        Ok(path) => match Command::new(&path).spawn() {
                            Ok(_) => set_status(&status, "Установщик mGBA открыт"),
                            Err(e) => set_status(
                                &status,
                                format!("Установщик скачан, но не открылся: {e}"),
                            ),
                        },
                        Err(e) => set_status(&status, format!("Не удалось скачать mGBA: {e:#}")),
                    }
                });
            }
            ui.label(
                RichText::new(tr(language, "gba_rom_note"))
                    .size(11.0)
                    .color(MUTED),
            );
        });
        ui.label(RichText::new(self.status()).size(12.0).color(MUTED));
        if !self.notice.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(localize_message(language, &self.notice)).color(MUTED));
        }
    }

    fn render_updates(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, language: Language) {
        ui.label(
            RichText::new(tr(language, "versions_title"))
                .size(27.0)
                .strong(),
        );
        ui.label(RichText::new(tr(language, "versions_note")).color(MUTED));
        ui.add_space(16.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new(tr(language, "added_versions"))
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            if self.config.versions.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(tr(language, "no_versions")).color(MUTED));
            }
            let mut remove = None;
            for (i, version) in self.config.versions.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.version_picker,
                        Some(i),
                        format!("{}  ·  {}", version.version, version.label),
                    );
                    if ui.small_button(tr(language, "show_file")).clicked() {
                        let _ = open::that(
                            Path::new(&version.package_path)
                                .parent()
                                .unwrap_or(Path::new(".")),
                        );
                    }
                    if ui.small_button(tr(language, "remove")).clicked() {
                        remove = Some(i);
                    }
                });
                ui.label(RichText::new(&version.package_path).size(10.0).color(MUTED));
            }
            if let Some(i) = remove {
                self.config.versions.remove(i);
                self.version_picker = match self.version_picker {
                    Some(index) if index == i => None,
                    Some(index) if index > i => Some(index - 1),
                    selection => selection,
                };
            }
            ui.add_space(10.0);
            if ui.button(tr(language, "import_packages")).clicked() {
                self.import_package();
            }
        });
        ui.add_space(12.0);
        Self::card(ui, |ui| {
            ui.label(
                RichText::new(tr(language, "update_source"))
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.config.update_page == APKPURE_PAGE, "APKPure · XAPK")
                    .clicked()
                {
                    self.config.update_page = APKPURE_PAGE.into();
                    self.config.update_format = "xapk".into();
                }
                if ui
                    .selectable_label(
                        self.config.update_page == APKMIRROR_PAGE,
                        "APKMirror · APKM",
                    )
                    .clicked()
                {
                    self.config.update_page = APKMIRROR_PAGE.into();
                    self.config.update_format = "apkm".into();
                }
            });
            ui.label(
                RichText::new(tr(language, "supported_formats"))
                    .size(11.0)
                    .color(MUTED),
            );
            ui.horizontal(|ui| {
                ui.label(tr(language, "website"));
                ui.label(&self.config.update_page);
                if ui.button(tr(language, "open")).clicked() {
                    if self.config.update_page.starts_with("https://") {
                        let _ = open::that(&self.config.update_page);
                    } else {
                        self.notice = tr(language, "https_only").into();
                    }
                }
            });
            ui.label(
                RichText::new(tr(language, "source_page_note"))
                    .size(11.0)
                    .color(MUTED),
            );
            ui.add_space(7.0);
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{}{}",
                    tr(language, "direct_link"),
                    self.config.update_format
                ));
                ui.text_edit_singleline(&mut self.config.update_file_url);
                egui::ComboBox::from_id_salt("remote_file_format")
                    .selected_text(&self.config.update_format)
                    .show_ui(ui, |ui| {
                        for format in ["apk", "xapk", "apkm"] {
                            ui.selectable_value(
                                &mut self.config.update_format,
                                format.into(),
                                format,
                            );
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(tr(language, "expected_sha"));
                ui.text_edit_singleline(&mut self.config.update_sha256);
            });
            if ui
                .add_enabled(
                    !self.busy.load(Ordering::Relaxed),
                    egui::Button::new(tr(language, "download_verify")),
                )
                .clicked()
            {
                self.download_version(
                    ctx.clone(),
                    self.config.update_file_url.clone(),
                    self.config.update_sha256.clone(),
                    self.config.update_format.clone(),
                );
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(self.status())
                    .size(12.0)
                    .color(Color32::WHITE),
            );
            ui.label(
                RichText::new(tr(language, "verify_install_note"))
                    .size(11.0)
                    .color(MUTED),
            );
        });
    }

    fn download_version(&self, ctx: egui::Context, url: String, hash: String, format: String) {
        let completed = self.download_completed.clone();
        self.start_job(
            ctx,
            "Загрузка: 0 МБ",
            move |status| match download_verified(&url, &hash, &format, &status) {
                Ok(path) => {
                    let message = format!("Файл скачан, SHA-256 совпал: {}", path.display());
                    if let Ok(mut done) = completed.lock() {
                        *done = Some(path);
                    }
                    set_status(&status, message);
                }
                Err(error) => set_status(&status, format!("Ошибка загрузки: {error:#}")),
            },
        );
    }

    fn launch_android(&self, ctx: egui::Context) {
        let entry = self
            .version_picker
            .and_then(|index| self.config.versions.get(index))
            .cloned();
        let config = self.config.clone();
        self.start_job(ctx, "Запуск Android Emulator…", move |status| {
            let result = if let Some(entry) = entry {
                launch_android_package(&config, &entry, &status).map(|()| true)
            } else {
                launch_google_play_release(&config, &status)
            };
            match result {
                Ok(false) => set_status(
                    &status,
                    "Установи Payback 2 в Google Play, затем нажми PLAY",
                ),
                Ok(true) => set_status(&status, "Payback 2 запущен"),
                Err(e) => set_status(&status, format!("Не удалось запустить: {e:#}")),
            }
        });
    }

    fn sync_version_selection(&mut self) {
        self.config.google_play_selected = Some(self.version_picker.is_none());
        if let Some(index) = self.version_picker {
            self.config.selected_version = index;
        }
    }

    fn save_version_selection(&mut self) {
        self.sync_version_selection();
        self.config.save();
    }

    fn launch_external(&self, platform: RetroPlatform) {
        let (program, game_file, args) = match platform {
            RetroPlatform::Amiga => (
                &self.config.amiga_emulator,
                &self.config.amiga_game_file,
                &self.config.amiga_args,
            ),
            RetroPlatform::Macintosh => (
                &self.config.mac_emulator,
                &self.config.mac_game_file,
                &self.config.mac_args,
            ),
            RetroPlatform::GameBoyAdvance => (
                &self.config.gba_emulator,
                &self.config.gba_game_file,
                &self.config.gba_args,
            ),
        };
        if program.trim().is_empty() {
            self.set_status("Выбери исполняемый файл эмулятора");
            return;
        }
        if game_file.trim().is_empty() {
            self.set_status("Выбери собственный файл Payback для этой платформы");
            return;
        }
        let args = match shell_words::split(args) {
            Ok(a) => a,
            Err(e) => {
                self.set_status(format!("Ошибка в аргументах: {e}"));
                return;
            }
        };
        let replaced: Vec<String> = args
            .iter()
            .map(|a| a.replace("{game}", game_file))
            .collect();
        match Command::new(program).args(replaced).spawn() {
            Ok(_) => self.set_status("Эмулятор запущен"),
            Err(e) => self.set_status(format!("Не удалось открыть эмулятор: {e}")),
        }
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.page == Page::Library {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(Color32::from_rgb(15, 17, 22))
                        .inner_margin(0.0),
                )
                .show(ctx, |ui| {
                    self.render_console_library(ui, ctx);
                });
        } else {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(Color32::from_rgb(15, 19, 27))
                        .inner_margin(0.0),
                )
                .show(ctx, |ui| {
                    self.render_settings(ui, ctx);
                });
        }
        let downloaded = self
            .download_completed
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(path) = downloaded {
            match describe_package(&path) {
                Ok(entry) => {
                    if let Some(index) = self
                        .config
                        .versions
                        .iter()
                        .position(|v| v.sha256 == entry.sha256)
                    {
                        self.config.versions[index].package_path = entry.package_path;
                        self.config.versions[index].package_format = entry.package_format;
                        self.version_picker = Some(index);
                        self.notice = "Эта версия уже была добавлена".into();
                    } else {
                        self.config.versions.push(entry);
                        self.version_picker = Some(self.config.versions.len() - 1);
                        self.notice = "Проверенная сборка добавлена в версии".into();
                    }
                    self.save_version_selection();
                }
                Err(e) => self.set_status(format!(
                    "Пакет скачан, но метаданные не прошли проверку: {e:#}"
                )),
            }
        }
        self.sync_version_selection();
        let snapshot = serde_json::to_string(&self.config).unwrap_or_default();
        if snapshot != self.last_saved_config {
            self.config.save();
            self.last_saved_config = snapshot;
        }
        if self.busy.load(Ordering::Relaxed) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

fn path_field(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    browse: Option<&str>,
    language: Language,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add_sized(
            [(ui.available_width() - 90.0).max(80.0), 28.0],
            egui::TextEdit::singleline(value),
        );
        if let Some(text) = browse {
            if ui.button(text).clicked() {
                let mut dialog = rfd::FileDialog::new();
                if label == tr(language, "emulator") {
                    dialog = dialog.add_filter(tr(language, "apps_filter"), &["exe", "app"]);
                } else {
                    dialog = dialog.add_filter(
                        tr(language, "games_filter"),
                        &[
                            "adf", "adz", "dms", "hdf", "iso", "img", "zip", "rom", "gba", "bin",
                            "cue", "dmg", "app",
                        ],
                    );
                }
                if let Some(path) = dialog.pick_file() {
                    *value = path.display().to_string();
                }
            }
        }
    });
}

fn set_status(status: &Arc<Mutex<String>>, message: impl Into<String>) {
    if let Ok(mut s) = status.lock() {
        *s = message.into();
    }
}

fn sha256_path(path: &Path) -> Result<String> {
    let mut file =
        File::open(path).with_context(|| format!("не удалось открыть {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn describe_package(path: &Path) -> Result<VersionEntry> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if extension == "apk" {
        let apk = apk_info::Apk::new(path)?;
        if apk.get_package_name().as_deref() != Some(PACKAGE_NAME)
            || apk
                .get_attribute_value("manifest", "split")
                .is_some_and(|split| !split.is_empty())
        {
            bail!("Select a standalone Payback 2 APK or the complete XAPK/APKM.");
        }
        let version_code = apk.get_version_code().context("APK has no version code")?;
        return Ok(VersionEntry {
            label: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            version: apk
                .get_version_name()
                .unwrap_or_else(|| version_code.clone()),
            version_code,
            package_format: extension,
            package_path: path.display().to_string(),
            sha256: sha256_path(path)?,
        });
    }
    if extension != "xapk" {
        if extension != "apkm" {
            bail!("выбери файл .xapk или .apkm");
        }
    }
    let (version, version_code) = {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file).context("файл не похож на XAPK/APKM ZIP")?;
        let metadata_name = if extension == "xapk" {
            "manifest.json"
        } else {
            "info.json"
        };
        let mut manifest = archive
            .by_name(metadata_name)
            .with_context(|| format!("в пакете нет {metadata_name}"))?;
        let mut content = String::new();
        manifest.read_to_string(&mut content)?;
        let data: serde_json::Value = serde_json::from_str(&content)?;
        let package_field = if extension == "xapk" {
            "package_name"
        } else {
            "pname"
        };
        let version_field = if extension == "xapk" {
            "version_code"
        } else {
            "versioncode"
        };
        let package = data
            .get(package_field)
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if package != PACKAGE_NAME {
            bail!("пакет {} не совпадает с Payback 2", package);
        }
        (
            data.get(if extension == "xapk" {
                "version_name"
            } else {
                "release_version"
            })
            .and_then(|x| x.as_str())
            .unwrap_or("неизвестно")
            .to_owned(),
            data.get(version_field)
                .and_then(|x| x.as_str())
                .map(str::to_owned)
                .or_else(|| {
                    data.get(version_field)
                        .and_then(|x| x.as_i64())
                        .map(|x| x.to_string())
                })
                .unwrap_or_default(),
        )
    };
    let digest = sha256_path(path)?;
    Ok(VersionEntry {
        label: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string(),
        version,
        version_code,
        package_format: extension,
        package_path: path.display().to_string(),
        sha256: digest,
    })
}

fn install_package_bundle(
    target: &GameEmulator,
    package: &Path,
    status: &Arc<Mutex<String>>,
) -> Result<()> {
    let stage = tempfile::tempdir()?;
    let mut split_paths = Vec::new();
    if package
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))
    {
        split_paths.push(package.to_owned());
    } else {
        let mut archive = ZipArchive::new(File::open(package)?)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            if !entry.name().to_ascii_lowercase().ends_with(".apk") {
                continue;
            }
            if entry.size() > 512 * 1024 * 1024
                || split_paths
                    .iter()
                    .map(|p: &PathBuf| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
                    .sum::<u64>()
                    + entry.size()
                    > 1024 * 1024 * 1024
            {
                bail!("размер APK-комплекта превышает безопасный предел 1 ГБ");
            }
            let target = stage.path().join(format!("{i}.apk"));
            let mut out = File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
            split_paths.push(target);
        }
    }
    if split_paths.is_empty() {
        bail!("в XAPK не найдено APK-файлов");
    }
    set_status(status, "Устанавливаю APK-комплект…");
    target.install_packages(&split_paths)?;
    set_status(status, "Запускаю Payback 2…");
    if !target.open_game()? {
        bail!(
            "This imported build opened Google Play. Select Google Play in the launcher to install the store edition."
        );
    }
    Ok(())
}

fn launch_android_package(
    config: &Config,
    entry: &VersionEntry,
    status: &Arc<Mutex<String>>,
) -> Result<()> {
    let path = Path::new(&entry.package_path);
    if !path.is_file() {
        bail!("XAPK не найден: {}", path.display());
    }
    let current_hash = sha256_path(path)?;
    if current_hash != entry.sha256 {
        bail!("SHA-256 файла изменился после импорта; добавь пакет заново");
    }
    let target = GameEmulator::prepare(config, Profile::Local, status)?;
    install_package_bundle(&target, path, status)?;
    target.present("Payback 2", config.game_fullscreen)
}

fn launch_google_play_release(config: &Config, status: &Arc<Mutex<String>>) -> Result<bool> {
    let target = GameEmulator::prepare(config, Profile::GooglePlay, status)?;
    if !target.has_play_release()? {
        target.open_store()?;
        target.present("Google Play", false)?;
        return Ok(false);
    }
    set_status(status, "Запускаю Payback 2…");
    if !target.open_game()? {
        target.present("Google Play", false)?;
        return Ok(false);
    }
    target.present("Payback 2", config.game_fullscreen)?;
    Ok(true)
}

fn download_mgba_installer(status: &Arc<Mutex<String>>) -> Result<PathBuf> {
    let root = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("PaybackCollection")
        .join("downloads");
    fs::create_dir_all(&root)?;
    let path = root.join("mGBA-0.10.5-win64-installer.exe");
    if path.is_file() && sha256_path(&path)?.eq_ignore_ascii_case(MGBA_INSTALLER_SHA256) {
        return Ok(path);
    }
    let response = ureq::get(MGBA_INSTALLER_URL)
        .set("User-Agent", "PaybackCollection/0.1")
        .call()
        .context("официальный сервер mGBA не отдал файл")?;
    if !response.get_url().starts_with("https://") {
        bail!("загрузка перенаправлена вне HTTPS");
    }
    let total = response
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let count = reader.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        if bytes.len() + count > 64 * 1024 * 1024 {
            bail!("установщик превышает 64 МБ");
        }
        bytes.extend_from_slice(&chunk[..count]);
        if bytes.len() % (512 * 1024) < count {
            let mb = bytes.len() as f64 / 1_048_576.0;
            set_status(
                status,
                total
                    .map(|n| format!("mGBA: {mb:.1} / {:.1} МБ", n as f64 / 1_048_576.0))
                    .unwrap_or_else(|| format!("mGBA: {mb:.1} МБ")),
            );
        }
    }
    let got = format!("{:x}", Sha256::digest(&bytes));
    if !got.eq_ignore_ascii_case(MGBA_INSTALLER_SHA256) {
        bail!("SHA-256 установщика mGBA не совпал");
    }
    fs::write(&path, bytes)?;
    Ok(path)
}

fn download_verified(
    url: &str,
    expected_sha: &str,
    package_format: &str,
    status: &Arc<Mutex<String>>,
) -> Result<PathBuf> {
    if !matches!(package_format, "apk" | "xapk" | "apkm") {
        bail!("формат пакета должен быть XAPK или APKM");
    }
    if !url.starts_with("https://") {
        bail!("ссылка должна начинаться с https://");
    }
    if expected_sha.len() != 64 || !expected_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("укажи полный SHA-256 из 64 hex-символов");
    }
    let response = ureq::get(url).call().context("сервер не отдал файл")?;
    if !response.get_url().starts_with("https://") {
        bail!("после перенаправления соединение больше не HTTPS");
    }
    let expected_size = response
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let count = reader.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        if bytes.len() + count > 250 * 1024 * 1024 {
            bail!("размер загрузки превышает 250 МБ");
        }
        bytes.extend_from_slice(&chunk[..count]);
        if bytes.len() % (512 * 1024) < count {
            let mb = bytes.len() as f64 / 1_048_576.0;
            let message = expected_size
                .map(|size| format!("Загрузка: {mb:.1} / {:.1} МБ", size as f64 / 1_048_576.0))
                .unwrap_or_else(|| format!("Загрузка: {mb:.1} МБ"));
            set_status(status, message);
        }
    }
    set_status(status, "Проверяю SHA-256…");
    if bytes.len() < 4 || !bytes.starts_with(b"PK\x03\x04") {
        bail!("ответ не похож на XAPK/ZIP");
    }
    let got = format!("{:x}", Sha256::digest(&bytes));
    if !got.eq_ignore_ascii_case(expected_sha) {
        bail!("SHA-256 не совпал: получен {got}");
    }
    let root = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("PaybackCollection")
        .join("downloads");
    fs::create_dir_all(&root)?;
    let path = root.join(format!("payback2-{}.{}", &got[..12], package_format));
    fs::write(&path, bytes)?;
    Ok(path)
}

fn main() -> eframe::Result<()> {
    let icon_image =
        image::load_from_memory(include_bytes!("../assets/payback-collection-icon.png"))
            .expect("embedded launcher icon is valid")
            .to_rgba8();
    let icon = egui::IconData {
        width: icon_image.width(),
        height: icon_image.height(),
        rgba: icon_image.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 722.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(icon),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Payback Collection",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    );
    #[cfg(windows)]
    emulator_window::close_all();
    result
}
