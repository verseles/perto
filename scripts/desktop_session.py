"""Lock and unlock a real GNOME or KDE session inside a disposable Podman container.

Build the probe first with `cargo build --locked --example lock_probe`. The
container uses this host's Ubuntu release by default, so the binary fits.
Nothing here touches the host's session, radio or buses.
"""

import argparse
from pathlib import Path
import platform
import subprocess
import time
import uuid

HERE = Path(__file__).resolve().parent
PROBE = HERE.parent / "target/debug/examples/lock_probe"
BUS = "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus"
LOCKER = {
    "gnome": ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver"),
    "kde": ("org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"),
}
COMPOSITOR = {"gnome": "gnome-shell", "kde": "kwin_wayland"}
SHELL = ("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell")
# Blank long before locking. Without it GNOME locks at once when animations are off.
DELAY = """new imports.gi.Gio.Settings({schema_id: 'org.gnome.desktop.screensaver'})
    .set_uint('lock-delay', 3600)"""
# Stop answering for 1.2 s as soon as the shell locks, like a busy desktop.
BUSY = """Main.screenShield.connect('locked-changed', () => {
    const start = Date.now();
    while (Main.screenShield.locked && Date.now() - start < 1200);
}); 1"""


class Session:
    def __init__(self, name, desktop):
        self.name = name
        self.locker = LOCKER[desktop]
        self.compositor = COMPOSITOR[desktop]

    def run(self, *args, **options):
        return subprocess.run(["podman", "exec", self.name, *args], text=True,
                              stdout=subprocess.PIPE, timeout=30, **options)

    def user(self, *args):
        return ["runuser", "-u", "tester", "--", "env", "XDG_RUNTIME_DIR=/run/user/1000", BUS, *args]

    def call(self, target, method, *args, check=True):
        dest, path, interface = target
        return self.run(*self.user("gdbus", "call", "--session", "-d", dest, "-o", path,
                                   "-m", f"{interface}.{method}", *args), check=check).stdout.strip()

    def evaluate(self, script):
        result = self.call(SHELL, "Eval", script)
        assert result.startswith("(true"), result

    def logind(self):
        for line in self.run("loginctl", "list-sessions", "--no-legend").stdout.splitlines():
            number, _, user, *_ = line.split()
            properties = self.run("loginctl", "show-session", number).stdout.splitlines()
            if user == "tester" and "Type=wayland" in properties:
                return number, dict(p.split("=", 1) for p in properties)
        return None

    def wait(self):
        for _ in range(60):
            if self.logind() and self.call(self.locker, "GetActive", check=False) == "(false,)":
                return
            time.sleep(1)
        raise RuntimeError("The desktop session did not start")

    def scenario(self, label, *args, armed=None):
        # Start the probe the way both desktops start an app, from the user manager.
        command = ["podman", "exec", self.name, *self.user(
            "systemd-run", "--user", "--pipe", "--wait", "--collect", "--quiet",
            "/probe", *args)]
        seen = []
        with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as probe:
            for line in probe.stdout:
                seen.append(line.strip())
                if seen[-1] == "ARMED" and armed:
                    armed()
                if seen[-1] == "LOCKED":
                    number, properties = self.logind()
                    assert properties["LockedHint"] == "yes", properties
                    assert self.call(self.locker, "GetActive") == "(true,)"
                    self.run("loginctl", "unlock-session", number, check=True)
        if seen != ["ARMED", "REQUESTED", "LOCKED", "UNLOCKED"] or probe.returncode:
            raise RuntimeError(f"{label}: {seen}")
        print(f"{label}: locked, confirmed and unlocked", flush=True)

    def blank(self):
        before = self.logind()[1]["LockedHint"]
        self.call(self.locker, "SetActive", "true")
        after = self.logind()[1]["LockedHint"]
        assert (before, after) == ("no", "no"), f"LockedHint {before} then {after}"


    def stall(self):
        pids = self.run("pidof", self.compositor, check=True).stdout.split()
        self.run("kill", "-STOP", *pids, check=True)
        time.sleep(3)
        self.run("kill", "-CONT", *pids, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    release = platform.freedesktop_os_release()
    parser.add_argument("desktop", choices=LOCKER)
    parser.add_argument("--ubuntu", default=release["VERSION_ID"], help="Ubuntu release to test")
    args = parser.parse_args()
    desktop, version = args.desktop, args.ubuntu
    image = f"localhost/perto-{desktop}:{version}"
    subprocess.run(["podman", "build", "--quiet", "--tag", image, "--build-arg",
                    f"BASE=docker.io/library/ubuntu:{version}", "--file",
                    HERE / f"session/{desktop}.Containerfile", HERE / "session"],
                   check=True, stdout=subprocess.DEVNULL)
    name = f"perto-{desktop}-{uuid.uuid4().hex[:8]}"
    subprocess.run(["podman", "run", "--detach", "--rm", "--name", name, "--systemd=always",
                    # Polkit drops privileges in its own namespace. These stay in this one.
                    "--cap-add=SYS_ADMIN,NET_ADMIN", "--shm-size=512m",
                    "--volume", f"{HERE}:/scripts:ro", "--volume", f"{PROBE}:/probe:ro", image],
                   check=True, stdout=subprocess.DEVNULL)
    try:
        session = Session(name, desktop)
        session.wait()
        version = session.run(*session.user(session.compositor, "--version"), check=True)
        print(version.stdout.strip().splitlines()[-1], flush=True)
        session.scenario("App started by the desktop")
        session.scenario("Frozen desktop", "--wait", armed=session.stall)
        # KDE has no state between open and locked.
        if desktop == "gnome":
            session.evaluate(DELAY)
            session.scenario("Blank screen", "--wait", armed=session.blank)
            session.evaluate(BUSY)
            session.scenario("Shell busy while locking")
    finally:
        subprocess.run(["podman", "rm", "--force", name], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
