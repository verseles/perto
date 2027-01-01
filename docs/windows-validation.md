# Windows x64 manual validation

**Pending on real hardware.** Automated jobs build the Windows app, drive the
Rune runtime and test the controller with fakes. None of those jobs access a
radio, change a sign-in setting or call the Windows lock API.

Run this checklist only as the operator of an authorized local test session on
Windows 10/11 x64. Save your work and verify that you can sign in through
Windows without Perto. Use a device that is already paired and observable.
Leave pairing, phone, watch, UAC, disk encryption and authentication policies
unchanged. Do not use a remote desktop session.

## 1. Start in observation

1. Record the Windows version, Perto commit, adapter and device model. Keep
   account names, device addresses, credentials and raw scan data out of
   reports. Launch `perto.exe` without arguments. Even after a previous run
   with live locking enabled, expect **Simulação**.
2. Open **Configuração → Aparelho → Observar Bluetooth**. Confirm **Somente
   leitura**. There must be no lock request. If Windows denies access or
   there is no working LE adapter, expect **Indisponível** and a reason.
   Stop here on failure. Use **Voltar à simulação** to continue safely.
3. Wait for several packets. The selectable list requires at least three
   advertisements spanning one second, a paired endpoint and an unambiguous
   public address. Match the displayed address suffix or full address if two
   suffixes collide. A name alone is insufficient. If the device uses private or changing addresses, stops
   advertising or cannot be recognized, leave locking off. An empty list is
   a valid outcome.
4. Select the intended device and choose **Calibrar sinal → Iniciar guia**.
   Keep the device in its usual desk position for 7/7 readings. Move away
   during the 12-second gap and stay within reception for seven more readings.
   The guide should wait for your return. Cancel once and verify the guide
   cannot enable locking. Repeat using the individual **Medir** controls
   if desired. Overlapping central ranges must prevent arming.
5. Return to the desk. Check the reported dBm and thresholds. Wait for
   stable presence. While still in read-only mode, walk away for more than
   the configured delay, return, and repeat with an interruption before the
   deadline. Watch **Início → Atividade recente** for the predicted decision.
   No real lock should occur. Check typical interference, body position and
   walls. Stop if the predictions are unreliable.
6. Pause at **Início** during a countdown. Confirm it is cancelled. Resume
   near the desk. Select another compatible device, if available. The
   previous calibration and arming eligibility must be gone. Repeat while
   paused and verify the new device stays paused until you explicitly
   resume. Recalibrate the intended device before continuing.
7. Where available, test the tray's open, pause, resume and stop commands.
   Check that no tray item can arm the monitor. Optional local activity
   must show times and event types without names or addresses. Disable
   recording to remove the file. If testing opt-in startup, verify a
   simulation-only launch after login and disable it before uninstalling.

## 2. Optional real lock, only with explicit operator consent

Each step below can lock the local session. Skip this section unless the
operator specifically wants to test that behavior and can authenticate again.

1. Return to **Configuração → Calibração** and confirm stable near readings.
   Read the warning and choose **Ativar bloqueio real**. Expect **Bloqueio
   ativo**. Check that the application still reports Windows authentication
   for return. Minimize the window.
2. Carry the device out of the calibrated area, keeping it observable. Expect
   one request after the filtered signal stays weak for the exit delay. A
   successful API call only starts a request. Check for the Windows lock
   screen. WTS confirmation is required within five seconds. A rejection,
   error or timeout must stop monitoring with a reason and no repeated calls.
3. Keep the device away. Sign in normally through Windows. Wait longer than
   the exit delay. Confirm that the session remains open until a **new**
   stable desk presence and departure. Bringing the device back or pressing a
   test key must never unlock Windows.
4. After a fresh visit, repeat with the device out of radio range while
   leaving the adapter healthy. Expect one lock attempt after the loss
   tolerance. Recover using Windows. Verify a manual Windows lock also
   requires normal Windows authentication.
5. Pause before another departure. Confirm no new lock. Changing rules,
   recalibrating or selecting another device must return to observation.
   After normal sleep/resume or an ambiguous session change, expect a safe
   stop and a new observation before arming. Use **Desativar bloqueio** or
   **Voltar à simulação**, then exit the process. Reopening must start in
   simulation without retained consent.

## 3. Record the outcome

For each case record pass, fail or skipped, the test build, the configured
delays, approximate observed latency and the UI reason. Report unexpected
locks or missed confirmations before considering everyday use. Test
permission loss, watcher failure and rejected requests through the automated
fakes if reproducing them would require changes to hardware or system policy.
Use the [offline field report](field-validation.md#offline-report) to keep
preview, request and confirmation counts separate.
No proximity event replaces the system's normal sign-in and recovery path.
