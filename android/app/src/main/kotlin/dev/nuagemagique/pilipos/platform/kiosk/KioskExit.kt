package dev.nuagemagique.pilipos.platform.kiosk

import android.app.admin.DevicePolicyManager
import android.content.Context
import dagger.hilt.android.qualifiers.ApplicationContext
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.kiosk.KioskController
import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import dev.nuagemagique.pilipos.platform.policy.PolicyApplier
import dev.nuagemagique.pilipos.platform.support.RemoteSupport
import dev.nuagemagique.pilipos.provisioning.DeviceOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import timber.log.Timber
import uniffi.pos_ffi.PosException
import javax.inject.Inject
import javax.inject.Singleton

/** The outcome of [KioskExit.exit]. */
sealed interface KioskExitResult {
    /** The kiosk is released and the app is no longer the device owner. */
    data object Done : KioskExitResult

    /** The kiosk is released but the device owner role could not be removed. */
    data class Failed(
        val detail: String,
    ) : KioskExitResult
}

/**
 * The manager's "exit kiosk mode" (Settings, manager only): the till leaves the kiosk for good. In order:
 * the owner policies are reverted ([PolicyApplier.revert]), Lock Task is stopped, the kiosk is released
 * ([KioskController.release]) and the device owner role is removed (`clearDeviceOwnerApp`, as the debug teardown
 * receiver does). The database and every file of the app are kept. Going back to the kiosk needs a new
 * provisioning by a technician.
 *
 * Lock Task stops before the release: Android closes the screens of a locked app that is no longer allowed, which
 * left a blank screen on the D3 Pro (2026-12-26). The till stays open and says that the exit is done.
 *
 * There is no precondition other than the logged-in manager's PIN ([confirm]): open orders or a due Z report
 * do not block it. Audit rows, kind `kiosk`: `exit_refused` (`code`), `exit_started` (`by`), then `exited`
 * (`policy_failed`) or `exit_failed` (`detail`).
 */
@Suppress("LongParameterList") // One function per step, so that the order is tested without a device.
@Singleton
class KioskExit internal constructor(
    private val confirmManager: suspend (pin: String) -> String,
    private val isOwner: () -> Boolean,
    private val revertPolicies: () -> List<String>,
    private val releaseKiosk: () -> Unit,
    private val clearOwner: () -> Unit,
    private val audit: PlatformAudit,
    private val endSupport: suspend () -> Unit = {},
) {
    @Suppress("DEPRECATION")
    @Inject
    constructor(
        @ApplicationContext context: Context,
        gateway: EngineGateway,
        applier: PolicyApplier,
        kiosk: KioskController,
        deviceOwner: DeviceOwner,
        audit: PlatformAudit,
        support: RemoteSupport,
    ) : this(
        // Remote support goes first: without the owner role nothing could close RustDesk.
        endSupport = { support.retire() },
        confirmManager = { pin ->
            gateway.call { engine ->
                engine.confirmManager(engine.getCurrentUser()?.insz.orEmpty(), pin).name
            }
        },
        isOwner = deviceOwner::isDeviceOwner,
        revertPolicies = { applier.revert().failed.map { it.name } },
        releaseKiosk = kiosk::release,
        // clearDeviceOwnerApp is deprecated for apps but still works for the owner itself on API 33; it is the
        // only way to drop the role from inside the app.
        clearOwner = { context.getSystemService(DevicePolicyManager::class.java).clearDeviceOwnerApp(context.packageName) },
        audit = audit,
    )

    /** A manager's go-ahead for one [exit]; only [confirm] makes it. */
    class Confirmed internal constructor(
        internal val by: String,
    )

    /** Has the engine check the logged-in manager's [pin]; what it refuses is thrown, for the PIN pad to show. */
    @Suppress("TooGenericExceptionCaught")
    suspend fun confirm(pin: String): Confirmed =
        try {
            Confirmed(confirmManager(pin))
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val code = (e as? PosException.Coded)?.code ?: e.javaClass.simpleName
            audit.append(KIND, "exit_refused", mapOf("code" to code))
            throw e
        }

    /**
     * Leaves the kiosk; [stopLockTask] ends Lock Task on the activity that shows the screen. Once started it runs to
     * its end and is audited, even when that screen closes.
     */
    suspend fun exit(
        confirmed: Confirmed,
        stopLockTask: () -> Unit,
    ): KioskExitResult = withContext(NonCancellable) { leave(confirmed, stopLockTask) }

    private suspend fun leave(
        confirmed: Confirmed,
        stopLockTask: () -> Unit,
    ): KioskExitResult {
        audit.append(KIND, "exit_started", mapOf("by" to confirmed.by))
        endSupport()
        val failedPolicies = isolated("revert policies") { revertPolicies() }.getOrDefault(emptyList())
        isolated("stop lock task") { stopLockTask() }
        isolated("release kiosk") { releaseKiosk() }
        val cleared = if (isOwner()) isolated("clear device owner") { clearOwner() } else Result.success(Unit)
        val error = cleared.exceptionOrNull()
        val failure =
            when {
                error != null -> "${error.javaClass.simpleName}: ${error.message ?: "no message"}"
                isOwner() -> "still device owner"
                else -> null
            }
        if (failure != null) {
            audit.append(KIND, "exit_failed", mapOf("detail" to failure))
        } else {
            audit.append(KIND, "exited", mapOf("policy_failed" to failedPolicies.joinToString(",")))
        }
        return failure?.let { KioskExitResult.Failed(it) } ?: KioskExitResult.Done
    }

    @Suppress("TooGenericExceptionCaught")
    private fun <T> isolated(
        name: String,
        block: () -> T,
    ): Result<T> =
        try {
            Result.success(block())
        } catch (e: Exception) {
            Timber.w(e, "KioskExit: %s failed", name)
            Result.failure(e)
        }

    private companion object {
        const val KIND = "kiosk"
    }
}
