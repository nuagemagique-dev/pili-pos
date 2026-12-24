package dev.nuagemagique.pilipos.waiter.feature.pairing

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.ui.components.Shell

/** Pairing with the real camera; the permission is asked when the scan starts. */
@Composable
fun PairingRoute(
    shell: Shell,
    removed: Boolean,
) {
    val vm: PairingViewModel = hiltViewModel()
    val state by vm.pairing.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val activity = LocalActivity.current
    var allowed by remember { mutableStateOf(cameraAllowed(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it }
    // The permission may have been given in the settings of Android.
    LifecycleResumeEffect(Unit) {
        allowed = cameraAllowed(context)
        onPauseOrDispose { }
    }
    val scanning = state.step == PairingStep.SCAN && !state.working
    LaunchedEffect(scanning) { if (scanning && !allowed) ask.launch(Manifest.permission.CAMERA) }
    PairingScreen(
        shell = shell,
        state = state,
        removed = removed,
        camera = if (allowed) CameraAccess.ALLOWED else CameraAccess.DENIED,
        actions =
            PairingActions(
                onSerial = vm::type,
                onNext = vm::toScan,
                onEditSerial = vm::toSerial,
                onAllowCamera = {
                    // Refused for good: Android no longer asks, only its settings help.
                    val canAsk = activity?.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA) == true
                    if (canAsk) ask.launch(Manifest.permission.CAMERA) else context.startActivity(appSettings(context))
                },
            ),
        preview = { modifier -> CodeScanner(vm::scanned, modifier) },
    )
}

private fun cameraAllowed(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

private fun appSettings(context: Context): Intent =
    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
