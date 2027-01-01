# Perto

Try a Bluetooth proximity policy on a virtual clock. Walk a simulated watch
or phone away from your desk, advance time and see why the session would lock
or reopen. Perto is a native Rust and [Rune](https://github.com/anomalyco/rune)
desktop app with a Brazilian Portuguese interface.

**v0.2 preview** starts in simulation every time. Observe a compatible
Bluetooth LE device, calibrate its signal and review predicted decisions
before considering real locking. **Perto cannot unlock your computer.**
Always keep your operating system's sign-in and recovery methods available.

![Native Rune home screen with a simulated watch and recent activity](docs/screenshots/inicio.png)

## Supported desktops

Every package includes the virtual clock, four simulated return modes,
preferences and a guided calibration. Live features are experimental.

| Platform | Read-only BLE | Optional real lock | Portable demo |
| --- | --- | --- | --- |
| Windows x64 | Advertisements from any device nearby | Local console with WTS confirmation | ZIP with `perto.exe` |
| macOS Apple Silicon | CoreBluetooth in the app bundle, with permission | Unavailable. Observation and predictions only | ZIP with `Perto.app` |
| Linux x64 | BlueZ with a powered adapter and paired public address | Verified local GNOME or KDE session on Wayland or X11, with logind and the desktop locker | `tar.gz` with `perto` |

See the [platform checks and limitations](docs/native-integration.md).
[Physical devices and real locks](docs/field-validation.md) still need
operator validation. Automated tests use isolated inputs and never lock
the host. No companion app, privileged service or login provider is required.
The [original Windows MVP](https://github.com/verseles/perto/pull/1) and
[phase 2](https://github.com/verseles/perto/pull/2) can be reviewed separately.

## Run a demo

Download the matching `package-…` artifact from a successful [Tests
run](https://github.com/verseles/perto/actions/workflows/tests.yml) or
[check this PR](https://github.com/verseles/perto/pull/2/checks). Extract
the outer Actions ZIP first. It contains the portable archive and its
`.sha256` file. Compare that digest with the archive before extracting.
For Windows use `Get-FileHash -Algorithm SHA256 .\perto-v0.2.0-windows-x86_64.zip`.
For macOS use `shasum -a 256 -c perto-v0.2.0-macos-aarch64.zip.sha256`.
For Linux use `sha256sum -c perto-v0.2.0-linux-x86_64.tar.gz.sha256`.

Open the extracted executable or app bundle. On Linux, run `./perto` in a
graphical session. The Linux build targets Ubuntu 24.04 x64 with X11 or
Wayland. Packages have no distribution signature or Apple notarization.
Follow your organization's policies if execution is blocked. You can also
build from source.

1. On **Primeiro uso**, select **Meu relógio** or **Meu celular**. Start
   with **Testar regras** for the default thresholds. **Calibrar sinal**
   opens the optional guide. Choose **Iniciar guia**, **Simular saída**
   and **Simular volta** to rehearse both measurements.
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

## Live observation and calibration

1. Start **Configuração → Aparelho → Procurar meu aparelho** in a local
   graphical session. **Somente leitura** previews decisions. On macOS
   launch `Perto.app` and approve Bluetooth access only if you want it.
   On Linux a missing local session or locker can restrict observation
   to predictions. An unavailable radio or permission failure shows a reason.
2. Bring your watch or phone close to the computer, see which signal rises
   and select that row. Windows and macOS list every device nearby, paired or
   not, so other people's devices appear too. Linux still lists paired devices
   with a fixed address only. After you choose, Perto says whether it can
   follow the device. One whose address rotates can be measured but never
   armed. Windows recognizes a paired phone even when its address rotates.
   No device configuration changes are needed.
3. In **Calibração**, choose **Iniciar guia**. Keep your usual desk position
   for seven readings. Move away during the next 12 seconds. The second
   series starts automatically. Stay within reception for seven more
   readings, then return to the desk until presence is confirmed. You can
   also measure each position separately. A session change, pause, 15
   seconds without an initial reading or a three-second gap interrupts
   capture. Repeat any incomplete series. Poorly separated ranges or
   incompatible thresholds prevent arming.
4. Before arming, test both directions and an interrupted departure in
   observation. Check the countdown and last predicted lock in **Início**.
   Read the [field procedure](docs/field-validation.md) and the
   [Windows checklist](docs/windows-validation.md) where applicable.
5. Only if you want this computer to lock, read the warning and choose
   **Ativar bloqueio real** after stable presence. Windows uses
   [LockWorkStation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-lockworkstation).
   Linux requests the desktop locker and checks both it and logind. A
   successful request still needs system confirmation within five seconds.
   Failures stop the monitor. Sign back in through your operating system.

**Teste** is isolated. An already enabled live monitor continues
independently. Minimize the window to keep monitoring. Pause from
**Início** or the tray to cancel a countdown. Choose **Desativar bloqueio**
for observation only. Use **Voltar à simulação** or quit to stop observing.
Selection, samples and live consent never survive a restart.

**Security limits.** Walls, interference and body position can cause false
locks or missed departures. A left-behind device can keep signaling. BLE
addresses and packets can be spoofed, replayed or relayed. Neither signal
strength nor a key press proves identity. Keep the operating system's own
locking and recovery protections enabled. Perto never stores or enters a
password, changes authentication policy or captures global keys.

## Desktop options and privacy

Open **Configuração → Opções**. Autostart, alerts and history default
to off. **Perto has no telemetry.**

- Where available, the tray menu can open the window, pause or resume
  monitoring, stop observation and quit. It cannot arm real locking.
  GNOME may need a StatusNotifier host to display the icon.
- **Iniciar com o sistema** opens the app in simulation after login.
  Rune uses the current user's Run entry on Windows, an XDG autostart
  file on Linux or SMAppService on macOS 13+ where supported. The OS can
  require approval. Disable this option before moving or deleting the app.
- **Notificações** opts into silent local alerts for predictions, confirmed
  locks and failures. The operating system controls delivery, permissions
  and its own notification history. The messages contain no device details.
- **Registrar atividade** stores event types and times on this computer in
  `activity.json`. Choose 1, 7 (default) or 30 days. At most 256 entries
  are kept. A weak or missing signal is recorded only if it leads to a
  prediction or a lock attempt. Expiry runs at startup, on updates and every minute while the
  app is open. **Ver atividade** lets you review or clear events. Disabling
  recording deletes the file. The simulator's history stays in memory.
- **Alto contraste**, **Controles maiores** and **Reduzir movimento**
  adapt the interface. Keyboard focus stays visible in scrollable views.

| Calibration guide in simulation | Desktop options |
| --- | --- |
| ![Measured ranges and thresholds](docs/screenshots/guia.png) | ![Startup, notifications, privacy and accessibility](docs/screenshots/opcoes.png) |

Versioned `preferences.json` stores the simulated example, setup status,
validated rules and options. Perto migrates older preferences with optional
collection off. Files are local to `%APPDATA%\perto` on Windows,
`~/Library/Application Support/perto` on macOS or `$XDG_CONFIG_HOME/perto`
(normally `~/.config/perto`) on Linux. Writes are atomic. Invalid settings
disable live actions. Use **Restaurar padrões** to replace them. Perto
never writes live device IDs, raw readings, key events or authentication
credentials to preferences or activity.

## Source

The [HTML prototype](docs/Perto.html) is a design reference. The app embeds
[expanded SVGs](assets) and runs no HTML or JavaScript. The [policy](src/policy)
takes typed events and elapsed time. The [simulator](src/simulator.rs) owns
a virtual clock. The [monitor](src/monitor.rs) runs on a separate
[worker](src/worker.rs) with platform-specific radio and session adapters
for [Windows](src/windows), [Linux](src/linux) and [macOS](src/macos).

## Build and verify

Install Git and [rustup](https://rustup.rs/). The toolchain file selects
Rust 1.99.1 with rustfmt and Clippy. Cargo uses the pinned Rune
[dev revision](https://github.com/anomalyco/rune/commit/30b96828954d5882cab73bfe4aecc83af979a3a8)
and the checked-in lockfile. Use the MSVC C++ build tools and Windows SDK
on Windows or Xcode command line tools on macOS. On Ubuntu 24.04 install
`build-essential libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
libx11-xcb1 libvulkan1 mesa-vulkan-drivers dbus-daemon`. Live Linux
observation additionally requires an existing BlueZ service.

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
The [Linux desktop harness](docs/field-validation.md#reproduce-the-isolated-linux-checks)
adds private X11 and optional Wayland checks. The same document includes
an offline report for operator-entered trials. Keep field data outside Git.

## CI and releases

[Quality](.github/workflows/quality.yml) checks formatting, Clippy, workflow
syntax, pinned sources, registry checksums and tests for release gates and field summaries.
[Tests](.github/workflows/tests.yml) builds the three native packages in
parallel and verifies the set on pull requests and pushes to `main`.
Diagnostics and portable builds are available for 14 days. Each workflow
also supports manual dispatch.

For a publishing rehearsal, manually run [Release](.github/workflows/release.yml)
on a **branch**. It only produces test artifacts. A release requires an
existing SemVer tag matching Cargo, for example `v0.2.0` or `v0.2.0-rc.1`.
The workflow validates the commit, tests and packages each platform
independently, then one job verifies all three manifests and digests, generates
`SHA256SUMS` and publishes the [release notes](docs/RELEASE.md). Prereleases
are marked accordingly. Failed jobs can be rerun in the same run while the
other artifacts are retained. If a release already exists, publication stops
for inspection. No deployment credentials or certificates are needed to
test a PR.

[MIT license](LICENSE) · [Execution plan](PLAN.md)
