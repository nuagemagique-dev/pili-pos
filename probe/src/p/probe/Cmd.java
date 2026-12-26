package p.probe;
import android.app.admin.DevicePolicyManager; import android.content.*; import android.util.Log;
public class Cmd extends BroadcastReceiver {
  static final String P = "com.carriez.flutter_hbb";
  public void onReceive(Context c, Intent i) {
    DevicePolicyManager m = c.getSystemService(DevicePolicyManager.class); ComponentName a = new ComponentName(c, Admin.class);
    String d = i.getStringExtra("do"); String r;
    try {
      switch (d) {
        case "hide": r = "" + m.setApplicationHidden(a, P, true); break;
        case "unhide": r = "" + m.setApplicationHidden(a, P, false); break;
        case "suspend": r = "failed=" + m.setPackagesSuspended(a, new String[]{P}, true).length; break;
        case "unsuspend": r = "failed=" + m.setPackagesSuspended(a, new String[]{P}, false).length; break;
        case "grant": r = "" + m.setPermissionGrantState(a, P, "android.permission.POST_NOTIFICATIONS", 1); break;
        case "deny": r = "" + m.setPermissionGrantState(a, P, "android.permission.POST_NOTIFICATIONS", 2); break;
        case "lock": m.setLockTaskPackages(a, new String[]{"p.probe"}); r = "ok"; break;
        case "admit": m.setLockTaskPackages(a, new String[]{"p.probe", P, "com.android.systemui"}); r = "ok"; break;
        case "start": c.sendBroadcast(new Intent(P + ".DEBUG_BOOT_COMPLETED").setClassName(P, P + ".BootReceiver")
            .addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES | Intent.FLAG_RECEIVER_FOREGROUND)); r = "sent"; break;
        default: r = "?";
      }
    } catch (Exception e) { r = "EX " + e; }
    Log.i("PROBE", d + " -> " + r); setResultData(d + " -> " + r);
  }
}
