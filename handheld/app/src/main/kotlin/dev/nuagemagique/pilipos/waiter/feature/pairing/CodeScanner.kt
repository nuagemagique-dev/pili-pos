package dev.nuagemagique.pilipos.waiter.feature.pairing

import android.content.Context
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import timber.log.Timber
import java.util.concurrent.Executors

/** The camera image; every QR code it sees goes to [onCode], on the main thread. No picture is kept. */
@Composable
fun CodeScanner(
    onCode: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val current by rememberUpdatedState(onCode)
    val view = remember { PreviewView(context) }
    DisposableEffect(owner) {
        val session = ScanSession(context, view) { code -> view.post { current(code) } }
        session.start(owner)
        onDispose { session.stop() }
    }
    AndroidView(factory = { view }, modifier = modifier)
}

/** The camera between the start and the end of the scan screen. */
private class ScanSession(
    private val context: Context,
    private val view: PreviewView,
    private val onCode: (String) -> Unit,
) {
    private val frames = Executors.newSingleThreadExecutor()
    private val reader = QrReader()
    private var provider: ProcessCameraProvider? = null
    private var stopped = false

    fun start(owner: LifecycleOwner) {
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({ if (!stopped) bind(future.get(), owner) }, ContextCompat.getMainExecutor(context))
    }

    private fun bind(
        cameras: ProcessCameraProvider,
        owner: LifecycleOwner,
    ) {
        provider = cameras
        val preview = Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }
        val analysis =
            ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build().apply {
                setAnalyzer(frames) { image -> image.use { frame -> reader.read(frame)?.let(onCode) } }
            }
        try {
            cameras.unbindAll()
            cameras.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
        } catch (e: IllegalArgumentException) {
            Timber.e(e, "no back camera")
        } catch (e: IllegalStateException) {
            Timber.e(e, "camera not started")
        }
    }

    fun stop() {
        stopped = true
        provider?.unbindAll()
        frames.shutdown()
    }
}

/** Reads QR codes from the grey plane of a camera frame. */
internal class QrReader {
    private val reader =
        MultiFormatReader().apply { setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE))) }

    fun read(frame: ImageProxy): String? {
        val plane = frame.planes.first()
        val bytes = ByteArray(plane.buffer.remaining()).also { plane.buffer.get(it) }
        return read(bytes, plane.rowStride, frame.width, frame.height)
    }

    /** [grey] holds [height] rows of [stride] bytes; the last row may be shorter. */
    fun read(
        grey: ByteArray,
        stride: Int,
        width: Int,
        height: Int,
    ): String? {
        val full = if (grey.size < stride * height) grey.copyOf(stride * height) else grey
        val source = PlanarYUVLuminanceSource(full, stride, height, 0, 0, width, height, false)
        return try {
            reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
        } catch (_: NotFoundException) {
            null
        } finally {
            reader.reset()
        }
    }
}
