package dev.nuagemagique.pilipos.kiosk

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import dev.nuagemagique.pilipos.MainActivity
import timber.log.Timber

/**
 * Keeps the till open once. `singleTask` is not enough: Android puts an activity started as the home screen (Home
 * button, boot) and one started by its name or its icon in tasks of two kinds, and does not find one from the other.
 * Seen on the D3 Pro on 2026-12-24: the Home button of a remote support session opened a second copy.
 */
internal object TillTask {
    /**
     * Brings the copy that already runs in another task to the front and closes [activity].
     *
     * @return true when [activity] was such a second copy: it must do nothing more
     */
    fun yieldToRunningCopy(activity: Activity): Boolean {
        val running = runningTasks(activity).firstOrNull { it.taskInfo.taskId != activity.taskId } ?: return false
        Timber.w("the till is already open, its second copy is closed")
        running.moveToFront()
        activity.finishAndRemoveTask()
        return true
    }

    /** Shows the running till, or starts it. */
    fun show(context: Context) {
        val running = runningTasks(context).firstOrNull()
        if (running != null) {
            running.moveToFront()
        } else {
            context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }

    private fun runningTasks(context: Context): List<ActivityManager.AppTask> =
        context.getSystemService(ActivityManager::class.java).appTasks.filter {
            it.taskInfo.numActivities > 0 && it.taskInfo.baseActivity?.className == MainActivity::class.java.name
        }
}
