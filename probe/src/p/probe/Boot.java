package p.probe;
import android.app.admin.DevicePolicyManager; import android.content.*; import android.util.Log;
public class Boot extends BroadcastReceiver {
  public void onReceive(Context c, Intent i) {
    DevicePolicyManager m = c.getSystemService(DevicePolicyManager.class); ComponentName a = new ComponentName(c, Admin.class);
    Log.i("PROBE", "till boot receiver, killing");
    m.setPermissionGrantState(a, Cmd.P, "android.permission.POST_NOTIFICATIONS", 1);
    Log.i("PROBE", "deny " + m.setPermissionGrantState(a, Cmd.P, "android.permission.POST_NOTIFICATIONS", 2));
  }
}
