# Remote support (RustDesk)

See and use a till from a Mac, at the restaurant's request. Decisions RS-D1 to D6 in `DECISIONS.md`; what the SPF reads is
`dossier/PLATEFORME_ANDROID_FR.md` section 7. The Linux build has its own way (`deploy/REMOTE-OPS.md`).

Tried on a D3 Pro (Android 13) on 2026-12-24 in its first form, where the staff worked in RustDesk: seen and controlled from a
Mac, inside Lock Task, stopped at the end. **The start without RustDesk's screens (RS-D7) is not tried yet.**

## Install (once per till, at the bench)

After `adb install` of the till app and before `dpm set-device-owner` (`RUNBOOK_D3PRO.md` section 1):

```sh
scripts/android/install_remote_support.sh $S
```

If the till app was already open when it became device owner, restart the till: only a start of the app blocks installs and
suspends RustDesk.

A till that is already in the kiosk refuses installs and has adb off. RustDesk goes on it only by taking it out of the kiosk
(Settings, "Quitter le mode kiosque") and then through the bench procedure again.

Then, in RustDesk on the till, once:

1. "Settings": "Start on boot" on. Without it RustDesk ignores the till.
2. "Share screen", three dots: "Set permanent password" (long, another for each till), then "Use permanent password".
3. Put the ID and the password in the password manager.

On the Mac: RustDesk from <https://rustdesk.com>, any version from 1.4.9.

## A session

1. The manager: Settings, "Assistance à distance", "Démarrer", their PIN. The till stays in front, with a red band.
2. The technician connects from the Mac with the ID and the password of that till (password manager).
3. "Arrêter la session" on the band or the screen; else a restart, or two hours.

If the technician sees nothing, the till was not prepared: "Ouvrir RustDesk (technicien)" shows RustDesk for the settings
below (tab "Share screen"; the labels follow the language of Android; leave "Download new version" alone).

Never ask for a manager's PIN by phone: they type it. Start a session only for a restaurant that asked for help.

## How it works

| Part | Role |
| --- | --- |
| `pos-engine` `commands/support.rs` | manager, PIN, one session, two hours; `SupportProgram::Shell` = the app runs the program |
| `platform/support/RemoteSupport.kt` | keeps RustDesk open only while the engine says a session runs (asked every 5 s); audit rows `support` |
| `platform/support/SupportTool.kt` | `RustDeskTool`: suspend, end and resume, signature check, Lock Task packages, accessibility service |
| `platform/support/SupportBannerOverlay.kt` | the band, a `ShellOverlay` with `ownRow` |
| `kiosk/KioskController.kt` | `admitGuests` / `dismissGuests`: RustDesk and SystemUI in Lock Task, Home button on while RustDesk covers the till |
| `kiosk/TillTask.kt` | one copy of the till only: Android opens a second one when the Home button meets a till started by its name |

Outside a session the package is suspended and its process ended (RS-D3). Android still wakes RustDesk at boot, and with
"Start on boot" its service starts; `BootReceiver` ends it (12 s later on an Android 13 emulator, 2026-12-26, where a second
session and one after a restart started with no question). Its accessibility service is set again at each start.
If `WRITE_SECURE_SETTINGS` is missing, the session is view only and the screen says so.

A till that ran 1.0.13 or older has RustDesk hidden, and its bench permissions are lost. adb cannot show a package the owner
hid: out of the kiosk, `adb uninstall com.carriez.flutter_hbb`, run the script again, and set RustDesk up again.

## Changing the version

`VERSION` and `SHA256` in `install_remote_support.sh`. The signing certificate (`RustDeskTool.CERTIFICATE_SHA256`) was the
same for 1.4.9 and 1.5.5. 1.5.5 also asks for a folder for file transfers when its service starts; the kiosk would block it.
Check that the new version still has the exported `BootReceiver` and its action `DEBUG_BOOT_COMPLETED`.

The band has a dot that blinks: Android captures a screen only when it changes, and a still one left the Mac black for a minute.

## To check on a device

- "Démarrer" alone starts the sharing, with no question, also at a second session and after a restart (`appops get
  com.carriez.flutter_hbb PROJECT_MEDIA`: allow; `dumpsys deviceidle whitelist` names it);
- the image comes at once;
- touch and typing from the Mac reach the till, the PIN pad included;
- the Home button returns to the till, and is gone after the session;
- after "Arrêter", a crash of the till and a power cut: RustDesk is not running (`adb shell pidof com.carriez.flutter_hbb`,
  debug build);
- a sale during a session: speed and FDM signature unchanged.
