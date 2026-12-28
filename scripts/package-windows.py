"""Build a per-user MSI and portable x64 ZIP and check both extracted clients."""
import hashlib
import json
import os
import shutil
import uuid
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PLATFORM = "x86_64-pc-windows-msvc"


def installer(folder, version, name):
    wix = Path(os.environ.get("WIX_BIN", ROOT / "target" / "wix"))
    if not (wix / "candle.exe").is_file():
        raise SystemExit("Set WIX_BIN to the WiX 3.14.1 binaries directory. See docs/WINDOWS.md.")
    with zipfile.ZipFile(folder / "licenses.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted((folder / "licenses").rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(folder))
    license_text = (ROOT / "LICENSE").read_text(encoding="ascii").replace("\n", "\\par\n")
    (folder / "license.rtf").write_text(r"{\rtf1\ansi " + license_text + "}", encoding="ascii")
    obj = folder.parent / "harbor.wixobj"
    msi = folder.parent / f"{name}.msi"
    subprocess.run([wix / "candle.exe", "-nologo", "-arch", "x64", f"-dVersion={version}",
                    f"-dSource={folder}", "-out", obj, ROOT / "packaging/windows/harbor.wxs"], check=True)
    subprocess.run([wix / "light.exe", "-nologo", "-sval", "-spdb", "-cultures:cs-cz",
                    "-ext", "WixUIExtension", "-out", msi, obj], check=True)
    # Check the embedded cabinet without registering or installing the product.
    extracted = folder.parent / "extracted"
    subprocess.run([wix / "dark.exe", "-nologo", "-x", extracted, msi,
                    "-o", folder.parent / "test.wxs"], check=True)
    for key, file in [("DesktopExe", "harbor.exe"), ("TuiExe", "harbor-tui.exe"),
                      ("Guide", "WINDOWS.md"), ("Notices", "licenses.zip"), ("License", "LICENSE.txt")]:
        result, = extracted.rglob(key)
        if result.read_bytes() != (folder / file).read_bytes():
            raise RuntimeError(f"MSI content mismatch: {file}")
    return msi


def main():
    os.chdir(ROOT)
    if os.name != "nt" or f"host: {PLATFORM}" not in subprocess.check_output(
        ["rustc", "-vV"], text=True
    ).splitlines():
        raise SystemExit(f"Run on Windows with the {PLATFORM} Rust toolchain.")
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps",
                                               "--format-version", "1"]))
    target = Path(meta["target_directory"])
    version, = {p["version"] for p in meta["packages"]}
    name = f"harbor-{version}-windows-x64"
    subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], check=True)
    subprocess.run([sys.executable, "scripts/licenses.py", PLATFORM], check=True)
    out = ROOT / "dist"
    out.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        package = Path(tmp) / f"{name}.zip"
        with zipfile.ZipFile(package, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
            for binary in ("harbor", "harbor-tui"):
                archive.write(target / "release" / f"{binary}.exe", f"{name}/{binary}.exe")
                license_dir = ROOT / "target" / "licenses" / binary
                for path in sorted(license_dir.rglob("*")):
                    if path.is_file():
                        relative = path.relative_to(license_dir).as_posix()
                        archive.write(path, f"{name}/licenses/{binary}/{relative}")
            archive.write("LICENSE", f"{name}/LICENSE.txt")
            archive.write("crates/harbor-desktop/assets/FONT-LICENSE.txt", f"{name}/licenses/FONT-LICENSE.txt")
            archive.write("docs/WINDOWS.md", f"{name}/WINDOWS.md")
        with zipfile.ZipFile(package) as archive:
            archive.extractall(tmp)
        for binary in ("harbor", "harbor-tui"):
            exe = Path(tmp) / name / f"{binary}.exe"
            output = subprocess.check_output([exe, "--version"], cwd=tmp, timeout=15, text=True)
            if output.strip() != f"{binary} {version}":
                raise RuntimeError(f"Unexpected version of {binary}: {output!r}")
            subprocess.run([exe, "backups", "--dir", tmp], cwd=tmp, timeout=15,
                           stdout=subprocess.PIPE, check=True)
        msi = installer(Path(tmp) / name, version, name)
        lines = []
        for item in (package, msi):
            digest = hashlib.sha256(item.read_bytes()).hexdigest()
            lines.append(f"{digest}  {item.name}\n")
            # A rename from Python's private TemporaryDirectory keeps its
            # owner-only DACL. Publish with the output directory's permissions.
            publish = out / f".{uuid.uuid4()}.tmp"
            with item.open("rb") as src, publish.open("xb") as dst:
                shutil.copyfileobj(src, dst)
            publish.replace(out / item.name)
            (out / f"{item.name}.sha256").write_text(lines[-1], encoding="ascii", newline="\n")
            print(lines[-1].strip())
        # Preserve checksums for other platforms if a combined release is being built.
        prior = out / "SHA256SUMS"
        old = prior.read_text(encoding="ascii").splitlines() if prior.exists() else []
        retained = [s + "\n" for s in old if s and not s.endswith(("-windows-x64.msi", "-windows-x64.zip"))]
        prior.write_text("".join(retained + lines), encoding="ascii", newline="\n")


if __name__ == "__main__":
    main()
