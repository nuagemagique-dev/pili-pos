# Remote support (RustDesk)

See and use a till from a Mac, at the restaurant's request. Decisions RS-D1 to D6 in `DECISIONS.md`; what the SPF reads is
`dossier/PLATEFORME_ANDROID_FR.md` section 7. The Linux build has its own way (`deploy/REMOTE-OPS.md`).

**Not tried on a device yet**, neither an emulator nor a D3 Pro. The checks to do are at the end.

## Install (once per till, at the bench)

After `adb install` of the till app and before `dpm set-device-owner` (`RUNBOOK_D3PRO.md` section 1):

```sh
scripts/android/install_remote_support.sh $S
```

If the till app was already open when it became device owner, restart the till: only a start of the app blocks installs and
hides RustDesk.

A till that is already in the kiosk refuses installs and has adb off. RustDesk goes on it only by taking it out of the kiosk
(Settings, "Quitter le mode kiosque") and then through the bench procedure again.

On the Mac: RustDesk from <https://rustdesk.com>, any version from 1.4.9.

## A session

1. The manager: Settings, "Assistance à distance", "Démarrer", their PIN. RustDesk opens.
2. In RustDesk, tab "Share screen": "Start service", then accept Android's screen sharing question (whole screen). RustDesk
   follows the language of Android, so its labels may be in English. The tab "Connection" and its "Remote ID"
   field are not for this. The pink "Download new version" is to be left alone; the kiosk blocks it.
3. They read out the ID and the one-time password; the technician types them in RustDesk on the Mac.
4. The Home button goes back to the till. A red band stays on every till screen.
5. "Arrêter la session" on the band or the screen; else a restart, or two hours.

Never ask for a manager's PIN by phone: they type it. Start a session only for a restaurant that asked for help.

## How it works

| Part | Role |
| --- | --- |
| `pos-engine` `commands/support.rs` | manager, PIN, one session, two hours; `SupportProgram::Shell` = the app runs the program |
| `platform/support/RemoteSupport.kt` | keeps RustDesk open only while the engine says a session runs (asked every 5 s); audit rows `support` |
| `platform/support/SupportTool.kt` | `RustDeskTool`: hide and show, signature check, Lock Task packages, accessibility service |
| `platform/support/SupportBannerOverlay.kt` | the band, a `ShellOverlay` with `ownRow` |
| `kiosk/KioskController.kt` | `admitGuests` / `dismissGuests`: RustDesk and SystemUI (the sharing question) in Lock Task, Home button on |

Outside a session the package is hidden. Android then stops it and drops its accessibility service, so both are set again at
each start. If `WRITE_SECURE_SETTINGS` is missing, the session is view only and the screen says so.

## Changing the version

`VERSION` and `SHA256` in `install_remote_support.sh`. The signing certificate (`RustDeskTool.CERTIFICATE_SHA256`) was the
same for 1.4.9 and 1.5.5. 1.5.5 also asks for a folder for file transfers when its service starts; the kiosk would block it.

## To check on a device

- the sharing question shows inside Lock Task, and RustDesk asks for nothing else;
- touch and typing from the Mac reach the till, the PIN pad included;
- the Home button returns to the till, and is gone after the session;
- after "Arrêter", a crash of the till and a power cut: RustDesk is not running (`adb shell pidof com.carriez.flutter_hbb`,
  debug build);
- a second session works like the first (what Android forgets when a package is hidden);
- a sale during a session: speed and FDM signature unchanged.
