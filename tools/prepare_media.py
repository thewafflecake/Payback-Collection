"""Prepare user supplied artwork and compact silent preview loops for the launcher."""

from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_STORED
import shutil
import subprocess

import imageio_ffmpeg
from PIL import Image


ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path(r"C:\Users\beton\Downloads\PBC")
ASSETS = ROOT / "assets"
ASSETS.mkdir(exist_ok=True)
FFMPEG = imageio_ffmpeg.get_ffmpeg_exe()

for number in (1, 2, 3):
    folder = SOURCE / f"payback {number}"
    icon = folder / ("icon-payback.jpg" if number == 1 else f"icon-payback{number}.jpg")
    shutil.copy2(icon, ASSETS / f"game-icon-{number}.jpg")
    # Game artwork folder contains the corrected, centered source logo.
    logo = folder / "logo.png"
    Image.open(logo).convert("RGBA").save(ASSETS / f"payback{number}-logo.png")
    if number == 2:
        app_icon = Image.open(ASSETS / "payback-collection-icon.png").convert("RGBA")
        app_icon.save(
            ASSETS / "payback2.ico",
            format="ICO",
            sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (192, 192), (256, 256)],
        )

    archive_path = ASSETS / f"background-{number}.zip"
    with TemporaryDirectory() as temp_dir:
        frames = Path(temp_dir)
        subprocess.run(
            [FFMPEG, "-hide_banner", "-loglevel", "error", "-i", str(folder / f"{number}.mp4"),
             "-an", "-vf", "fps=24,scale=960:722:flags=lanczos", "-q:v", "8",
             str(frames / "%04d.jpg")], check=True,
        )
        with ZipFile(archive_path, "w", ZIP_STORED) as archive:
            for frame in sorted(frames.glob("*.jpg")):
                archive.write(frame, frame.name)
    print(number, archive_path.stat().st_size, "bytes")
