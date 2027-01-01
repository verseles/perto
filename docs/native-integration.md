# Live observation and lock boundaries

Perto owns one unprivileged worker per explicit observation. There is no
radio access in the simulator, diagnostics or packaged smoke test. The
worker consumes a typed stream of advertisements and session notices.
The only native session action in the interface is a request to lock.
The return policy in **Teste** has its own clock and no native adapter.

## Selection and consent

The list requires at least three packets spanning a second, a latest
packet less than three seconds old and an unambiguous local reference.
Advertisements from different references never share a signal window.
Names are untrusted labels. The Windows and Linux lists use the last six
address digits for recognition and show the full public address when two
visible suffixes collide. macOS shows a number valid within one observation.
No live identifier or raw sample is saved. The two resulting numeric rule
thresholds can be saved as preferences.

Selection starts in read-only mode. A compatible session, separated
calibration ranges, fresh stable presence and **Ativar bloqueio real** are
all required to arm. Edits to rules, a different device or a new calibration
disarm the worker. Pause cancels countdowns. Changing devices preserves a
pause. A queued UI change can veto a request during a slow native query.
A submitted request is pending until the OS confirms it. The five-second
deadline cannot be cleared by changing devices. A refusal, an ambiguous
session change or a missing confirmation stops the monitor. No automatic
retry follows. An ordinary sign-in requires a fresh visit and departure
before another request.

## Windows x64

The [Windows implementation](../src/windows) uses
[DeviceInformation](https://learn.microsoft.com/uwp/api/windows.devices.enumeration.deviceinformation)
and an active
[BluetoothLEAdvertisementWatcher](https://learn.microsoft.com/uwp/api/windows.devices.bluetooth.advertisement.bluetoothleadvertisementwatcher).
The scan asks nearby devices for the name they advertise and lists all of
them. A public or static random address identifies a device for the whole
observation. Resolvable and private random addresses rotate, so those
devices can be measured but not armed. Windows resolves the rotating address
of a paired device, so its packets arrive with the address of the pairing.
The device watcher, radio state and bounded event queue guard against
stale identity and reader faults. Addresses can still be spoofed.

Before submitting [LockWorkStation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-lockworkstation)
the worker verifies that this is the unlocked, active local console.
A successful return is asynchronous. The monitor waits for the current
session's [WTS lock notification](https://learn.microsoft.com/windows/win32/termserv/wm-wtssession-change).
Actual hardware and session transitions require the
[Windows procedure](windows-validation.md).

## Linux x64

The [BlueZ client](../src/linux/bluez.rs) chooses a powered adapter with
the largest catalog of unique paired public addresses. It requests LE
discovery through [Adapter1](https://bluez.readthedocs.io/en/latest/adapter-api/).
Only new [Device1](https://bluez.readthedocs.io/en/latest/device-api/)
RSSI changes count. Cached values in GetManagedObjects cannot establish
presence. BlueZ and adapter firmware may coalesce repeated values.
A device can appear paired but supply too few updates. Never enable real
locking in that situation. The worker checks adapter health during silence
and stops only its own discovery session on exit.

The [session client](../src/linux/session.rs) uses
[logind](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html)
to resolve the caller's active local graphical user session and user ID.
It checks the session type, owner, remote flag and lock hint. Desktops start
apps from the systemd user manager, where the PID belongs to no session. In
that case the client tries `XDG_SESSION_ID` and then the user's `Display`
session, which must pass the same checks. It also starts the GNOME locker's
on-demand bus service if needed and verifies that the desktop service belongs to
this user and initially reports inactive. A missing or uncertain check
limits the app to observation.

| Desktop | Session bus service | Object path |
| --- | --- | --- |
| GNOME | `org.gnome.ScreenSaver` | `/org/gnome/ScreenSaver` |
| KDE | `org.freedesktop.ScreenSaver` | `/org/freedesktop/ScreenSaver` or `/ScreenSaver` |

Perto sends `Lock` to the verified desktop service. It requires both
`GetActive` and logind's `LockedHint` to report locked before recording
confirmation. They can change in either order. GNOME replies to `Lock` only
after its animation, so a slow reply counts as a submitted request and the
five-second confirmation deadline applies. A screen may blank without
locking, and a busy desktop may leave its locker silent. The monitor keeps
running and can still request the lock. It stops after ten seconds of silence,
after a lock hint that the locker contradicts for two seconds or when a
service changes owner. These reports are evidence of OS state and do
not establish who is at the keyboard. Test each desktop with its actual
lock policy using the [field procedure](field-validation.md). No service
is installed and the app never changes the lock policy.

## macOS Apple Silicon

The [CoreBluetooth bridge](../src/macos) runs a serial delegate and a
bounded packet queue. Launch the extracted app bundle. Its Info.plist
contains [NSBluetoothAlwaysUsageDescription](https://developer.apple.com/documentation/bundleresources/information-property-list/nsbluetoothalwaysusagedescription).
A bare CLI binary refuses observation before accessing the radio.
[CBCentralManager](https://developer.apple.com/documentation/corebluetooth/cbcentralmanager)
scans with [duplicate filtering disabled](https://developer.apple.com/documentation/corebluetooth/cbcentralmanagerscanoptionallowduplicateskey).
The complete [CBPeer identifier](https://developer.apple.com/documentation/corebluetooth/cbpeer/identifier)
maps to a temporary number. The app makes no promise of identity continuity
across observations. It never connects to a peripheral.

**Read-only by design on this platform.** The documented APIs reviewed
do not give this unprivileged desktop app both a request to lock the
current local session and a reliable confirmation of that same lock.

- [NSWorkspace session notifications](https://developer.apple.com/documentation/appkit/nsworkspace/sessiondidresignactivenotification)
  describe a user session switching out.
- [CGSessionCopyCurrentDictionary](https://developer.apple.com/documentation/coregraphics/cgsessioncopycurrentdictionary%28%29)
  returns information about the caller's window server session. It does
  not provide a command to lock it.
- [LAContext](https://developer.apple.com/documentation/localauthentication/lacontext)
  evaluates authentication policies for an app.
- [DeviceLockCommand](https://developer.apple.com/documentation/devicemanagement/devicelockcommand)
  is a remote device-management command. It falls outside the local app's scope.

Perto therefore supports observation, calibration and predictions in the
bundle. Both the UI and the controller prohibit arming. There are no private
locking calls, synthetic login keystrokes, password fields or policy changes.
