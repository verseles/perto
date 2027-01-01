# Perto · v0.2 preview

Perto lets you try a Bluetooth proximity policy with a virtual watch or
phone. It starts in **Simulação** every time, including at login. The
interface is in Brazilian Portuguese. **Perto cannot unlock your computer.**
Use your normal OS sign-in and keep recovery available. You never enter a
password in Perto.

| Download | Open after extraction | Native integration |
| --- | --- | --- |
| windows-x86_64.zip | `perto.exe` on Windows 10/11 x64 | Paired public BLE endpoints. Experimental local console lock with WTS confirmation. |
| macos-aarch64.zip | `Perto.app` on Apple Silicon | CoreBluetooth observation, calibration and predictions only. Permission and the app bundle are required. |
| linux-x86_64.tar.gz | `./perto` in a graphical session | BlueZ observation of paired public devices. Experimental locking on verified local GNOME and KDE sessions with logind and a responsive locker. |

Verify the SHA-256 digest before extraction. Actions downloads have an
outer ZIP containing the archive and checksum. The portable builds have no
distribution signature or Apple notarization. If execution is blocked,
follow your administrator's policy or build from source. The Linux package
targets Ubuntu 24.04 x64 with X11 or Wayland, xkbcommon, a Vulkan loader
and a working graphics driver. The simulator needs no radio.

## Try the policy

Choose a simulated device in **Configuração** and open **Teste**.
Use **Simular autenticação por senha**, move the device away and advance
the virtual clock. Bring it back, wait for confirmation using the time
buttons, then press the chosen key inside **Teste**. Each action is
simulated. An existing live monitor continues independently of this test.

## Observe before opting in

Only start **Procurar meu aparelho** if you want to use the radio. No companion
app, pairing change or device setup is required. Some phones and watches
cannot provide a stable signal. The name alone is insufficient. Select a
recognized device, open **Calibração** and choose **Iniciar guia**. Wait for
seven readings at the desk, move away during the 12-second gap, stay within
reception for seven more readings, then return. Review both directions in
**Somente leitura**. Recalibrate if the signals overlap.

**Ativar bloqueio real** is a separate opt-in where supported. Moving away
or losing all packets can lock the session. Walls and interference can
cause false locks. Packets can be spoofed or relayed. Keep normal screen
locking enabled. Neither proximity nor a key proves identity. Physical
devices and real locks still need operator validation.

Minimize to keep monitoring. Pause from **Início** or the tray, where
available. Choose **Desativar bloqueio**, **Voltar à simulação** or quit
to stop real actions. New observations and restarts need fresh consent.
macOS stays read-only because this build has no verified public interface
for both requesting and confirming a local lock.

**Configuração → Opções** offers startup after login, silent local alerts,
contrast, larger controls and reduced motion. Optional activity records
only event types and times, up to 256 entries for 1, 7 or 30 days. Disable
**Registrar atividade** to delete them. History and alerts default to off.
No telemetry is sent. Turn off startup before moving or deleting the app.

For source, tests and the manual Windows and Linux checklists, see the
[project repository](https://github.com/verseles/perto) at the commit
listed in `VERSION.txt`. The package includes the project license and
third-party notices.
