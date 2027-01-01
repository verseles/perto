# Perto v0.2 field validation

**Real-device validation is pending.** The matrix separates packaging,
windowing, synthetic inputs and physical behavior. A passing CI run has no
bearing on how often a particular phone advertises or whether a session
will really lock. Never use the machine you rely on for access as a test
target.

| Target | Checks performed without a physical device | Still needs a local operator |
| --- | --- | --- |
| Windows x64 | Native build, extracted executable, Rune and test doubles | Paired public advertisements, lock screen and WTS confirmation. See the [Windows checklist](windows-validation.md). |
| Apple Silicon | Native build, extracted bundle, privacy key, synthetic CoreBluetooth packet mapping and observation-only gate | App permission flow, actual CoreBluetooth reception and identity stability. No real lock path. |
| Linux x64 X11 | Extracted GUI on Xvfb. Private tray host, alerts, autostart file, synthetic BlueZ and missing-session fallback | Physical BlueZ plus GNOME and KDE sessions with logind |
| Linux x64 Wayland | Extracted GUI on GNOME Shell 48.7 and KWin 6.3.6 with virtual monitors. Frame and tray quit observed on each. | Physical BlueZ and the packaged app in a complete desktop login |
| Linux session protocol | Private D-Bus peers exercise both desktop interfaces, ownership, refusal, state disagreement and confirmation | A real lock on X11 |
| Linux lock on Wayland | GNOME Shell 46.0 and 50.1, KWin 5.27.11 and 6.6.7, each with its own locker and logind in a disposable container. The worker locked the session, saw both confirmations and the unlock. | Physical BlueZ, a graphics card and a typed sign-in |

The private Wayland probe read `GetActive` from KWin at both
`/org/freedesktop/ScreenSaver` and `/ScreenSaver`. Both returned false.
The GNOME ScreenSaver proxy reported an unavailable ScreenShield in the
isolated shell without GDM or logind. The probe never invokes `Lock`.
A private tray host verifies the menu protocol. A stock GNOME session may
hide the icon without a StatusNotifier host.

## Reproduce the isolated Linux checks

After the [build and packaging steps](../README.md#build-and-verify), install
`dbus-daemon xvfb xauth python3-gi python3-xlib` for the distribution's
Python 3.12+. Run on a disposable test worker. X11 is part of Linux CI.
The optional Wayland checks require the corresponding installed compositor
with virtual output support. Use GNOME Shell's own GJS proxy if packaged
separately (`--gnome-proxy PATH`).

```sh
/usr/bin/python3 scripts/linux_desktop.py --idle-seconds 60
/usr/bin/python3 scripts/wayland_desktop.py kde --require-locker
/usr/bin/python3 scripts/wayland_desktop.py gnome
```

The lock test needs rootless Podman on an Ubuntu host. It builds an image
with a desktop login and runs the [probe](../examples/lock_probe.rs) there.
The probe refuses to start outside a container.

```sh
cargo build --locked --example lock_probe
python3 scripts/desktop_session.py gnome
python3 scripts/desktop_session.py kde
```

It covers an app started by the desktop and a compositor that freezes for three
seconds before the departure. On GNOME it adds a screen that is blank but not
locked and a shell that answers late. `loginctl` opens the session again. The
radio is synthetic and nobody types a password. Add `--ubuntu 26.04` for
another release when the binary also runs there.

The X11 and Wayland harness extracts into a temporary home, launches its own display and
directs both D-Bus clients to a private daemon with no service activation.
The X11 test drives the package through its real controls and tray menu.
No hardware is discovered. The only supplied advertiser is a test peer.

One local x64 release build with the Rune CPU renderer, visible window and
Xvfb gave the following single-run readings. Each interval was 60 seconds
after a three-second settling period. CPU is process user plus system time
divided by elapsed time, as a percentage of one core. RSS is resident
memory at the end of the interval.

| Isolated scenario | CPU | RSS |
| --- | ---: | ---: |
| Simulation, first-use screen | 0.02% | 41.5 MiB |
| Read-only, synthetic BlueZ at 2.5 Hz with local activity and notifications enabled | 0.15% | 42.7 MiB |

These observations do not measure energy use, radio cost, other systems or
a minimized desktop. Treat them as a reproducible sanity check only.

## Field procedure

Use a consenting operator with a saved, recoverable, local test session.
Start with normal OS sign-in available. Keep OS security, pairing and device
settings unchanged. Run separate batches for each build, set of thresholds,
computer, watch or phone, desktop and power profile. Keep hardware notes
private. Use the same time window and environment for comparisons.

1. Launch normally. Confirm **Simulação**. Use **Configuração → Aparelho →
   Procurar meu aparelho**. Allow access only if you intend to observe.
   Check the read-only state. A permission failure, no working adapter or
   an unrecognized endpoint is an outcome worth recording.
2. Repeat discovery with the same device across visits, including with its
   screen asleep. Verify the same physical source by moving it independently
   of others. Use only the endpoint already recognized by the computer.
   Record failed identification too. Never match on name alone. On macOS
   the displayed number is local to one observation. It cannot establish
   identity across runs. Stop at observation if identification is uncertain.
3. Complete **Iniciar guia**. Keep the device at the desk for seven readings,
   move out during the 12-second gap, remain within reception for seven
   more and return until presence is stable. Check the central ranges.
   Repeat after any interruption or overlap. Keep a separate batch after
   changing thresholds. Use a representative dBm reading at each location
   if available. No conversion to distance is meaningful.
4. In open space, behind a wall and amid ordinary radio traffic, repeat
   equal-duration trials. Stay at the desk, leave while visible, then leave
   reception with a healthy adapter. Also interrupt an exit and return
   before its deadline. Re-establish stable presence before each trial.
   Count predictions while observing. No actual lock is expected. Test
   pause and resume from the tray where available. Pause must cancel a
   countdown. Stop the observation if pause or identification is unreliable.
5. Measure idle process CPU and resident memory over the same interval at
   rest. Record system power only when an appropriate meter is available.
   Keep other workloads, screen state and power source fixed and measure
   an OS-only baseline separately. Do not infer watts from CPU usage.
6. **Optional lock trials require separate, explicit local consent.** Only
   continue on Windows or a verified Linux session after reliable previews.
   If the option is unavailable, retain the reason and stop. Save all work.
   Enable **Ativar bloqueio real** only at the desk. Check the actual lock
   screen, one request per departure and system confirmation within five
   seconds. On Linux verify a local active user session, the desktop locker
   and logind's LockedHint. A D-Bus reply alone is insufficient. Stop on
   any mismatch, false lock, unexpected resume or reopen. Recover through
   the OS. Return must never unlock the computer. A manual sign-in away
   from the device requires another stable visit before a new exit.
7. Pause, disable real locking, stop observation and quit. Reopen in
   simulation. Check optional startup and notifications separately on a
   disposable profile, undoing any options you enabled. Check that turning
   off **Registrar atividade** removes the local event file. Retain skipped
   cases as pending. Do not treat them as successful trials.

## Offline report

The app sends no report. This optional Python tool reads operator-entered
CSV data only. It never inspects a radio, login session or activity file.
Keep data outside Git. Use one CSV per batch. Write the header once and
append one record for each completed attempt. Use UTF-8 and a decimal point.

```sh
python3 scripts/field_report.py --template > target/field.csv
# After filling in the sheet locally
python3 scripts/field_report.py --input target/field.csv > target/field-summary.json
```

| Columns | Meaning |
| --- | --- |
| desktop | windows, macos, gnome-wayland, kde-wayland, gnome-x11 or kde-x11 |
| device, environment | watch or phone. Use open, wall or interference. |
| mode, scenario | preview or armed. Use identify, stay, depart or silence. A short interrupted exit with no expected action is a stay. |
| stable | 1 for a stable reference. Record failed identification as 0 in a preview identify trial. Only proceed with stable references. |
| actions, confirmed | Counts of predictions in preview or submitted requests in armed mode. Count actual system confirmations separately. Use 0 confirmations in preview. |
| unexpected_resumes, unexpected_reopens | Count monitoring resumptions without an operator action and unexpected OS session openings separately. Investigate each occurrence. A normal sign-in is neither. |
| desk_dbm, away_dbm | Optional representative readings at the two locations |
| action_ms, confirm_ms, reacquire_ms | Optional elapsed milliseconds from crossing the marked exit point to first action, from request to confirmation and from return to stable presence. Use a monotonic timer. Leave unknown timings blank. |
| idle_seconds, cpu_pct, rss_mib, power_mw | Optional timed stay measurements. Use a positive duration, mean CPU as a percentage of one core, final process RSS in MiB and mean measured system power in mW. |

The first ten columns are required. Never include names, addresses, device
IDs, credentials, packet dumps or free text. The script rejects extra columns,
impossible mode combinations and invalid values. Each output group retains
its trial count. Divide the affected trial count by the matching group count
for a rate. Count duplicates separately from affected trials. Distinguish
missed actions from unconfirmed requests and confirmed false locks. Use
identify trials for the recognition rate. Each measurement includes its own
sample count, median and nearest-rank 95th percentile. Missing measurements
remain null. Small samples cannot establish reliability.
