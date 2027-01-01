"""Exercise the Rune debug CLI on the native host. No session or radio is opened."""

import itertools
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

OUTPUT = Path("target/diagnostics")
BINARY = Path("target/debug") / ("perto.exe" if os.name == "nt" else "perto")
SCENES = {
    "inicio": "try",
    "regras": "mode-0",
    "teste": "password",
    "primeiro-uso": "device-watch",
    "calibracao": "measure-desk",
    "celular": "pause",
    "guia": "guide-start",
    "opcoes": "history-enable",
    "observacao": "ble-1" if sys.platform == "darwin" else f"ble-{0xAB0000000010}",
    "acessibilidade": "retention-day",
    "atividade": "clear-history",
    "ativo": "pause",
}


def descendants(node):
    yield node
    for child in node.get("children", []):
        yield from descendants(child)


def check_layout(tree, data, controls):
    # Rune flagging the deliberately clipped rings is expected. All controls
    # must fit horizontally even if their viewport needs vertical scrolling.
    for warning in data["warnings"]:
        if warning.startswith("overflow:") and "/proximity-waves " not in warning:
            raise ValueError(f"{tree}: {warning}")
    accessible = {node.get("key"): node for node in descendants(data["accessibility"])}
    for key, control in controls.items():
        x, _, w, h = control["rect"]
        if x < -0.5 or min(w, h) <= 0 or x + w > data["viewport"][0] + 0.5:
            raise ValueError(f"{tree}: clipped control {key}")
        node = accessible.get(key, {})
        if not node.get("name") or "click" not in node.get("actions", []):
            raise ValueError(f"{tree}: unnamed or inert accessibility node {key}")


def capture(scene, theme, width, height, focus=False):
    name = f"{scene}-{theme}-{width}x{height}" + ("-focus" if focus else "")
    png = OUTPUT / f"{name}.png"
    tree = OUTPUT / f"{name}.json"
    args = [BINARY, "--scene", scene, "--theme", theme, "--size", f"{width}x{height}",
            "--scale", "1", "--snap", png, "--tree", tree, "--settle"]
    if focus:
        script = OUTPUT / "focus.json"
        script.write_text(json.dumps([{"t": 0, "focus_key": SCENES[scene]}]))
        args.extend(["--script", script])
    with (OUTPUT / f"{name}.log").open("w") as stream:
        subprocess.run(args, stdout=stream, stderr=subprocess.STDOUT, check=True, timeout=120)
    data = json.loads(tree.read_bytes())
    controls = {e["key"]: e for e in data["elements"] if e.get("focusable")}
    if (struct.unpack(">II", png.read_bytes()[16:24]) != (width, height)
            or data["viewport"] != [width, height] or data["dark_system"] != (theme == "dark")
            or SCENES[scene] not in controls or any(not e.get("label") for e in controls.values())
            or (focus and not controls[SCENES[scene]]["focusVisible"])):
        raise ValueError(f"Check {tree} for incorrect size, theme, labels, scene or focus")
    check_layout(tree, data, controls)
    if scene == "observacao":
        # Identical names and address suffixes must still be visually distinguishable.
        expected = {"nº 1", "nº 2"} if sys.platform == "darwin" else {"AB0000000010", "CD0000000010"}
        refs = [e for e in data["elements"] if (e.get("key") or "").startswith("reference-")]
        if {e["text"] for e in refs} != expected:
            raise ValueError(f"{tree}: indistinguishable references")
        for ref in refs:
            row = controls[ref["key"].replace("reference-", "ble-")]
            x, _, w, _ = ref["rect"]
            if x + w > row["rect"][0] + row["rect"][2] or not row["label"].endswith(ref["text"]):
                raise ValueError(f"{tree}: reference outside its row or missing accessible label")
    print(name, flush=True)


if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    subprocess.run([BINARY, "--smoke-test"], check=True, timeout=90)
    for scene, theme, size in itertools.product(SCENES, ["light", "dark"], [(1024, 720), (640, 520)]):
        capture(scene, theme, *size)
    for theme in ["light", "dark"]:
        capture("regras", theme, 640, 520, focus=True)
