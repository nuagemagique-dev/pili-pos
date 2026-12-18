package dev.nuagemagique.pilipos

import android.util.Log
import timber.log.Timber
import java.io.File
import java.io.IOException
import java.time.Instant

/**
 * The Timber tree of release builds: before it, a release build planted no tree and the reason of a fatal state or a
 * failed update was lost. Warnings and errors only, appended to [FILE] in the engine log directory (the export takes it
 * with the engine logs; the engine's own files are `pili-pos.log*`, so its retention never touches this one).
 *
 * One entry per call: the time, the level, the tag, the first line of the caller's message and, for a throwable, its
 * class and stack frames, never its message (it can carry what an engine refusal said). The callers keep their own
 * messages to the same rule: they name the kind of a failure (an exception class, an engine code, `timeout`), never a
 * throwable's message, an engine or FDM text, a document Uri, a PIN, an INSZ, an e-mail or a token (the engine's fatal
 * and still-open lines go through `fatalLogText` and `CloseResult.StillOpen.kind`). When the file would grow over
 * [maxBytes] it becomes `app.log.1` (the previous one is dropped). A write that fails is skipped: logging never breaks
 * the till.
 */
internal class ReleaseLogTree(
    private val dir: File,
    private val maxBytes: Long = MAX_BYTES,
    private val clock: () -> Instant = Instant::now,
) : Timber.Tree() {
    override fun isLoggable(
        tag: String?,
        priority: Int,
    ): Boolean = priority >= Log.WARN

    override fun log(
        priority: Int,
        tag: String?,
        message: String,
        t: Throwable?,
    ) {
        val entry = format(priority, tag, message, t)
        synchronized(LOCK) {
            try {
                dir.mkdirs()
                val file = File(dir, FILE)
                if (file.exists() && file.length() + entry.length > maxBytes) {
                    val previous = File(dir, "$FILE.1")
                    previous.delete()
                    file.renameTo(previous)
                }
                file.appendText(entry)
            } catch (ignored: IOException) {
                // Nowhere to report it.
            } catch (ignored: SecurityException) {
                // Nowhere to report it.
            }
        }
    }

    private fun format(
        priority: Int,
        tag: String?,
        message: String,
        t: Throwable?,
    ): String =
        buildString {
            append(clock()).append(' ').append(level(priority)).append(' ').append(tag ?: "-").append(": ")
            // Without a message of its own, Timber's message is the throwable's stack trace, which starts with the
            // throwable's toString(): its own message, maybe on several lines. All of it is left out.
            val own = t == null || !message.startsWith(t.toString())
            append(if (own) message.lineSequence().firstOrNull().orEmpty() else "-")
            append('\n')
            var cause: Throwable? = t
            var depth = 0
            while (cause != null && depth < MAX_CAUSES) {
                append(if (depth == 0) "  " else "  caused by ").append(cause.javaClass.name).append('\n')
                cause.stackTrace.take(MAX_FRAMES).forEach { append("    at ").append(it).append('\n') }
                cause = cause.cause
                depth++
            }
        }

    private fun level(priority: Int): String =
        when (priority) {
            Log.WARN -> "W"
            Log.ERROR -> "E"
            Log.ASSERT -> "A"
            else -> priority.toString()
        }

    companion object {
        /** The engine log directory under `filesDir` (`ProvisioningPaths.logDir`). */
        const val LOG_DIR = "logs"

        /** The file name under the engine log directory. */
        const val FILE = "app.log"

        /** Size at which the file is rotated. */
        const val MAX_BYTES: Long = 1_048_576

        private const val MAX_FRAMES = 20
        private const val MAX_CAUSES = 3
        private val LOCK = Any()
    }
}
