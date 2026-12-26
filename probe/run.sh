# facts only: never fails
P=com.carriez.flutter_hbb
s() { adb shell "$@" 2>&1; }
cmd() { echo "> $1: $(s am broadcast -n p.probe/.Cmd --es do $1 | tr -d '\r' | grep -o 'data=.*')"; sleep 3; }
facts() { echo "--- $1"
  echo "pid=[$(s pidof $P)] hidden=$(s dumpsys package $P | grep -o 'hidden=[a-z]*' | head -1) suspended=$(s dumpsys package $P | grep -o 'suspended=[a-z]*' | head -1) stopped=$(s dumpsys package $P | grep -o 'stopped=[a-z]*' | head -1)"
  echo "ops: $(s appops get $P PROJECT_MEDIA | tr '\r\n' '  ') | $(s appops get $P SYSTEM_ALERT_WINDOW | tr '\r\n' '  ')"
  echo "idle: $(s dumpsys deviceidle whitelist | grep $P)"
  echo "projection: $(s dumpsys media_projection | tr '\r\n' '  ')"
  echo "focus: $(s dumpsys window | grep mCurrentFocus | tr '\r\n' '  ')"
  echo "services: $(s dumpsys activity services $P | grep -E 'ServiceRecord|isForeground' | tr '\r\n' '  ')"; }
start() { cmd admit; cmd start; sleep 12; facts "$1"; }
adb root; sleep 5; adb wait-for-device
adb install -r probe/out/a.apk; adb install -r rd.apk; s settings put global window_animation_scale 0
s monkey -p $P -c android.intent.category.LAUNCHER 1 >/dev/null; sleep 20; s am force-stop $P
D=/data/data/$P; U=$(s stat -c %u $D | tr -d '\r')
s "mkdir -p $D/shared_prefs; ls $D/shared_prefs; cat $D/shared_prefs/KEY_SHARED_PREFERENCES.xml"
APPDIR=$(s "cat $D/shared_prefs/KEY_SHARED_PREFERENCES.xml" | grep -o 'KEY_APP_DIR_CONFIG_PATH">[^<]*' | cut -d'>' -f2)
printf "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map><boolean name=\"KEY_START_ON_BOOT_OPT\" value=\"true\" /><string name=\"KEY_APP_DIR_CONFIG_PATH\">$APPDIR</string></map>\n" > prefs.xml
adb push prefs.xml /data/local/tmp/p.xml; s "cp /data/local/tmp/p.xml $D/shared_prefs/KEY_SHARED_PREFERENCES.xml; chown $U:$U $D/shared_prefs/KEY_SHARED_PREFERENCES.xml; restorecon -R $D/shared_prefs"
s dpm set-device-owner p.probe/.Admin
cmd lock; s am start -n p.probe/.Main; sleep 3
MODE=$1
UIDF=""; [ "$2" = uid ] && UIDF="--uid"
s appops set $UIDF $P PROJECT_MEDIA allow; s appops set $UIDF $P SYSTEM_ALERT_WINDOW allow; s dumpsys deviceidle whitelist +$P; s appops write-settings
echo "=== MODE $MODE ops $2"
cmd grant; facts "before"
start "first start"
close() { if [ $MODE = hide ]; then cmd lock; cmd hide; else cmd lock; cmd suspend; cmd deny; fi; sleep 3; facts "closed $1"; }
open() { if [ $MODE = hide ]; then cmd unhide; else cmd unsuspend; fi; cmd grant; start "start $1"; }
close 1; open 2; close 2
if [ $MODE = suspend ]; then
  adb logcat -c; adb reboot; adb wait-for-device; while [ "$(s getprop sys.boot_completed | tr -d '\r')" != 1 ]; do sleep 2; done
  for t in $(seq 40); do echo "after boot $(date +%T): pid=[$(s pidof $P)]"; sleep 1; done; facts "after boot, suspended"
  adb logcat -d | grep -E "PROBE +:|tagBootReceiver|LOG_SERVICE|permissionRequest|ActivityManager: (Start proc|Killing).*hbb|LockTask" | cut -c1-220 | head -60
  adb root; sleep 5; adb wait-for-device; s am start -n p.probe/.Main; sleep 3
  facts "before 3"; open 3; close 3
fi
adb logcat -d | grep -E "PROBE +:|tagBootReceiver|LOG_SERVICE|permissionRequest|ActivityManager: (Start proc|Killing).*hbb|LockTask" | cut -c1-220 | tail -60
true
