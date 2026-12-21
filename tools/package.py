"""Produce one self-contained installer, then check all three installation modes."""
import hashlib
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

suffix = ".exe" if os.name == "nt" else ""
folder = Path("target/release")
setup = Path("target/installer") / ("PilotAV-Setup" + suffix)
setup.parent.mkdir(exist_ok=True)
parts = [folder / ("pilotav-" + part + suffix) for part in ("show", "playback")]
if os.name == "nt":
    parts.append(folder / "pilotav_camera.dll")
shutil.copy(folder / ("pilotav-setup" + suffix), setup)
with setup.open("ab") as out:
    for part in parts:
        with part.open("rb") as source:
            shutil.copyfileobj(source, out)
    sizes = [p.stat().st_size for p in parts]
    out.write(struct.pack("<QQQ8s", *sizes, *([0] if len(sizes) == 2 else []), b"PAVSET02"))


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


for mode in ["engine", "playback", "both"]:
    with tempfile.TemporaryDirectory(dir="target") as destination:
        subprocess.run([setup, mode, destination], check=True)
        for role, part in zip(["engine", "playback", "playback"], parts):
            installed = Path(destination, part.name)
            if mode in (role, "both"):
                assert digest(installed) == digest(part)
            else:
                assert not installed.exists()
print("Verified", setup, digest(setup))
