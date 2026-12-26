package dev.nuagemagique.pilipos.kiosk

import android.app.Activity
import android.app.ActivityManager
import android.app.ActivityManager.AppTask
import android.app.ActivityManager.RecentTaskInfo
import android.app.Application
import android.content.ComponentName
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.MainActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAppTask

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class TillTaskTest {
    private val context: Application = ApplicationProvider.getApplicationContext()
    private val activity: Activity = Robolectric.buildActivity(Activity::class.java).get()

    private fun task(
        id: Int,
        activities: Int = 1,
    ): AppTask {
        val task = ShadowAppTask.newInstance()
        shadowOf(task).setTaskInfo(
            RecentTaskInfo().apply {
                taskId = id
                numActivities = activities
                baseActivity = ComponentName(context, MainActivity::class.java)
            },
        )
        return task
    }

    private fun running(vararg tasks: AppTask) =
        shadowOf(context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).setAppTasks(tasks.toList())

    @Test
    fun aSecondCopyGivesWayToTheFirst() {
        val first = task(activity.taskId + 1)
        running(task(activity.taskId), first)
        assertTrue(TillTask.yieldToRunningCopy(activity))
        assertTrue(shadowOf(first).hasMovedToFront())
        assertTrue(activity.isFinishing)
    }

    @Test
    fun theOnlyCopyStays() {
        // A task without activities is a leftover of the recent apps, not a running till.
        running(task(activity.taskId), task(activity.taskId + 1, activities = 0))
        assertFalse(TillTask.yieldToRunningCopy(activity))
        assertFalse(activity.isFinishing)
    }

    @Test
    fun showBringsTheRunningTillBackInsteadOfOpeningAnother() {
        val till = task(1)
        running(till)
        TillTask.show(context)
        assertTrue(shadowOf(till).hasMovedToFront())
        assertNull(shadowOf(context).nextStartedActivity)
    }

    @Test
    fun showStartsTheTillWhenItDoesNotRun() {
        running()
        TillTask.show(context)
        assertEquals(ComponentName(context, MainActivity::class.java), shadowOf(context).nextStartedActivity.component)
    }
}
