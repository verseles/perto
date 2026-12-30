# Perto · v0.1 preview

Perto is a desktop proximity simulator with a Brazilian Portuguese interface.
It starts in simulation. All return modes, key handling and password events in
**Teste** are simulated. You never enter a real password in Perto.

| Download | Start after extraction | Native capabilities |
| --- | --- | --- |
| windows-x86_64.zip | Open `perto.exe` | Simulator and experimental, opt-in locking of the local Windows session |
| macos-aarch64.zip | Open `Perto.app` on Apple Silicon | Simulator only |
| linux-x86_64.tar.gz | Run `./perto` on a graphical desktop | Simulator only |

These are portable demonstration builds, without a distribution signature
or Apple notarization. Verify the SHA-256 checksum before opening. If your
system blocks execution, follow your administrator's policy or build from
source. Linux builds target Ubuntu 24.04 x64 with X11 or Wayland, xkbcommon,
a Vulkan loader and a working graphics driver.

Choose a simulated watch or phone in **Configuração**, then open **Teste**.
Use **Simular autenticação por senha**, move the device away and advance the
virtual clock. Bring it back, wait for confirmation using the time buttons,
then press the selected key inside **Teste**. No computer is locked by these
controls.

Windows live mode requires a supported paired device that already advertises
with a stable public Bluetooth LE address. Start in read-only mode. Measure
both locations and check predicted decisions before explicitly enabling
locking. Hardware validation is pending. Minimize to keep monitoring or exit
to stop. Perto cannot unlock your computer. Keep your normal system sign-in
available. Signal strength can fluctuate and advertisements can be spoofed
or relayed. Neither a nearby device nor a key press proves identity.

See [Perto](https://github.com/verseles/perto) for build instructions and
the [manual Windows checklist](https://github.com/verseles/perto/blob/main/docs/windows-validation.md).
The package includes the project license and third-party notices.
