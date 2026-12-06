# Payback Collection

Unofficial Windows launcher prototype written in Rust. It keeps per-platform settings locally and delegates gameplay to an installed emulator/runtime.

## Current prototype

- Library screen: PS5-inspired game row with rounded icons, smooth selection and fade transitions, centered logos, dimmed looping gameplay footage, a version selector, and contextual Play action.
- Google Play is the first Payback 2 version. It opens the official listing in a dedicated Android profile on first use and launches the store-installed game on subsequent runs.
- Payback 2 imports APK, XAPK and APKM packages, records their SHA-256, and installs the selected package in a separate LDPlayer profile.
- Versions: keeps multiple local XAPK/APKM entries; downloads use HTTPS, show progress, require a matching SHA-256, and validate Payback 2 metadata before adding the build.
- Payback (Amiga / Macintosh / Game Boy Advance): configurable external emulator path, game-file path, and argument template (`{game}`). The GBA settings can download the official mGBA installer after checking its pinned SHA-256; a game ROM must come from the user's own copy.
- Payback 3: placeholder page for a future official release.
- Controls: editable, persistent keyboard/mouse profile and sensitivity settings. Live key-to-touch translation is not connected yet; it needs the actual game UI and a successful emulator run to calibrate.
- Settings: stored under the current Windows user's config directory in `PaybackCollection/config.json`.
- Interface language: English, Spanish, Russian, Ukrainian, French, German, Portuguese, Polish, Italian, Turkish, Japanese and Simplified Chinese. English, Spanish, Russian and Ukrainian appear first; the selection is saved locally.
- Classic platforms: the launcher has setup links and starting argument templates for WinUAE (Amiga) and SheepShaver (classic PowerPC Mac OS), alongside mGBA for GBA.

## Build

```powershell
cargo build --release
```

The build produces `target/release/payback-collection.exe`. The user-facing copy is `dist/Payback 2.exe`; it is still the Payback Collection launcher, not a native Windows port of Payback 2.

The three supplied MP4 clips are prepared into silent 24 fps JPEG frame archives and embedded in the executable. This keeps playback self-contained and avoids a separate video codec dependency. Corrected centered `logo.png` files are read from each game's folder under `C:\Users\beton\Downloads\PBC`. To regenerate media, install Python packages `Pillow` and `imageio-ffmpeg`, then run `python tools/prepare_media.py` before rebuilding. The original MP4 files remain untouched. Do not redistribute the bundled game footage or artwork without permission from the rights holder.

## Window and background footage

The launcher has a fixed 960 × 722 content area, closely matching the 1366 × 1028 footage ratio. The native Windows title bar adds a little height outside that area. The background fills the entire content area while the controls keep their margins. Supplied 1366 × 1028 footage is scaled down with a negligible aspect difference at this window size. Keep important action away from the outer edges because the background may be cropped by a few pixels.

## Android setup

Choose Play or Prepare Android to initialize the Android profile for the selected version. When LDPlayer is missing, the launcher shows download progress for the complete LDPlayer 9 installer from its publisher, verifies the Windows signature, opens official setup, and resumes when the installation is detected. If setup or Windows prompts for confirmation, complete that prompt. A nonstandard path can be set to its `ldconsole.exe` under Platforms.

The launcher creates `Payback Collection - Google Play` for the official store release and uses `Payback Collection - Payback 2` for local packages. The profiles have separate Android data. The store profile requires the user to sign in and install on first use. Both profiles use the launcher resolution, four virtual CPU cores, 4 GB of RAM, root disabled, and LDPlayer's local connection mode for its bundled tools.

APKPure and APKMirror can be selected in the Versions screen. APKPure XAPK and APKMirror APKM files can be imported and installed as split APK sets. Direct HTTPS package downloads display progress and require a matching SHA-256 supplied by the user. The launcher does not scrape site pages or bypass their download flow.

Resolution is applied when the profile starts. The launcher presents the Android viewport in a Payback window, with the LDPlayer toolbar and tabs outside the visible area. The fullscreen setting applies to the game window. The top-right Google Play button opens Google's sign-in screen in the store profile. Selecting Google Play and pressing Play opens the store listing when the game needs installation. The launcher installs original signed game files. A real online match requires an account.

For Amiga, WinUAE is the practical Windows choice and supports A1200 plus PPC accelerator boards. Payback's Amiga/WarpOS setup still needs a compatible user-owned Kickstart/AmigaOS installation, PPC configuration and game files. The launcher offers a floppy-image argument template, but it cannot produce a one-click ready setup without those files and the exact game image.

For classic Macintosh, SheepShaver is the suitable PowerPC emulator for Mac OS 7.5.2–9.0.4. It does not run Mac OS X. Contemporary Payback listings require a PowerPC Mac and Mac OS 9 or Mac OS X; therefore the classic Mac OS build may run under SheepShaver, but the OS X build will not. A user-provided Mac ROM, classic Mac OS image and game copy are required, and SheepShaver's configuration must mount the game. The launcher cannot fully automate that configuration without those local files. Official/maintainer guidance is linked in the Platforms settings.

Historical Macintosh Payback releases and a demo can be found in third-party archives, but no current authorized full-game download source has been verified. This launcher therefore requires a user-provided Mac game file. The same applies to the commercial GBA ROM.

Payback Collection is not affiliated with or endorsed by Apex Designs.
