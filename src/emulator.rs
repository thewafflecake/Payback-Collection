use super::{Config, PACKAGE_NAME, set_status};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    fs::File,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const INSTALLER_URL: &str = "https://setup.ldrescdn.com/download/package/LDPlayer_9.5.48.0.exe";
const INSTALLER_SIZE: u64 = 808_551_912;
const PLAY_STORE: &str = "com.android.vending";

#[derive(Clone, Copy)]
pub(super) enum Profile {
    GooglePlay,
    Local,
}

impl Profile {
    fn name(self) -> &'static str {
        match self {
            Self::GooglePlay => "Payback Collection - Google Play",
            Self::Local => "Payback Collection - Payback 2",
        }
    }
}

fn background(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn powershell() -> Command {
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    let executable = system
        .map(|path| path.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));
    let mut command = background(executable);
    command.args(["-NoProfile", "-NonInteractive"]);
    command
}

fn discover() -> Option<PathBuf> {
    [
        r"C:\LDPlayer\LDPlayer9",
        r"C:\Program Files\LDPlayer\LDPlayer9",
        r"C:\Program Files (x86)\LDPlayer\LDPlayer9",
    ]
    .into_iter()
    .map(|location| PathBuf::from(location).join("ldconsole.exe"))
    .find(|path| path.is_file())
    .or_else(discover_registry)
}

fn discover_registry() -> Option<PathBuf> {
    let registry = powershell()
        .args(["-Command", r#"
            [Console]::OutputEncoding = [Text.Encoding]::UTF8
            Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
                'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
                'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
                Where-Object { $_.DisplayName -like '*LDPlayer*' } |
                ForEach-Object {
                    if ($_.InstallLocation) { $_.InstallLocation.Trim().Trim([char]34) }
                    foreach ($value in @($_.DisplayIcon, $_.UninstallString)) {
                        if ($value -match '^\s*"?(.+?\.exe)') {
                            Split-Path -LiteralPath $Matches[1]
                        }
                    }
                }
        "#]).output().ok();
    let locations = registry
        .as_ref()
        .map(|value| String::from_utf8_lossy(&value.stdout))
        .unwrap_or_default();
    locations
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .map(|path| path.join("ldconsole.exe"))
        .find(|path| path.is_file())
}

fn install(status: &Arc<Mutex<String>>, russian: bool) -> Result<PathBuf> {
    let directory = dirs::data_local_dir()
        .context("Could not locate the Windows app data directory")?
        .join("PaybackCollection")
        .join("downloads");
    fs::create_dir_all(&directory)?;
    let installer = directory.join("LDPlayer_9.5.48.0.exe");
    if fs::metadata(&installer).map(|file| file.len()).ok() != Some(INSTALLER_SIZE) {
        set_status(status, "Загрузка: LDPlayer 9 · 0%");
        let response = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(45))
            .build()
            .get(INSTALLER_URL)
            .call()
            .context("Could not download LDPlayer installer")?;
        if !response.get_url().starts_with("https://") {
            bail!("The LDPlayer installer download redirected outside HTTPS.");
        }
        let mut reader = response.into_reader().take(INSTALLER_SIZE + 1);
        let mut download = tempfile::Builder::new()
            .suffix(".exe")
            .tempfile_in(&directory)?;
        let mut buffer = vec![0; 128 * 1024];
        let mut size = 0;
        let mut percent = 0;
        loop {
            let count = reader.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            download.write_all(&buffer[..count])?;
            size += count as u64;
            let progress = size * 100 / INSTALLER_SIZE;
            if progress != percent {
                percent = progress;
                set_status(status, format!("Загрузка: LDPlayer 9 · {progress}%"));
            }
        }
        if size != INSTALLER_SIZE {
            bail!("Unexpected LDPlayer installer size: {size} bytes.");
        }
        verify_installer(download.path())?;
        download.persist(&installer)?;
    } else if let Err(error) = verify_installer(&installer) {
        fs::remove_file(&installer).context("Could not clear the invalid cached installer")?;
        return Err(
            error.context("The invalid setup file was removed. Press PLAY to download it again.")
        );
    }
    set_status(
        status,
        if russian {
            "Заверши установку в окне LDPlayer"
        } else {
            "Complete setup in the LDPlayer installer"
        },
    );
    let mut setup = powershell()
        .env("PAYBACK_LDPLAYER_SETUP", &installer)
        .args([
            "-Command",
            r"
            $ErrorActionPreference = 'Stop'
            try {
                $setup = Start-Process -FilePath $env:PAYBACK_LDPLAYER_SETUP -PassThru
                $setup.WaitForExit()
                exit $setup.ExitCode
            } catch {
                [Console]::Error.WriteLine($_.Exception.Message)
                exit 1
            }
        ",
        ])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("Could not open the official LDPlayer installer")?;
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    let mut exit_time = None;
    while Instant::now() < deadline {
        if let Some(result) = setup.try_wait()? {
            if !result.success() {
                let mut details = String::new();
                if let Some(mut stderr) = setup.stderr.take() {
                    stderr.read_to_string(&mut details)?;
                }
                bail!("LDPlayer setup ended with {result}. {}", details.trim());
            }
            if exit_time.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(60) {
                break;
            }
        }
        if let Some(path) = discover()
            && background(&path)
                .arg("list2")
                .output()
                .is_ok_and(|output| output.status.success())
        {
            return Ok(path);
        }
        thread::sleep(Duration::from_secs(3));
    }
    bail!(
        "LDPlayer was not detected after setup. Finish installation or select ldconsole.exe in Platforms."
    );
}

fn verify_installer(path: &std::path::Path) -> Result<()> {
    let signature = powershell().env("PAYBACK_LDPLAYER_SETUP", path)
        .args(["-Command", r"
            $ErrorActionPreference = 'Stop'
            $env:PSModulePath = Join-Path $PSHOME 'Modules'
            $signature = Get-AuthenticodeSignature -LiteralPath $env:PAYBACK_LDPLAYER_SETUP
            if ($signature.Status -ne 'Valid' -or
                $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'JUST OKAY LIMITED') {
                throw ('Unexpected LDPlayer setup signature: ' + $signature.StatusMessage)
            }
        "]).output()?;
    if !signature.status.success() {
        bail!(
            "Could not verify the LDPlayer setup signature. {}",
            String::from_utf8_lossy(&signature.stderr).trim()
        );
    }
    Ok(())
}

#[derive(Clone)]
pub(super) struct GameEmulator {
    console: PathBuf,
    profile: Profile,
}

impl GameEmulator {
    #[cfg(windows)]
    pub(super) fn request_shutdown(&self) -> std::io::Result<()> {
        background(&self.console)
            .args(["quit", "--name", self.profile.name()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
    }

    fn use_system_cursor(&self) -> Result<()> {
        let Some(installation) = self.console.parent() else {
            return Ok(());
        };
        let resources = installation.join("res");
        // LDPlayer falls back to the Windows cursor when these optional assets are absent.
        for name in ["GameCursorNormal.cur", "GameCursorDown.cur"] {
            let source = resources.join(name);
            let backup = resources.join(format!("{name}.payback-backup"));
            if source.is_file() {
                if backup.is_file() {
                    fs::remove_file(&source)
                } else {
                    fs::rename(&source, &backup)
                }
                .with_context(|| {
                    format!("Disabling the LDPlayer cursor at {}", source.display())
                })?;
            }
        }
        Ok(())
    }

    fn run(&self, args: &[&str]) -> Result<String> {
        // LDPlayer can start a persistent ADB server that inherits its output handles.
        // A temporary file lets us wait for the command itself instead of pipe EOF.
        let mut output = tempfile::tempfile()?;
        let result = background(&self.console)
            .args(args)
            .stdout(output.try_clone()?)
            .stderr(output.try_clone()?)
            .status()?;
        output.rewind()?;
        let mut bytes = Vec::new();
        output.read_to_end(&mut bytes)?;
        let message = String::from_utf8_lossy(&bytes);
        if !result.success() {
            bail!("LDPlayer {} ({result}) {}", args[0], message.trim());
        }
        Ok(message.into_owned())
    }

    pub(super) fn android(&self, command: &str) -> Result<String> {
        self.run(&["adb", "--name", self.profile.name(), "--command", command])
    }

    pub(super) fn open_game(&self) -> Result<bool> {
        let result = self.android(&format!(
            "shell am start -W -n {PACKAGE_NAME}/.PaybackActivity"
        ))?;
        ensure_started(&result)?;
        // Android can report success before Payback hands the foreground to the store.
        thread::sleep(Duration::from_secs(3));
        let deadline = Instant::now() + Duration::from_secs(10);
        let store = format!(" {PLAY_STORE}/");
        let game = format!(" {PACKAGE_NAME}/");
        while Instant::now() < deadline {
            let activities = self.android("shell dumpsys activity activities")?;
            for line in activities.lines().map(str::trim_start) {
                if !line.starts_with("mResumedActivity:") && !line.starts_with("topResumedActivity")
                {
                    continue;
                }
                if line.contains(&store) {
                    return Ok(false);
                }
                if line.contains(&game) {
                    return Ok(true);
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
        bail!("Android started the app but Payback 2 did not stay in the foreground.")
    }

    pub(super) fn open_store(&self) -> Result<()> {
        let result = self.android(&format!("shell am start -W -a android.intent.action.VIEW -d market://details?id={PACKAGE_NAME} -p {PLAY_STORE}"))?;
        ensure_started(&result).context("Could not open the Payback 2 listing in Google Play")?;
        Ok(())
    }

    pub(super) fn open_google_sign_in(&self) -> Result<()> {
        let output = self.android("shell am start -W -a android.settings.ADD_ACCOUNT_SETTINGS --esa account_types com.google")?;
        ensure_started(&output).context("Could not open Google's sign-in screen in Android")
    }

    pub(super) fn has_play_release(&self) -> Result<bool> {
        let result = self.android(&format!("shell pm list packages -i {PACKAGE_NAME}"))?;
        if result
            .lines()
            .any(|line| line.trim_start().starts_with("adb.exe:"))
        {
            bail!(
                "Could not check the Play Store installation. {}",
                result.trim()
            );
        }
        Ok(result.lines().any(|line| {
            let mut fields = line.split_whitespace();
            fields
                .next()
                .and_then(|field| field.strip_prefix("package:"))
                == Some(PACKAGE_NAME)
                && fields.any(|field| field == "installer=com.android.vending")
        }))
    }

    fn profile_index(&self) -> Result<u32> {
        let instance = self.profile.name();
        let list = self.run(&["list2"])?;
        list.lines()
            .find_map(|line| {
                let mut fields = line.split(',').map(str::trim);
                let index = fields.next()?.parse::<u32>().ok()?;
                (fields.next()? == instance).then_some(index)
            })
            .context("Could not locate the dedicated LDPlayer profile")
    }

    fn configure_local_connection(&self) -> Result<()> {
        let instance = self.profile.name();
        let index = self.profile_index()?;
        let directory = self
            .console
            .parent()
            .context("Missing LDPlayer directory")?
            .join("vms")
            .join("config");
        let path = directory.join(format!("leidian{index}.config"));
        let read = || -> Result<serde_json::Value> {
            let file =
                File::open(&path).with_context(|| format!("Could not open {}", path.display()))?;
            Ok(serde_json::from_reader(file)?)
        };
        let key = "basicSettings.adbDebug";
        if read()?.get(key).and_then(serde_json::Value::as_u64) == Some(1) {
            return Ok(());
        }
        let is_running = || -> Result<bool> {
            Ok(self
                .run(&["runninglist"])?
                .lines()
                .any(|line| line.trim() == instance))
        };
        if is_running()? {
            self.run(&["quit", "--name", instance])?;
            let deadline = Instant::now() + Duration::from_secs(30);
            while is_running()? {
                if Instant::now() >= deadline {
                    bail!("Close the dedicated LDPlayer profile before preparing it again.");
                }
                thread::sleep(Duration::from_secs(1));
            }
        }
        let mut settings = read()?;
        settings
            .as_object_mut()
            .context("LDPlayer profile settings are not a JSON object")?
            .insert(key.to_owned(), 1.into());
        let mut updated = tempfile::NamedTempFile::new_in(&directory)?;
        serde_json::to_writer_pretty(updated.as_file_mut(), &settings)?;
        updated.persist(path)?;
        Ok(())
    }

    pub(super) fn install_packages(&self, files: &[PathBuf]) -> Result<()> {
        if !matches!(self.profile, Profile::Local) {
            bail!("Imported packages must use the local profile.");
        }
        let serial = format!("emulator-{}", 5554 + u64::from(self.profile_index()?) * 2);
        let adb = self.console.with_file_name("adb.exe");
        let directory = self.android("shell mktemp -d /data/local/tmp/payback-install-XXXXXXXX")?;
        let directory = directory
            .lines()
            .map(str::trim)
            .find(|line| {
                line.strip_prefix("/data/local/tmp/payback-install-")
                    .is_some_and(|suffix| {
                        suffix.len() == 8 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
                    })
            })
            .context("Android could not create the temporary package directory")?;
        let install = (|| -> Result<()> {
            let mut size = 0;
            let mut remote_files = Vec::new();
            for (index, file) in files.iter().enumerate() {
                let name = format!("{index}.apk");
                let remote = format!("{directory}/{name}");
                let length = fs::metadata(file)?.len();
                push_package(&adb, &serial, file, &remote)?;
                remote_files.push((name, remote, length));
                size += length;
            }
            let result = self.android(&format!("shell pm install-create -r -S {size}"))?;
            let session_id = result
                .lines()
                .find_map(|line| {
                    line.trim()
                        .strip_prefix("Success: created install session [")?
                        .strip_suffix(']')?
                        .parse::<u32>()
                        .ok()
                })
                .with_context(|| {
                    format!(
                        "Android could not create the installation session. {}",
                        result.trim()
                    )
                })?;
            let commit = (|| -> Result<()> {
                for (name, remote, length) in remote_files {
                    let output = self.android(&format!(
                        "shell pm install-write -S {length} {session_id} {name} {remote}"
                    ))?;
                    if !output
                        .lines()
                        .any(|line| line.trim_start().starts_with("Success: streamed "))
                    {
                        bail!("Android could not stage the APK. {}", output.trim());
                    }
                }
                let output = self.android(&format!("shell pm install-commit {session_id}"))?;
                if output.contains("INSTALL_FAILED_VERSION_DOWNGRADE") {
                    bail!(
                        "Android blocked the downgrade. Back up your game data and remove the local build in Android before trying again."
                    );
                }
                if !output.lines().any(|line| line.trim() == "Success") {
                    bail!("Android installation failed. {}", output.trim());
                }
                Ok(())
            })();
            if commit.is_err() {
                let _ = self.android(&format!("shell pm install-abandon {session_id}"));
            }
            commit
        })();
        if !files.is_empty() {
            let remote_files = (0..files.len())
                .map(|index| format!("{directory}/{index}.apk"))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = self.android(&format!("shell rm -f {remote_files}"));
        }
        let _ = self.android(&format!("shell rmdir {directory}"));
        install
    }

    #[cfg(windows)]
    fn surface(&self) -> Result<super::emulator_window::Surface> {
        use super::emulator_window::Surface;
        let output = self.run(&["list2"])?;
        output
            .lines()
            .find_map(|line| {
                let fields: Vec<_> = line.split(',').map(str::trim).collect();
                if fields.len() < 7 || fields[1] != self.profile.name() {
                    return None;
                }
                Some(Surface {
                    hwnd: fields[2].parse().ok()?,
                    content: fields[3].parse().ok()?,
                    pid: fields[5].parse().ok()?,
                })
            })
            .context("LDPlayer did not provide the dedicated Android window")
    }

    pub(super) fn present(&self, title: &'static str, fullscreen: bool) -> Result<()> {
        #[cfg(windows)]
        {
            self.surface()?.present(title, fullscreen, self.clone())
        }
        #[cfg(not(windows))]
        {
            let _ = (title, fullscreen);
            bail!("The dedicated Android window requires Windows.")
        }
    }

    #[cfg(windows)]
    fn suppress_startup_window(&self, wait: Duration) {
        let deadline = Instant::now() + wait;
        loop {
            if let Ok(surface) = self.surface()
                && surface.hwnd != 0
            {
                surface.hide_during_startup();
                return;
            }
            if Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_millis(60));
        }
    }

    pub(super) fn prepare(
        config: &Config,
        profile: Profile,
        status: &Arc<Mutex<String>>,
    ) -> Result<Self> {
        let console = if !config.ldplayer_console.trim().is_empty() {
            let path = PathBuf::from(config.ldplayer_console.trim());
            if !path.is_file()
                || !path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("ldconsole.exe"))
            {
                bail!("Select a valid ldconsole.exe in Platforms.");
            }
            path
        } else if let Some(path) = discover() {
            path
        } else {
            install(status, config.language == super::Language::Russian)?
        };
        let target = Self { console, profile };
        let instance = profile.name();
        let contains_instance = |command| -> Result<bool> {
            Ok(target
                .run(&[command])?
                .lines()
                .any(|name| name.trim() == instance))
        };
        if !contains_instance("list")? {
            set_status(status, "Подготавливаю Android…");
            // Some LDPlayer builds report a non-zero exit after creating the profile.
            let creation = target.run(&["add", "--name", instance]);
            let deadline = Instant::now() + Duration::from_secs(45);
            while !contains_instance("list")? {
                if Instant::now() >= deadline {
                    creation?;
                    bail!("LDPlayer did not create the Payback 2 profile.");
                }
                thread::sleep(Duration::from_secs(1));
            }
        }
        #[cfg(windows)]
        {
            let deadline = Instant::now() + Duration::from_secs(20);
            while target.surface().is_ok_and(|surface| surface.is_closing()) {
                if Instant::now() >= deadline {
                    bail!("The previous Android session is still closing.");
                }
                thread::sleep(Duration::from_millis(250));
            }
        }
        target.configure_local_connection()?;
        let is_starting = !contains_instance("runninglist")?;
        if is_starting {
            target.use_system_cursor()?;
            let width = match config.game_resolution {
                1366 | 1600 | 1920 | 2560 => config.game_resolution,
                _ => 1366,
            };
            let resolution = format!(
                "{width},{},{}",
                width * 9 / 16,
                if width >= 1600 { 240 } else { 160 }
            );
            target.run(&[
                "modify",
                "--name",
                instance,
                "--resolution",
                &resolution,
                "--cpu",
                "4",
                "--memory",
                "4096",
                "--root",
                "0",
            ])?;
            set_status(status, "Загружаю Android Emulator…");
            target.run(&["launch", "--name", instance])?;
        }
        #[cfg(windows)]
        target.suppress_startup_window(if is_starting {
            Duration::from_secs(8)
        } else {
            Duration::ZERO
        });
        set_status(status, "Жду загрузку Android…");
        let deadline = Instant::now() + Duration::from_secs(240);
        while Instant::now() < deadline {
            #[cfg(windows)]
            target.suppress_startup_window(Duration::ZERO);
            if target
                .android("shell getprop sys.boot_completed")
                .is_ok_and(|text| text.lines().any(|line| line.trim() == "1"))
            {
                return Ok(target);
            }
            thread::sleep(Duration::from_secs(2));
        }
        bail!("The Payback 2 emulator did not finish starting.");
    }
}

fn ensure_started(output: &str) -> Result<()> {
    if !output.lines().any(|line| line.trim() == "Status: ok") {
        bail!("Android could not start the app. {}", output.trim());
    }
    Ok(())
}

fn push_package(adb: &Path, serial: &str, file: &Path, remote: &str) -> Result<()> {
    let mut log = tempfile::tempfile()?;
    let mut transfer = background(adb)
        .args(["-s", serial, "push"])
        .arg(file)
        .arg(remote)
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if let Some(result) = transfer.try_wait()? {
            if !result.success() {
                let mut details = String::new();
                log.rewind()?;
                log.read_to_string(&mut details)?;
                bail!(
                    "Could not transfer the package to LDPlayer. {}",
                    details.trim()
                );
            }
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = transfer.kill();
            let _ = transfer.wait();
            bail!("Transferring the package to LDPlayer took too long.");
        }
        thread::sleep(Duration::from_millis(250));
    }
}
