package dev.nuagemagique.pilipos.waiter.ui.feedback

import android.content.Context
import android.os.VibrationEffect
import android.os.VibratorManager
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject

/** What the hand and the ear get. */
interface Feedback {
    /** A product was added: a short beep and a tick. */
    fun added()

    /** The result of a payment: a long vibration. */
    fun result()
}

private const val ADD_MS = 30L
private const val RESULT_MS = 600L

class AndroidFeedback
    @Inject
    constructor(
        @ApplicationContext context: Context,
        private val beep: AddBeep,
    ) : Feedback {
        private val vibrator = context.getSystemService(VibratorManager::class.java).defaultVibrator

        override fun added() {
            beep.play()
            vibrate(ADD_MS)
        }

        override fun result() = vibrate(RESULT_MS)

        private fun vibrate(ms: Long) = vibrator.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE))
    }
