# Perto

Try a Bluetooth proximity policy on a virtual clock. Walk a simulated watch
or phone away from your desk, advance time and see why the session would lock
or reopen. Perto is a native Rust and [Rune](https://github.com/anomalyco/rune)
desktop app with a Brazilian Portuguese interface.

**v0.1 preview** starts in simulation on every launch. Windows users with
compatible hardware may opt into real local locking. **Perto cannot unlock
your computer.** Always keep your normal operating system sign-in and
recovery methods available.

![Native Rune home screen with a simulated watch and recent activity](docs/screenshots/inicio.png)

## Supported desktops

| Platform | Simulation, preferences and rules | Live BLE observation and locking | Portable demo |
| --- | --- | --- | --- |
| Windows x64 | Yes | Experimental, explicit opt-in, local console only | ZIP with `perto.exe` |
| macOS Apple Silicon | Yes | Unavailable | ZIP with `Perto.app` |
| Linux x64 | Yes | Unavailable | `tar.gz` with `perto` |

All four return modes are simulations. A physical Windows adapter, a
compatible advertiser and actual session notifications still need
[manual validation](docs/windows-validation.md). Automated tests use fakes
and never lock the host. There is no companion app, background service,
login provider or privileged installation.

## Run a demo

Download the matching `package-…` artifact from a successful [Tests
run](https://github.com/verseles/perto/actions/workflows/tests.yml) or
[check this PR](https://github.com/verseles/perto/pull/1/checks). Extract
the outer Actions ZIP first. It contains the portable archive and its
`.sha256` file. Compare that digest with the archive before extracting.
For Windows use `Get-FileHash -Algorithm SHA256 .\perto-v0.1.0-windows-x86_64.zip`.
For macOS use `shasum -a 256 -c perto-v0.1.0-macos-aarch64.zip.sha256`.
For Linux use `sha256sum -c perto-v0.1.0-linux-x86_64.tar.gz.sha256`.

Open the extracted executable or app bundle. On Linux, run `./perto` in a
graphical session. The Linux build targets Ubuntu 24.04 x64 with X11 or
Wayland. Packages have no distribution signature or Apple notarization.
Follow your organization's policies if execution is blocked. You can also
build from source.

1. On **Primeiro uso**, select **Meu relógio** or **Meu celular**. Start
   with **Testar regras** for the default thresholds. **Calibrar sinal**
   optionally simulates new measurements at and away from the desk.
2. In **Teste**, choose **Simular autenticação por senha** to start a new
   simulated session. There is no password field. Choose **Afastar aparelho**
   and advance by the displayed countdown. The virtual clock advances only
   through simulation actions. Movement feeds two seconds of samples.
3. Choose **Trazer de volta**, advance through the return countdown, then
   press **Space** with the test window focused. Try a wrong key, a manual
   lock, a missing signal, sleep or a long absence. Read **Histórico do teste**
   for the time and reason behind each decision.
4. Use **Configuração → Regras** to change conditions. The return choices in
   order are **Tecla específica** (Space, Enter, P or F8), **Qualquer tecla**,
   **Automaticamente** and **Somente senha**. Held keys, auto-repeat and
   earlier presses cannot authorize a return. Only keys in the focused test
   window count. A missing shortcut forces simulated password authentication.

The window follows the system theme. Tab and Shift+Tab move focus, Enter
activates a control, and smaller windows scroll. **Início** shows the selected
device, RSSI, monitoring switch, rules and recent activity.

| Return rules | Simulated session awaiting a key |
| --- | --- |
| ![Native configuration and deadlines](docs/screenshots/regras.png) | ![Native test screen in dark mode](docs/screenshots/teste.png) |

## How decisions work

- The median uses up to five readings less than three seconds old. Other
  devices, out-of-order data and duplicates are ignored. Signal strength
  is measured in dBm. It cannot reliably be converted to distance.
- Defaults are **−72 dBm or weaker for 10 s** to leave and **−58 dBm or
  stronger for 3 s** to return. The thresholds must stay at least 6 dB apart.
  The middle band interrupts continuous timers while preserving stable
  presence. A return needs fresh evidence after a confirmed Perto lock.
  Losing proximity revokes any pending key authorization.
- **8 hours** since the last simulated password and **30 minutes** since
  departure are independent limits. At either deadline the next return
  requires a password. Expiry alone leaves an open session open. Changing a
  limit cannot revive expired permission. Only a new simulated password
  renews it. Sleep counts. Manual or external locks, logout, restart, device
  changes, hibernation, uncertain time and, by default, sleep require a
  simulated password.
- Monitoring needs stable initial presence. Losing all packets from the
  selected device while the adapter remains healthy can trigger one lock
  request after the exit delay. A radio, permission, reader or session error
  stops live operation. Pause cancels countdowns. A manual login away from
  the device needs a new desk visit before another departure can lock.

## Windows observation and calibration

Start with **Configuração → Aparelho → Observar Bluetooth** on a local
Windows 10/11 x64 desktop. **Somente leitura** previews decisions. The
passive Windows LE watcher accepts only repeatedly observed public addresses
that uniquely match existing paired endpoints. Advertising names are labels.
Many watches and phones rotate private addresses or stop advertising while
connected. An empty list can be normal. Use simulation if there is no stable
reference. No change to a device is required.

1. Select a device and open **Calibração**. Measure seven readings at the
   desk and seven outside the work area. Take the second measurement while
   advertisements are still visible. Repeat if the two central ranges overlap
   too much. The app proposes thresholds and rejects incompatible settings.
   A pause, session change, 15 seconds without a first reading or a 3-second
   gap during capture discards the unfinished series. Repeat that step.
2. Return to the desk and verify both directions in read-only mode. **Início**
   shows the countdown and keeps the latest predicted lock on your return. If you
   explicitly want Windows to lock, read the warning and choose **Ativar
   bloqueio real** only after stable presence. The app calls
   [LockWorkStation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-lockworkstation)
   once and waits up to five seconds for a WTS lock notification. Missing
   confirmation or a refusal disables the monitor.
3. Sign back in through Windows. Minimize to keep observing. **Teste** is
   isolated, and an already enabled live monitor continues independently.
   To stop real actions, pause from **Início**, disable locking in
   **Calibração**, go back to simulation or quit Perto. Live selection,
   measurements and consent never survive a restart.

**Security limits.** Walls, interference and body position can cause false
locks or missed departures. A left-behind device can keep signaling. BLE
addresses and packets can be spoofed, replayed or relayed. Neither signal
strength nor a key press proves identity. Keep the operating system's own
locking and recovery protections enabled. Perto never stores or enters a
password, changes authentication policy or captures global keys.

## Preferences and source

Versioned JSON stores only setup completion, the simulated example and
validated rules. Writes atomically replace `perto/preferences.json` under
`%APPDATA%` on Windows, `~/Library/Application Support` on macOS or
`$XDG_CONFIG_HOME` (normally `~/.config`) on Linux. Invalid settings
disable live actions. Use **Restaurar padrões** to replace them. Devices,
key events, authorization and history stay in memory.

The [HTML prototype](docs/Perto.html) is a design reference. The app embeds
[expanded SVGs](assets) and runs no HTML or JavaScript. The [policy](src/policy)
receives typed events and elapsed time. The [simulator](src/simulator.rs)
owns a virtual clock. The [live controller](src/monitor.rs) owns separate
signal and lock-only adapters. [WinRT and Win32](src/windows) are isolated
behind Windows configuration.

## Build and verify

Install Git and [rustup](https://rustup.rs/). The toolchain file selects
Rust 1.99.1 with rustfmt and Clippy. Cargo uses the pinned Rune
[dev revision](https://github.com/anomalyco/rune/commit/30b96828954d5882cab73bfe4aecc83af979a3a8)
and the checked-in lockfile. Use the MSVC C++ build tools and Windows SDK
on Windows or Xcode command line tools on macOS. On Ubuntu 24.04 install
`build-essential libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
libx11-xcb1 libvulkan1 mesa-vulkan-drivers`.

```sh
cargo run --locked
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release
cargo run --locked -- --smoke-test
cargo run --locked -- --scene inicio --snap target/inicio.png --settle
cargo run --locked -- --scene regras --tree target/regras.json
```

For a full rehearsal use Python 3.12+ after the debug and release builds.

```sh
python -m unittest discover -s scripts -v
python scripts/dependencies.py
python scripts/diagnostics.py
python scripts/dist.py package
```

The smoke test clicks Rune controls without a native session. Diagnostics
produce headless PNGs, trees and logs in `target/diagnostics` for both themes
at 1024×720 and 640×520, including keyboard focus. The packaging script
checks the native host, embeds instructions, version, architecture, commit
and licenses, extracts the archive and smoke-tests the release executable.

## CI and releases

[Quality](.github/workflows/quality.yml) checks formatting, Clippy, workflow
syntax, pinned sources, registry checksums and release validation tests.
[Tests](.github/workflows/tests.yml) builds the three native packages in
parallel and verifies the set on pull requests and pushes to `main`.
Diagnostics and portable builds are available for 14 days. Each workflow
also supports manual dispatch.

For a publishing rehearsal, manually run [Release](.github/workflows/release.yml)
on a **branch**. It only produces test artifacts. A release requires an
existing SemVer tag matching Cargo, for example `v0.1.0` or `v0.1.0-rc.1`.
The workflow validates the commit, tests and packages each platform
independently, then one job verifies all three manifests and digests, generates
`SHA256SUMS` and publishes the [release notes](docs/RELEASE.md). Prereleases
are marked accordingly. Failed jobs can be rerun in the same run while the
other artifacts are retained. If a release already exists, publication stops
for inspection. No deployment credentials or certificates are needed to
test a PR.

[MIT license](LICENSE) · [MVP scope](PLAN.md)
