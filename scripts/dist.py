"""Build and verify portable artifacts. Publication is a separate, tag-only CI job."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

TARGETS = {
    "linux-x86_64": "x86_64-unknown-linux-gnu",
    "macos-aarch64": "aarch64-apple-darwin",
    "windows-x86_64": "x86_64-pc-windows-msvc",
}
DIST = Path("target/dist")
NUMBER = r"(?:0|[1-9][0-9]*)"
IDENT = rf"(?:{NUMBER}|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)"
SEMVER = re.compile(rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-{IDENT}(?:\.{IDENT})*)?")


def output(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()


def check(condition, error):
    if not condition:
        raise ValueError(error)


def version():
    return tomllib.loads(Path("Cargo.toml").read_text("utf-8"))["package"]["version"]


def validate(ref, sha, head, cargo_version):
    check(SEMVER.fullmatch(cargo_version), "Invalid Cargo SemVer")
    check(re.fullmatch(r"[0-9a-f]{40}(?:[0-9a-f]{24})?", sha) and sha == head,
          "Checkout differs from event commit")
    tag = "v" + cargo_version
    if ref.startswith("refs/tags/"):
        check(ref == f"refs/tags/{tag}", "Tag must match Cargo version exactly")
        return tag
    check(ref.startswith("refs/heads/"), "Expected a branch or a release tag")
    return None


def release_context():
    ref, sha = os.environ["GITHUB_REF"], os.environ["GITHUB_SHA"]
    tag = validate(ref, sha, output("git", "rev-parse", "HEAD"), version())
    if tag:
        check(output("git", "rev-parse", f"{ref}^{{commit}}") == sha,
              "Tag does not resolve to the event commit")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
        print(f"tag={tag or ''}", file=stream)
        print(f"sha={sha}", file=stream)
        print(f"prerelease={str('-' in version()).lower()}", file=stream)


def host():
    triple = re.search(r"^host: (\S+)", output("rustc", "-vV"), re.M)[1]
    return next(name for name, target in TARGETS.items() if target == triple)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def notices(platform):
    data = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                             "--filter-platform", TARGETS[platform]))
    packages = data["packages"]
    rune = next(p for p in packages if p["name"] == "rune")
    root = Path(rune["manifest_path"]).parents[2]
    parts = [
        "Rune and its dependencies (some optional features may be unused)\n" + rune["source"],
        (root / "LICENSE").read_text("utf-8"),
        (root / "THIRD_PARTY_NOTICES.md").read_text("utf-8"),
    ]
    for pkg in sorted(packages, key=lambda p: p["name"]):
        if not pkg["source"]:
            continue
        directory = Path(pkg["manifest_path"]).parent
        files = [p for p in directory.iterdir() if p.is_file() and
                 p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE"))]
        if pkg["name"] == "rune-text-fonts":
            files.extend((directory / "assets").glob("*-LICENSE.txt"))
        if pkg["source"] != rune["source"]:
            check(files, f"Missing license for {pkg['name']}")
        parts.append(f"{pkg['name']} {pkg['version']} ({pkg['license']})\n{pkg['source']}")
        if pkg["name"] == "option-ext":
            parts.append("Unmodified MPL-2.0 source: https://crates.io/crates/option-ext/"
                         + pkg["version"])
        for file in sorted(files):
            parts.extend([file.name, file.read_text("utf-8")])
    return "\n\n".join(parts)


def archive_name(platform):
    suffix = ".tar.gz" if platform == "linux-x86_64" else ".zip"
    return f"perto-v{version()}-{platform}{suffix}"


def layout(platform):
    if platform == "macos-aarch64":
        contents = Path("Perto.app/Contents")
        return contents / "MacOS/perto", contents / "Resources"
    return Path("perto.exe" if platform == "windows-x86_64" else "perto"), Path(".")


def manifest(platform, sha):
    return f"Perto v{version()}\n{platform}\n{TARGETS[platform]}\n{sha}\n".encode()


def stage(directory, platform, sha):
    binary, docs = layout(platform)
    (directory / binary.parent).mkdir(parents=True, exist_ok=True)
    shutil.copy2(Path("target/release") / binary.name, directory / binary)
    dest = directory / docs
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copyfile("LICENSE", dest / "LICENSE")
    shutil.copyfile("docs/RELEASE.md", dest / "README.md")
    (dest / "VERSION.txt").write_bytes(manifest(platform, sha))
    (dest / "THIRD_PARTY_NOTICES.txt").write_text(notices(platform), encoding="utf-8")
    if platform == "macos-aarch64":
        info = {
            "CFBundleName": "Perto",
            "CFBundleIdentifier": "com.verseles.perto",
            "CFBundleExecutable": "perto",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version().split("-")[0],
            "CFBundleVersion": version().split("-")[0],
            "LSMinimumSystemVersion": "11.0",
            "NSBluetoothAlwaysUsageDescription": (
                "O Perto usa anúncios Bluetooth para medir seu sinal de proximidade "
                "somente quando você inicia a observação."),
            "NSHighResolutionCapable": True,
        }
        (dest.parent / "Info.plist").write_bytes(plistlib.dumps(info))


def pack(directory, archive):
    files = sorted(p for p in directory.rglob("*") if p.is_file())
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            for file in files:
                zf.write(file, file.relative_to(directory))
    else:
        with tarfile.open(archive, "w:gz") as tf:
            for file in files:
                tf.add(file, arcname=file.relative_to(directory))


def verify(archive, platform, sha, extract=None):
    binary, docs = layout(platform)
    required = {binary, docs / "VERSION.txt", docs / "LICENSE",
                docs / "README.md", docs / "THIRD_PARTY_NOTICES.txt"}
    if platform == "macos-aarch64":
        required.add(docs.parent / "Info.plist")
    expected = sorted(path.as_posix() for path in required)
    meta = (docs / "VERSION.txt").as_posix()
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as zf:
            check(sorted(zf.namelist()) == expected and not zf.testzip(), "Invalid ZIP")
            check(zf.read(meta) == manifest(platform, sha), "Wrong ZIP build")
            if platform == "macos-aarch64":
                flags = zf.getinfo(binary.as_posix()).external_attr >> 16
                check(flags & 0o111, "Missing executable bit in app bundle")
                info = plistlib.loads(zf.read("Perto.app/Contents/Info.plist"))
                check(info["CFBundleExecutable"] == binary.name, "Invalid bundle executable")
                check(info.get("NSBluetoothAlwaysUsageDescription", "").strip(),
                      "Missing CoreBluetooth usage description")
            if extract:
                zf.extractall(extract)
                if platform == "macos-aarch64":
                    # Python zipfile ignores the Unix mode when extracting.
                    (extract / binary).chmod(flags & 0o777)
    else:
        with tarfile.open(archive, "r:gz") as tf:
            check(sorted(tf.getnames()) == expected and all(m.isfile() for m in tf),
                  "Invalid tarball")
            check(tf.getmember(binary.name).mode & 0o111, "Missing executable bit")
            check(tf.extractfile(meta).read() == manifest(platform, sha), "Wrong tarball build")
            if extract:
                tf.extractall(extract, filter="data")


def package(platform):
    check(platform == host(), f"Expected {platform} native toolchain")
    sha = output("git", "rev-parse", "HEAD")
    check(sha == os.environ.get("GITHUB_SHA", sha), "Unexpected build commit")
    DIST.mkdir(parents=True, exist_ok=True)
    archive = DIST / archive_name(platform)
    with tempfile.TemporaryDirectory() as tmp:
        stage(Path(tmp), platform, sha)
        pack(Path(tmp), archive)
    with tempfile.TemporaryDirectory() as tmp:
        extracted = Path(tmp)
        verify(archive, platform, sha, extracted)
        binary = extracted / layout(platform)[0]
        subprocess.run([binary, "--smoke-test"], cwd=extracted, check=True, timeout=90)
    checksum = f"{digest(archive)}  {archive.name}\n"
    archive.with_name(archive.name + ".sha256").write_bytes(checksum.encode())
    print(checksum, end="")


def aggregate(directory, sha):
    expected = {archive_name(p) + suffix for p in TARGETS for suffix in ("", ".sha256")}
    check({p.name for p in directory.iterdir()} == expected, "Incomplete or extra release assets")
    lines = []
    for platform in TARGETS:
        archive = directory / archive_name(platform)
        line = f"{digest(archive)}  {archive.name}\n"
        check(archive.with_name(archive.name + ".sha256").read_bytes() == line.encode(),
              f"Checksum mismatch for {archive.name}")
        verify(archive, platform, sha)
        lines.append(line)
    (directory / "SHA256SUMS").write_bytes("".join(lines).encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("task", choices=["validate", "package", "aggregate"])
    parser.add_argument("platform", choices=TARGETS, nargs="?")
    args = parser.parse_args()
    if args.task == "validate":
        release_context()
    elif args.task == "package":
        package(args.platform or host())
    else:
        aggregate(DIST, os.environ["GITHUB_SHA"])
