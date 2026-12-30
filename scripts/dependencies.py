"""Require verifiable registry checksums and one immutable, reviewed Git origin."""

from pathlib import Path
import re
import tomllib

manifest = tomllib.loads(Path("Cargo.toml").read_text("utf-8"))
locked = tomllib.loads(Path("Cargo.lock").read_text("utf-8"))
rune = manifest["dependencies"]["rune"]
url, revision = rune["git"], rune["rev"]
if url != "https://github.com/anomalyco/rune" or not re.fullmatch("[a-f0-9]{40}", revision):
    raise ValueError("Pin Rune to an exact upstream commit")
source = f"git+{url}?rev={revision}#{revision}"
for package in locked["package"]:
    origin = package.get("source")
    if origin == source or (not origin and package["name"] == "perto"):
        continue
    if (origin != "registry+https://github.com/rust-lang/crates.io-index"
            or not re.fullmatch("[a-f0-9]{64}", package.get("checksum", ""))):
        raise ValueError(f"Unreviewed source or missing checksum for {package['name']}")
print(f"Verified sources for {len(locked['package'])} locked packages")
