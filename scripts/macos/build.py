"""Build the macOS app with Cargo, system tools and Python's standard library."""
import argparse
import gzip
import hashlib
import json
import os
import platform
import plistlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APP = "AuralisMusic"
ARCHES = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}
MIN_OS = "12.0"


def run(*args):
    subprocess.run(args, check=True, cwd=ROOT)


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def build_target(arch):
    target = ARCHES[arch]
    cmd = ["cargo", "build", "--locked", "--release", "--target", target,
           "--message-format=json-render-diagnostics"]
    icon = binary = None
    # Read the paths Cargo actually used, including custom CARGO_TARGET_DIRs.
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True, cwd=ROOT) as process:
        for line in process.stdout:
            msg = json.loads(line)
            if msg["reason"] == "build-script-executed":
                path = Path(msg["out_dir"]) / f"{APP}.icns"
                if path.is_file():
                    icon = path
            if (msg["reason"] == "compiler-artifact" and msg["target"]["name"] == APP
                    and msg.get("executable")):
                binary = Path(msg["executable"])
        if process.wait():
            raise SystemExit(f"Build failed for {target}. Check rustup target list --installed.")
    if not binary or not icon:
        raise SystemExit(f"Cargo did not produce the expected files for {target}.")
    return binary, icon


def assemble(app, version, builds, lipo="lipo"):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a numeric three-part version")
    contents = app / "Contents"
    resources = contents / "Resources"
    exe = contents / "MacOS" / APP
    exe.parent.mkdir(parents=True)
    resources.mkdir()
    binaries = [b[0] for b in builds.values()]
    if len(binaries) > 1:
        run(lipo, "-create", *binaries, "-output", exe)
    else:
        shutil.copyfile(binaries[0], exe)
    exe.chmod(0o755)
    if set(output(lipo, "-archs", exe).split()) != set(builds):
        raise RuntimeError("The packaged executable has unexpected architectures")
    icon = next(iter(builds.values()))[1]
    shutil.copyfile(icon, resources / f"{APP}.icns")
    for path in ("LICENSE", "THIRD-PARTY.txt", "assets/fonts/Inter-LICENSE.txt",
                 "assets/fonts/AuralisHan-LICENSE.txt"):
        shutil.copyfile(ROOT / path, resources / Path(path).name)
    template = (ROOT / "packaging/macos/Info.plist").read_text(encoding="utf-8")
    plist = template.replace("@VERSION@", version).replace("@MIN_OS@", MIN_OS).encode()
    info = plistlib.loads(plist)
    if info["CFBundleExecutable"] != exe.name or info["CFBundleShortVersionString"] != version:
        raise RuntimeError("Inconsistent bundle metadata")
    (contents / "Info.plist").write_bytes(plist)
    english = resources / "en.lproj"
    english.mkdir()
    (english / "InfoPlist.strings").write_text(
        '"NSAppleEventsUsageDescription" = "When Show other players is enabled, read the '
        'current track in Music or Spotify to match lyrics and respond to playback controls.";\n'
        '"NSLocalNetworkUsageDescription" = "Listen together uses the local network to host '
        'or join rooms and synchronize playback.";\n', encoding="utf-16")
    return exe


def source_files():
    # Do not package profiles, test data, toolchains, caches or local configuration.
    for name in (".gitattributes", ".gitignore", "Cargo.lock", "Cargo.toml", "LICENSE",
                 "README.md", "THIRD-PARTY.txt", "build.rs", "build.ps1", "build-linux.sh",
                 "build-macos.sh"):
        yield Path(name)
    allowed = {".rs", ".rc", ".otf", ".ttf", ".png", ".txt", ".ps1", ".sh", ".py",
               ".desktop", ".xml", ".js", ".plist"}
    for folder in ("src", "assets", "scripts", "packaging"):
        for path in sorted((ROOT / folder).rglob("*")):
            if path.is_symlink() or not path.is_file():
                continue
            if path.suffix in allowed or path.name == "AppRun":
                yield path.relative_to(ROOT)


def sources(dest, version):
    with dest.open("wb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w") as tar:
            for item in source_files():
                path = ROOT / item
                info = tar.gettarinfo(str(path), f"{APP}-{version}/{item.as_posix()}")
                info.mode = 0o755 if item.suffix == ".sh" or item.name == "AppRun" else 0o644
                info.uid = info.gid = info.mtime = 0
                info.uname = info.gname = ""
                with path.open("rb") as src:
                    tar.addfile(info, src)


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def snapshot(folder, version):
    folder.mkdir(parents=True, exist_ok=True)
    name = f"{APP}-{version}-macos-source"
    with tempfile.TemporaryDirectory(dir=folder) as staging:
        temp = Path(staging) / "source.tar.gz"
        sources(temp, version)
        dest = folder / (name + ".tar.gz")
        if dest.exists() and sha256(dest) != sha256(temp):
            dest = folder / f"{name}-{sha256(temp)[:12]}.tar.gz"
        if not dest.exists():
            temp.replace(dest)
    return dest


def set_finder_icon(app):
    # A regular ICNS can still get an extra plate in Finder. Ask AppKit to
    # attach the same image as a custom icon to the new staging folder only.
    # Keep Finder metadata outside the signed Contents tree.
    icon = app / "Contents/Resources" / f"{APP}.icns"
    run("/usr/bin/osascript", "-l", "JavaScript", "-e", """
        ObjC.import('AppKit')
        function run(argv) {
            const image = $.NSImage.alloc.initWithContentsOfFile(argv[1])
            if (!$.NSWorkspace.sharedWorkspace.setIconForFileOptions(image, argv[0], 0)) {
                throw new Error('Could not attach Finder icon')
            }
        }
    """, app, icon)
    if not (app / "Icon\r").is_file():
        raise RuntimeError("Finder did not create a custom icon")


def native_zip(app, archive):
    # Preserve both the bundle's Finder flags and its custom icon resource
    # fork when the user opens the archive with Archive Utility.
    run("ditto", "-c", "-k", "--rsrc", "--sequesterRsrc", "--keepParent", app, archive)


def package(app, target, version, flavor, source, create_dmg, create_zip=native_zip):
    stem = f"{APP}-{version}-macos-{flavor}"
    archive = target / f"{stem}.zip"
    disk = target / f"{stem}.dmg"
    code = target / f"{APP}-{version}-macos-source.tar.gz"
    shutil.copyfile(source, code)
    create_zip(app, archive)
    with zipfile.ZipFile(archive) as z:
        mode = z.getinfo(f"{APP}.app/Contents/MacOS/{APP}").external_attr >> 16
        if z.testzip() or not mode & 0o111:
            raise RuntimeError("ZIP failed CRC or execution mode validation")
        if not any(p.startswith("__MACOSX/") and p.endswith("/._Icon\r") for p in z.namelist()):
            raise RuntimeError("ZIP is missing its Finder icon resource")
    create_dmg(app, disk)
    files = [disk, archive, code]
    sums = target / "SHA256SUMS-macos.txt"
    sums.write_text("".join(f"{sha256(f)}  {f.name}\n" for f in files), encoding="ascii")
    return files + [sums]


def native_dmg(app, disk):
    with tempfile.TemporaryDirectory(dir=disk.parent) as staging:
        run("ditto", "--rsrc", "--extattr", app, Path(staging) / app.name)
        (Path(staging) / "Applications").symlink_to("/Applications")
        run("hdiutil", "create", "-volname", APP, "-srcfolder", staging,
            "-fs", "HFS+", "-format", "UDZO", disk)
        run("hdiutil", "verify", disk)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", action="store_true", help="Build only this Mac's architecture")
    parser.add_argument("--check", action="store_true", help="Run native Rust tests before building")
    parser.add_argument("--pack", action="store_true", help="Also create DMG, ZIP and source packages")
    parser.add_argument("--offline", action="store_true", help="Use the existing Cargo cache")
    opts = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("Run the native build on macOS")
    os.environ["MACOSX_DEPLOYMENT_TARGET"] = MIN_OS
    if opts.offline:
        os.environ["CARGO_NET_OFFLINE"] = "true"
    meta = json.loads(output("cargo", "metadata", "--format-version=1", "--locked", "--no-deps"))
    version = next(p["version"] for p in meta["packages"] if p["name"] == APP)
    if opts.check:
        run("cargo", "test", "--locked")
    archs = [platform.machine()] if opts.native else list(ARCHES)
    builds = {arch: build_target(arch) for arch in archs}
    flavor = archs[0] if opts.native else "universal"
    out = ROOT / "dist" / f"macos-{version}"
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as temp:
        stage = Path(temp)
        app = stage / f"{APP}.app"
        exe = assemble(app, version, builds)
        run("codesign", "--force", "--sign", "-", "--timestamp=none", app)
        set_finder_icon(app)
        run("codesign", "--verify", "--deep", "--strict", "--all-architectures", app)
        if not output(exe, "--version").startswith(f"{APP} {version} (macOS "):
            raise RuntimeError("Version check failed")
        source = snapshot(ROOT / "dist/archives", version)
        products = package(app, stage, version, flavor, source, native_dmg) if opts.pack else []
        dest = out / app.name
        if dest.exists():
            info = plistlib.loads((dest / "Contents/Info.plist").read_bytes())
            if dest.is_symlink() or info.get("CFBundleIdentifier") != "io.github.sweetljk.AuralisMusic":
                raise RuntimeError(f"Refusing to replace unrelated bundle {dest}")
            dest.rename(stage / "previous.app")
        try:
            app.rename(dest)
        except OSError:
            previous = stage / "previous.app"
            if previous.exists():
                previous.rename(dest)
            raise
        for product in products:
            product.replace(out / product.name)
    print(f"Built {dest}\nSource snapshot: {source}")


if __name__ == "__main__":
    main()
