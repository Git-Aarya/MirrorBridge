@file:Suppress("DEPRECATION")

package com.mirrorbridge.lsposed.hooks

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageFormat
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.hardware.Camera
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import com.mirrorbridge.lsposed.ipc.IpcBridgeClient
import de.robv.android.xposed.XC_MethodHook
import de.robv.android.xposed.XposedBridge
import de.robv.android.xposed.XposedHelpers
import de.robv.android.xposed.callbacks.XC_LoadPackage
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Virtual Camera hook for Camera2 (`CameraDeviceImpl`) and legacy Camera1 (`android.hardware.Camera`).
 *
 * When MirrorBridge IPC is connected:
 * - Intercepts Camera2 capture session output surfaces (excluding invalid and MediaCodec/MediaRecorder
 *   surfaces safely), redirects the hardware camera to a lightweight draining dummy sink, remaps
 *   `CaptureRequest.Builder.addTarget/removeTarget`, and runs a ~10 FPS background frame pump that
 *   renders the latest PC screen [Bitmap] (aspect-preserved with black letterboxing, or a crisp
 *   waiting slate when no frame is available yet) directly onto the app's real output [Surface]s.
 * - Defensively hooks legacy `android.hardware.Camera.setPreviewTexture` / `startPreview` /
 *   `stopPreview` / `release`.
 *
 * When MirrorBridge IPC is disconnected, all capture sessions pass through cleanly to the real
 * hardware camera without modification.
 */
object Camera2Hook {

    private const val FRAME_PUMP_INTERVAL_MS = 100L // ~10 FPS
    private const val MAX_CONSECUTIVE_DRAW_FAILURES = 4
    private const val DUMMY_WIDTH = 640
    private const val DUMMY_HEIGHT = 480

    private val installed = AtomicBoolean(false)
    private val pumpRunning = AtomicBoolean(false)

    // Real Surface -> DummySink mapping for CaptureRequest.Builder target remapping
    private val realToDummySink = ConcurrentHashMap<Surface, DummySink>()

    // Track all dummy Surfaces we created so internal CameraDeviceImpl delegation is idempotent
    private val dummySurfaceSet: MutableSet<Surface> =
        Collections.newSetFromMap(ConcurrentHashMap<Surface, Boolean>())

    // Active surfaces currently receiving virtual PC screen frames
    private val activeRenderTargets = CopyOnWriteArrayList<RenderTarget>()

    // CameraDeviceImpl instance -> list of real surfaces owned by its session(s)
    private val deviceToSurfacesLock = Any()
    private val deviceToSurfaces = WeakHashMap<Any, MutableList<Surface>>()

    // Legacy Camera1 instance -> Camera1Target
    private val legacyCameraLock = Any()
    private val legacyCameraTargets = WeakHashMap<Camera, LegacyCameraTarget>()
    private val dummyLegacyTextures: MutableSet<SurfaceTexture> =
        Collections.newSetFromMap(ConcurrentHashMap<SurfaceTexture, Boolean>())

    @Volatile
    private var drainHandler: Handler? = null

    private data class DummySink(
        val imageReader: ImageReader,
        val surface: Surface
    ) {
        fun release() {
            dummySurfaceSet.remove(surface)
            try {
                imageReader.close()
            } catch (_: Throwable) {
            }
        }
    }

    private class RenderTarget(
        val surface: Surface,
        val ownsSurface: Boolean = false
    ) {
        @Volatile
        var consecutiveFailures: Int = 0
    }

    private data class LegacyCameraTarget(
        val renderTarget: RenderTarget,
        val dummyTexture: SurfaceTexture
    ) {
        fun release() {
            dummyLegacyTextures.remove(dummyTexture)
            try {
                dummyTexture.release()
            } catch (_: Throwable) {
            }
            if (renderTarget.ownsSurface) {
                try {
                    renderTarget.surface.release()
                } catch (_: Throwable) {
                }
            }
        }
    }

    fun install(lpparam: XC_LoadPackage.LoadPackageParam) {
        if (!installed.compareAndSet(false, true)) return

        installCamera2Hooks(lpparam)
        installLegacyCamera1Hooks()
    }

    private fun installCamera2Hooks(lpparam: XC_LoadPackage.LoadPackageParam) {
        val cameraDeviceImplClass = XposedHelpers.findClassIfExists(
            "android.hardware.camera2.impl.CameraDeviceImpl",
            lpparam.classLoader
        )
        if (cameraDeviceImplClass == null) {
            log("CameraDeviceImpl not found in ${lpparam.packageName}; skipping Camera2 hook")
            return
        }

        // Hook all createCaptureSession overloads:
        // - createCaptureSession(List<Surface>, StateCallback, Handler)
        // - createCaptureSession(SessionConfiguration)
        try {
            XposedBridge.hookAllMethods(
                cameraDeviceImplClass,
                "createCaptureSession",
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        try {
                            handleCreateCaptureSession(param)
                        } catch (t: Throwable) {
                            log("createCaptureSession hook error: ${t.javaClass.simpleName}: ${t.message}")
                        }
                    }
                }
            )
        } catch (t: Throwable) {
            log("Failed to hook createCaptureSession: ${t.message}")
        }

        // Hook createCaptureSessionByOutputConfigurations(List<OutputConfiguration>, StateCallback, Handler)
        try {
            XposedBridge.hookAllMethods(
                cameraDeviceImplClass,
                "createCaptureSessionByOutputConfigurations",
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        try {
                            handleCreateCaptureSessionByOutputConfigs(param)
                        } catch (t: Throwable) {
                            log("createCaptureSessionByOutputConfigurations hook error: ${t.javaClass.simpleName}: ${t.message}")
                        }
                    }
                }
            )
        } catch (t: Throwable) {
            log("Failed to hook createCaptureSessionByOutputConfigurations: ${t.message}")
        }

        // Hook CameraDeviceImpl.close() to release dummy sinks and stop pumping closed surfaces
        try {
            XposedBridge.hookAllMethods(
                cameraDeviceImplClass,
                "close",
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        try {
                            releaseDeviceSurfaces(param.thisObject)
                        } catch (t: Throwable) {
                            log("CameraDeviceImpl.close cleanup error: ${t.message}")
                        }
                    }
                }
            )
        } catch (t: Throwable) {
            log("Failed to hook CameraDeviceImpl.close: ${t.message}")
        }

        // Remap CaptureRequest.Builder.addTarget / removeTarget so real camera receives dummy Surface
        try {
            val builderClass = CaptureRequest.Builder::class.java
            val remapCallback = object : XC_MethodHook() {
                override fun beforeHookedMethod(param: MethodHookParam) {
                    try {
                        val surface = param.args.firstOrNull() as? Surface ?: return
                        val sink = realToDummySink[surface] ?: return
                        if (sink.surface.isValid) {
                            param.args[0] = sink.surface
                        }
                    } catch (_: Throwable) {
                    }
                }
            }
            XposedBridge.hookAllMethods(builderClass, "addTarget", remapCallback)
            XposedBridge.hookAllMethods(builderClass, "removeTarget", remapCallback)
        } catch (t: Throwable) {
            log("Failed to hook CaptureRequest.Builder target methods: ${t.message}")
        }

        log("Camera2 hooks installed in ${lpparam.packageName}")
    }

    @Suppress("DEPRECATION")
    private fun installLegacyCamera1Hooks() {
        try {
            XposedHelpers.findAndHookMethod(
                Camera::class.java,
                "setPreviewTexture",
                SurfaceTexture::class.java,
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        try {
                            val camera = param.thisObject as? Camera ?: return
                            val texture = param.args[0] as? SurfaceTexture

                            if (texture == null) {
                                releaseLegacyCamera(camera)
                                return
                            }
                            if (dummyLegacyTextures.contains(texture)) return
                            if (!IpcBridgeClient.isConnected) {
                                releaseLegacyCamera(camera)
                                return
                            }

                            releaseLegacyCamera(camera)

                            val appSurface = Surface(texture)
                            if (!appSurface.isValid) {
                                appSurface.release()
                                return
                            }
                            val dummyTexture = SurfaceTexture(0).apply {
                                setDefaultBufferSize(DUMMY_WIDTH, DUMMY_HEIGHT)
                            }
                            dummyLegacyTextures.add(dummyTexture)
                            val target = RenderTarget(appSurface, ownsSurface = true)
                            synchronized(legacyCameraLock) {
                                legacyCameraTargets[camera] = LegacyCameraTarget(target, dummyTexture)
                            }
                            param.args[0] = dummyTexture
                        } catch (t: Throwable) {
                            log("Camera1 setPreviewTexture hook error: ${t.message}")
                        }
                    }
                }
            )

            XposedHelpers.findAndHookMethod(
                Camera::class.java,
                "startPreview",
                object : XC_MethodHook() {
                    override fun afterHookedMethod(param: MethodHookParam) {
                        try {
                            val camera = param.thisObject as? Camera ?: return
                            val entry = synchronized(legacyCameraLock) { legacyCameraTargets[camera] }
                                ?: return
                            if (!IpcBridgeClient.isConnected) return
                            registerRenderTarget(entry.renderTarget)
                            ensurePumpStarted()
                        } catch (t: Throwable) {
                            log("Camera1 startPreview hook error: ${t.message}")
                        }
                    }
                }
            )

            val stopCleanup = object : XC_MethodHook() {
                override fun beforeHookedMethod(param: MethodHookParam) {
                    try {
                        val camera = param.thisObject as? Camera ?: return
                        releaseLegacyCamera(camera)
                    } catch (_: Throwable) {
                    }
                }
            }
            XposedHelpers.findAndHookMethod(Camera::class.java, "stopPreview", stopCleanup)
            XposedHelpers.findAndHookMethod(Camera::class.java, "release", stopCleanup)
        } catch (t: Throwable) {
            log("Legacy Camera1 hook registration failed (non-fatal): ${t.message}")
        }
    }

    private fun handleCreateCaptureSession(param: XC_MethodHook.MethodHookParam) {
        if (!IpcBridgeClient.isConnected) {
            // Graceful fallback to real hardware camera when MirrorBridge is disconnected
            return
        }
        val args = param.args
        if (args.isEmpty()) return

        when (val firstArg = args[0]) {
            is SessionConfiguration -> {
                val replaced = interceptSessionConfiguration(param.thisObject, firstArg)
                if (replaced != null) {
                    param.args[0] = replaced
                }
            }

            is List<*> -> {
                val surfaces = firstArg.filterIsInstance<Surface>()
                if (surfaces.isNotEmpty() && surfaces.size == firstArg.size) {
                    val replacedList = interceptSurfaceList(param.thisObject, surfaces)
                    if (replacedList != null) {
                        param.args[0] = replacedList
                    }
                }
            }
        }
    }

    private fun handleCreateCaptureSessionByOutputConfigs(param: XC_MethodHook.MethodHookParam) {
        if (!IpcBridgeClient.isConnected) return
        val firstArg = param.args.firstOrNull() as? List<*> ?: return
        val configs = firstArg.filterIsInstance<OutputConfiguration>()
        if (configs.isEmpty() || configs.size != firstArg.size) return

        val replaced = interceptOutputConfigurations(param.thisObject, configs)
        if (replaced != null) {
            param.args[0] = replaced
        }
    }

    private fun interceptSurfaceList(device: Any?, surfaces: List<Surface>): List<Surface>? {
        var anyIntercepted = false
        val newList = ArrayList<Surface>(surfaces.size)
        val newlyCaptured = ArrayList<Surface>()

        for (surface in surfaces) {
            if (isInterceptableSurface(surface)) {
                val dummy = acquireDummySinkFor(surface)
                if (dummy != null) {
                    newList.add(dummy.surface)
                    newlyCaptured.add(surface)
                    anyIntercepted = true
                    continue
                }
            }
            newList.add(surface)
        }

        if (!anyIntercepted) return null
        trackDeviceSurfaces(device, newlyCaptured)
        ensurePumpStarted()
        return newList
    }

    private fun interceptOutputConfigurations(
        device: Any?,
        configs: List<OutputConfiguration>
    ): List<OutputConfiguration>? {
        var anyIntercepted = false
        val newConfigs = ArrayList<OutputConfiguration>(configs.size)
        val newlyCaptured = ArrayList<Surface>()

        for (cfg in configs) {
            val surface = try {
                cfg.surface
            } catch (_: Throwable) {
                null
            }
            if (surface != null && isInterceptableSurface(surface)) {
                val dummy = acquireDummySinkFor(surface)
                if (dummy != null) {
                    val replacement = try {
                        OutputConfiguration(cfg.surfaceGroupId, dummy.surface)
                    } catch (_: Throwable) {
                        OutputConfiguration(dummy.surface)
                    }
                    newConfigs.add(replacement)
                    newlyCaptured.add(surface)
                    anyIntercepted = true
                    continue
                }
            }
            newConfigs.add(cfg)
        }

        if (!anyIntercepted) return null
        trackDeviceSurfaces(device, newlyCaptured)
        ensurePumpStarted()
        return newConfigs
    }

    private fun interceptSessionConfiguration(
        device: Any?,
        config: SessionConfiguration
    ): SessionConfiguration? {
        val originalOutputs = config.outputConfigurations ?: return null
        val newOutputs = interceptOutputConfigurations(device, originalOutputs) ?: return null

        return try {
            val replacement = SessionConfiguration(
                config.sessionType,
                newOutputs,
                config.executor,
                config.stateCallback
            )
            config.sessionParameters?.let { replacement.sessionParameters = it }
            config.inputConfiguration?.let { replacement.inputConfiguration = it }
            replacement
        } catch (t: Throwable) {
            log("Failed to rebuild SessionConfiguration: ${t.message}")
            null
        }
    }

    /**
     * Filters out invalid surfaces, already-swapped dummy surfaces, and hardware MediaCodec /
     * MediaRecorder encoder surfaces that cannot be safely locked via Canvas.
     */
    private fun isInterceptableSurface(surface: Surface?): Boolean {
        if (surface == null) return false
        val valid = try {
            surface.isValid
        } catch (_: Throwable) {
            false
        }
        if (!valid) return false
        if (dummySurfaceSet.contains(surface)) return false

        val desc = try {
            surface.toString()
        } catch (_: Throwable) {
            ""
        }
        if (desc.contains("MediaCodec", ignoreCase = true) ||
            desc.contains("MediaRecorder", ignoreCase = true) ||
            desc.contains("GraphicBufferSource", ignoreCase = true) ||
            desc.contains("SurfaceMediaSource", ignoreCase = true)
        ) {
            return false
        }
        return true
    }

    private fun acquireDummySinkFor(realSurface: Surface): DummySink? {
        realToDummySink[realSurface]?.let { existing ->
            if (existing.surface.isValid) {
                registerRenderTarget(RenderTarget(realSurface))
                return existing
            }
            realToDummySink.remove(realSurface)
            existing.release()
        }

        return try {
            val handler = ensureDrainHandler()
            val reader = ImageReader.newInstance(
                DUMMY_WIDTH,
                DUMMY_HEIGHT,
                ImageFormat.YUV_420_888,
                2
            )
            reader.setOnImageAvailableListener({ r ->
                try {
                    r.acquireLatestImage()?.close()
                } catch (_: Throwable) {
                }
            }, handler)

            val dummySurface = reader.surface
            dummySurfaceSet.add(dummySurface)
            val sink = DummySink(reader, dummySurface)
            realToDummySink[realSurface] = sink
            registerRenderTarget(RenderTarget(realSurface))
            sink
        } catch (t: Throwable) {
            log("Failed to allocate dummy ImageReader sink: ${t.message}")
            null
        }
    }

    private fun ensureDrainHandler(): Handler {
        drainHandler?.let { return it }
        synchronized(this) {
            drainHandler?.let { return it }
            val ht = HandlerThread("MirrorBridge-DummyCamDrain").apply {
                isDaemon = true
                start()
            }
            val h = Handler(ht.looper)
            drainHandler = h
            return h
        }
    }

    private fun registerRenderTarget(target: RenderTarget) {
        val alreadyRegistered = activeRenderTargets.any { it.surface === target.surface }
        if (!alreadyRegistered) {
            activeRenderTargets.add(target)
        }
        IpcBridgeClient.setCameraHookCount(activeRenderTargets.size)
    }

    private fun unregisterSurface(surface: Surface) {
        val removed = activeRenderTargets.removeAll { it.surface === surface }
        val sink = realToDummySink.remove(surface)
        sink?.release()
        if (removed || sink != null) {
            IpcBridgeClient.setCameraHookCount(activeRenderTargets.size)
        }
    }

    private fun trackDeviceSurfaces(device: Any?, surfaces: List<Surface>) {
        if (device == null || surfaces.isEmpty()) return
        synchronized(deviceToSurfacesLock) {
            val tracked = deviceToSurfaces.getOrPut(device) { ArrayList() }
            tracked.addAll(surfaces)
        }
    }

    private fun releaseDeviceSurfaces(device: Any?) {
        if (device == null) return
        val owned = synchronized(deviceToSurfacesLock) {
            deviceToSurfaces.remove(device)
        } ?: return
        for (surface in owned) {
            unregisterSurface(surface)
        }
    }

    private fun releaseLegacyCamera(camera: Camera) {
        val entry = synchronized(legacyCameraLock) {
            legacyCameraTargets.remove(camera)
        } ?: return
        activeRenderTargets.removeAll { it.surface === entry.renderTarget.surface }
        entry.release()
        IpcBridgeClient.setCameraHookCount(activeRenderTargets.size)
    }

    private fun ensurePumpStarted() {
        if (!pumpRunning.compareAndSet(false, true)) return

        val thread = Thread({ framePumpLoop() }, "MirrorBridge-CamFramePump").apply {
            isDaemon = true
            priority = Thread.NORM_PRIORITY
        }
        thread.start()
    }

    private fun framePumpLoop() {
        val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
        val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(44, 58, 82)
            style = Paint.Style.STROKE
            strokeWidth = 3f
        }
        val titlePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(235, 241, 250)
            textAlign = Paint.Align.CENTER
            isFakeBoldText = true
        }
        val subPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(154, 168, 191)
            textAlign = Paint.Align.CENTER
        }
        val dstRect = RectF()

        try {
            while (true) {
                if (activeRenderTargets.isEmpty()) {
                    IpcBridgeClient.setCameraHookCount(0)
                    Thread.sleep(250L)
                    continue
                }

                val latestBitmap = IpcBridgeClient.getLatestVideoFrame()
                val connected = IpcBridgeClient.isConnected

                for (target in activeRenderTargets) {
                    val surface = target.surface
                    val isValid = try {
                        surface.isValid
                    } catch (_: Throwable) {
                        false
                    }
                    if (!isValid) {
                        unregisterSurface(surface)
                        continue
                    }

                    val drawn = renderToSurface(
                        surface = surface,
                        bitmap = latestBitmap,
                        connected = connected,
                        bitmapPaint = bitmapPaint,
                        borderPaint = borderPaint,
                        titlePaint = titlePaint,
                        subPaint = subPaint,
                        dstRect = dstRect
                    )

                    if (drawn) {
                        target.consecutiveFailures = 0
                    } else {
                        target.consecutiveFailures++
                        if (target.consecutiveFailures >= MAX_CONSECUTIVE_DRAW_FAILURES) {
                            log("Detaching non-canvas surface after repeated lock failures: $surface")
                            activeRenderTargets.remove(target)
                            IpcBridgeClient.setCameraHookCount(activeRenderTargets.size)
                        }
                    }
                }

                Thread.sleep(FRAME_PUMP_INTERVAL_MS)
            }
        } catch (_: InterruptedException) {
            pumpRunning.set(false)
        } catch (t: Throwable) {
            pumpRunning.set(false)
            log("Frame pump terminated unexpectedly: ${t.javaClass.simpleName}: ${t.message}")
        }
    }

    private fun renderToSurface(
        surface: Surface,
        bitmap: Bitmap?,
        connected: Boolean,
        bitmapPaint: Paint,
        borderPaint: Paint,
        titlePaint: Paint,
        subPaint: Paint,
        dstRect: RectF
    ): Boolean {
        val canvas: Canvas = try {
            surface.lockHardwareCanvas()
        } catch (_: Throwable) {
            try {
                surface.lockCanvas(null)
            } catch (_: Throwable) {
                return false
            }
        }

        return try {
            val cw = canvas.width
            val ch = canvas.height
            if (cw <= 0 || ch <= 0) return false

            if (bitmap != null && !bitmap.isRecycled && bitmap.width > 0 && bitmap.height > 0) {
                drawAspectPreservedBitmap(canvas, bitmap, cw, ch, dstRect, bitmapPaint)
            } else {
                drawWaitingSlate(canvas, cw, ch, connected, borderPaint, titlePaint, subPaint)
            }
            true
        } catch (_: Throwable) {
            false
        } finally {
            try {
                surface.unlockCanvasAndPost(canvas)
            } catch (_: Throwable) {
            }
        }
    }

    private fun drawAspectPreservedBitmap(
        canvas: Canvas,
        bitmap: Bitmap,
        canvasW: Int,
        canvasH: Int,
        dstRect: RectF,
        paint: Paint
    ) {
        canvas.drawColor(Color.BLACK)
        val bw = bitmap.width.toFloat()
        val bh = bitmap.height.toFloat()
        val scale = minOf(canvasW / bw, canvasH / bh)
        val drawW = bw * scale
        val drawH = bh * scale
        val left = (canvasW - drawW) * 0.5f
        val top = (canvasH - drawH) * 0.5f
        dstRect.set(left, top, left + drawW, top + drawH)
        canvas.drawBitmap(bitmap, null, dstRect, paint)
    }

    private fun drawWaitingSlate(
        canvas: Canvas,
        canvasW: Int,
        canvasH: Int,
        connected: Boolean,
        borderPaint: Paint,
        titlePaint: Paint,
        subPaint: Paint
    ) {
        canvas.drawColor(Color.rgb(18, 22, 31))
        val minDim = minOf(canvasW, canvasH).toFloat()
        val pad = minDim * 0.08f
        canvas.drawRoundRect(
            pad,
            pad,
            canvasW - pad,
            canvasH - pad,
            minDim * 0.04f,
            minDim * 0.04f,
            borderPaint
        )

        titlePaint.textSize = (minDim * 0.075f).coerceIn(18f, 64f)
        subPaint.textSize = (minDim * 0.042f).coerceIn(13f, 36f)
        val cx = canvasW * 0.5f
        val cy = canvasH * 0.5f
        canvas.drawText("MirrorBridge", cx, cy - subPaint.textSize * 0.4f, titlePaint)
        val statusText = if (connected) "Waiting for PC screen..." else "Bridge disconnected"
        canvas.drawText(statusText, cx, cy + titlePaint.textSize * 0.85f, subPaint)
    }

    private fun log(msg: String) {
        try {
            XposedBridge.log("[MirrorBridge][Camera2] $msg")
        } catch (_: Throwable) {
        }
    }
}
