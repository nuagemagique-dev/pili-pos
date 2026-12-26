set -euo pipefail
cd "$(dirname "$0")"; BT=$(ls -d $ANDROID_HOME/build-tools/* | sort -V | tail -1); J=$ANDROID_HOME/platforms/android-33/android.jar
mkdir -p out/c; $BT/aapt2 compile --dir res -o out/res.zip; $BT/aapt2 link -o out/u.apk -I $J --manifest AndroidManifest.xml out/res.zip
javac --release 11 -cp $J -d out/c src/p/probe/*.java; $BT/d8 --lib $J --min-api 30 --output out out/c/p/probe/*.class
(cd out && zip -q u.apk classes.dex); $BT/zipalign -f 4 out/u.apk out/a.apk
keytool -genkeypair -keystore out/k -storepass android -keypass android -alias k -keyalg RSA -dname CN=probe -validity 30 2>/dev/null
$BT/apksigner sign --ks out/k --ks-pass pass:android out/a.apk
