package p.probe;
import android.app.Activity; import android.os.Bundle; import android.widget.TextView;
public class Main extends Activity {
  static Main me;
  protected void onCreate(Bundle b) { super.onCreate(b); me = this; TextView t = new TextView(this); t.setText("PROBE TILL"); t.setTextSize(40); setContentView(t); }
  protected void onResume() { super.onResume(); try { startLockTask(); } catch (Exception e) { android.util.Log.i("PROBE", "lock " + e); } }
}
