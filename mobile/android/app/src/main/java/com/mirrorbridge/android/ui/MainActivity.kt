package com.mirrorbridge.android.ui

import android.Manifest
import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.util.Rational
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mirrorbridge.android.MirrorBridgeApp
import com.mirrorbridge.android.audio.AudioIsolationMode
import com.mirrorbridge.android.audio.BridgeAudioService
import com.mirrorbridge.android.audio.PcMicAudioRouting
import com.mirrorbridge.android.captions.LiveCaptionAccessibilityService
import com.mirrorbridge.android.network.ConnectionState
import com.mirrorbridge.android.protocol.MirrorProtocol
import com.mirrorbridge.android.protocol.ParsedQrEndpoint
import com.mirrorbridge.android.ui.theme.MirrorBridgeTheme

class MainActivity : ComponentActivity() {

    private val app: MirrorBridgeApp
        get() = application as MirrorBridgeApp

    private val prefs by lazy {
        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    }

    private var hostInput by mutableStateOf("192.168.1.100")
    private var portInput by mutableStateOf(MirrorProtocol.DEFAULT_PORT.toString())
    private var pinInput by mutableStateOf("")
    private var targetApp by mutableStateOf("gemini")
    private var isFullscreen by mutableStateOf(false)
    private var isInPipMode by mutableStateOf(false)
    private var captionAccessibilityEnabled by mutableStateOf(false)

    private val audioPermissionsLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { grants ->
        val recordGranted = grants[Manifest.permission.RECORD_AUDIO] == true ||
            ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
        if (recordGranted) {
            launchMediaProjectionConsent()
        } else {
            Toast.makeText(
                this,
                "RECORD_AUDIO permission is required for YouTube-isolated AudioPlaybackCapture.",
                Toast.LENGTH_LONG
            ).show()
        }
    }

    private val mediaProjectionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            BridgeAudioService.startCapture(
                context = this,
                resultCode = result.resultCode,
                resultData = data,
                mode = BridgeAudioService.state.value.isolationMode
            )
        } else {
            Toast.makeText(this, "Audio capture permission cancelled.", Toast.LENGTH_SHORT).show()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        hostInput = prefs.getString(KEY_HOST, "192.168.1.100").orEmpty()
        portInput = prefs.getString(KEY_PORT, MirrorProtocol.DEFAULT_PORT.toString()).orEmpty()
        pinInput = prefs.getString(KEY_PIN, "").orEmpty()
        targetApp = prefs.getString(KEY_TARGET_APP, "gemini").orEmpty()

        app.bridgeClient.updateClientStatus { it.copy(targetApp = targetApp) }
        handleDeepLinkIntent(intent)

        setContent {
            MirrorBridgeTheme {
                val connectionState by app.bridgeClient.connectionState.collectAsStateWithLifecycle()
                val videoFrame by app.bridgeClient.currentVideoFrame.collectAsStateWithLifecycle()
                val shutterActive by app.bridgeClient.shutterActive.collectAsStateWithLifecycle()
                val stats by app.bridgeClient.stats.collectAsStateWithLifecycle()
                val discoveredDesktops by app.bridgeClient.discoveredDesktops.collectAsStateWithLifecycle()
                val isDiscovering by app.bridgeClient.isDiscovering.collectAsStateWithLifecycle()
                val audioState by BridgeAudioService.state.collectAsStateWithLifecycle()
                val ipcState by app.localIpcServer.state.collectAsStateWithLifecycle()
                val captionRelayState by LiveCaptionAccessibilityService.state.collectAsStateWithLifecycle()

                val keepAwake = isFullscreen || connectionState is ConnectionState.Connected ||
                    connectionState is ConnectionState.Connecting ||
                    connectionState is ConnectionState.Authenticating
                LaunchedEffect(keepAwake) {
                    applyKeepScreenOn(keepAwake)
                }

                LaunchedEffect(isFullscreen, isInPipMode) {
                    applyImmersiveSystemBars(isFullscreen && !isInPipMode)
                }

                MirrorBridgeScreen(
                    connectionState = connectionState,
                    videoFrame = videoFrame,
                    shutterActive = shutterActive,
                    stats = stats,
                    discoveredDesktops = discoveredDesktops,
                    isDiscovering = isDiscovering,
                    audioState = audioState,
                    ipcState = ipcState,
                    captionRelayState = captionRelayState,
                    captionAccessibilityEnabled = captionAccessibilityEnabled,
                    hostInput = hostInput,
                    portInput = portInput,
                    pinInput = pinInput,
                    targetApp = targetApp,
                    isFullscreen = isFullscreen,
                    isInPipMode = isInPipMode,
                    onHostChange = { hostInput = it },
                    onPortChange = { portInput = it },
                    onPinChange = { pinInput = it },
                    onConnectUsb = {
                        savePrefs()
                        app.bridgeClient.connectUsb(pinInput)
                    },
                    onConnectLan = {
                        savePrefs()
                        val port = portInput.toIntOrNull() ?: MirrorProtocol.DEFAULT_PORT
                        app.bridgeClient.connect(hostInput, port, pinInput, isUsb = false)
                    },
                    onSelectDiscovered = { desktop ->
                        hostInput = desktop.hostAddress
                        portInput = desktop.port.toString()
                        savePrefs()
                        if (pinInput.isNotBlank()) {
                            app.bridgeClient.connect(desktop.hostAddress, desktop.port, pinInput, isUsb = false)
                        } else {
                            Toast.makeText(
                                this,
                                "Selected ${desktop.hostName}. Enter the 6-digit PIN to connect.",
                                Toast.LENGTH_SHORT
                            ).show()
                        }
                    },
                    onApplyQrEndpoint = { endpoint ->
                        applyQrEndpoint(endpoint, autoConnect = true)
                    },
                    onRefreshDiscovery = {
                        app.bridgeClient.refreshLanDiscovery()
                    },
                    onDisconnect = {
                        app.bridgeClient.disconnect()
                    },
                    onToggleFullscreen = {
                        isFullscreen = !isFullscreen
                    },
                    onEnterPip = {
                        enterMirrorPipMode()
                    },
                    onStartAudioBridge = {
                        requestAudioBridgeStart()
                    },
                    onStopAudioBridge = {
                        BridgeAudioService.stopCapture(this)
                    },
                    onToggleAudioMute = {
                        BridgeAudioService.toggleMute(this)
                    },
                    onSelectIsolationMode = { mode: AudioIsolationMode ->
                        BridgeAudioService.updateIsolationMode(this, mode)
                    },
                    onUpdatePcMicPlayback = { enabled: Boolean, routing: PcMicAudioRouting ->
                        BridgeAudioService.updatePcMicPlayback(this, enabled, routing)
                    },
                    onSelectTargetApp = { appId ->
                        targetApp = appId
                        savePrefs()
                        app.bridgeClient.updateClientStatus { it.copy(targetApp = appId) }
                    },
                    onOpenAccessibilitySettings = {
                        runCatching {
                            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                        }.onFailure {
                            Toast.makeText(
                                this,
                                "Open Settings → Accessibility → Installed apps → MirrorBridge Live AI Text Sync",
                                Toast.LENGTH_LONG
                            ).show()
                        }
                    }
                )
            }
        }
    }

    override fun onStart() {
        super.onStart()
        captionAccessibilityEnabled = LiveCaptionAccessibilityService.isEnabledInSettings(this)
        app.bridgeClient.startLanDiscovery()
    }

    override fun onResume() {
        super.onResume()
        app.bridgeClient.reconnectIfNeeded()
        captionAccessibilityEnabled = LiveCaptionAccessibilityService.isEnabledInSettings(this)
    }

    override fun onStop() {
        super.onStop()
        app.bridgeClient.stopLanDiscovery()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleDeepLinkIntent(intent)
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        // Automatically pop into PiP when leaving the app from Fullscreen Viewer while connected
        if (isFullscreen && app.bridgeClient.isConnected) {
            enterMirrorPipMode()
        }
    }

    override fun onPictureInPictureModeChanged(
        isInPictureInPictureMode: Boolean,
        newConfig: Configuration
    ) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        isInPipMode = isInPictureInPictureMode
        app.bridgeClient.updateClientStatus { it.copy(pipActive = isInPictureInPictureMode) }
    }

    private fun handleDeepLinkIntent(intent: Intent?) {
        val rawUri = intent?.dataString ?: return
        val parsed = MirrorProtocol.parseQrUri(rawUri) ?: return
        applyQrEndpoint(parsed, autoConnect = true)
    }

    private fun applyQrEndpoint(endpoint: ParsedQrEndpoint, autoConnect: Boolean) {
        hostInput = endpoint.host
        portInput = endpoint.port.toString()
        if (endpoint.pin.isNotBlank()) {
            pinInput = endpoint.pin
        }
        savePrefs()
        if (autoConnect && pinInput.isNotBlank()) {
            app.bridgeClient.connect(endpoint.host, endpoint.port, pinInput, isUsb = false)
        }
    }

    private fun requestAudioBridgeStart() {
        val missing = mutableListOf<String>()
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO)
            != PackageManager.PERMISSION_GRANTED
        ) {
            missing += Manifest.permission.RECORD_AUDIO
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            missing += Manifest.permission.POST_NOTIFICATIONS
        }

        if (missing.isNotEmpty()) {
            audioPermissionsLauncher.launch(missing.toTypedArray())
        } else {
            launchMediaProjectionConsent()
        }
    }

    private fun launchMediaProjectionConsent() {
        val manager = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as? MediaProjectionManager
        if (manager == null) {
            Toast.makeText(this, "MediaProjection service unavailable on this device.", Toast.LENGTH_SHORT).show()
            return
        }
        mediaProjectionLauncher.launch(manager.createScreenCaptureIntent())
    }

    private fun enterMirrorPipMode() {
        if (!packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) {
            Toast.makeText(this, "Picture-in-Picture is not supported on this device.", Toast.LENGTH_SHORT).show()
            return
        }
        val frame = app.bridgeClient.currentVideoFrame.value
        val aspectRatio = if (frame != null && frame.width > 0 && frame.height > 0) {
            // Android PiP requires aspect ratio between 1:2.39 and 2.39:1
            val ratio = frame.width.toFloat() / frame.height.toFloat()
            when {
                ratio > 2.35f -> Rational(235, 100)
                ratio < 0.43f -> Rational(43, 100)
                else -> Rational(frame.width, frame.height)
            }
        } else {
            Rational(16, 9)
        }

        val builder = PictureInPictureParams.Builder()
            .setAspectRatio(aspectRatio)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setSeamlessResizeEnabled(true)
        }

        runCatching {
            enterPictureInPictureMode(builder.build())
        }.onFailure { err ->
            Toast.makeText(this, "Could not enter PiP: ${err.message}", Toast.LENGTH_SHORT).show()
        }
    }

    private fun applyKeepScreenOn(keepOn: Boolean) {
        if (keepOn) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    private fun applyImmersiveSystemBars(immersive: Boolean) {
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        if (immersive) {
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    private fun savePrefs() {
        prefs.edit()
            .putString(KEY_HOST, hostInput.trim())
            .putString(KEY_PORT, portInput.trim())
            .putString(KEY_PIN, pinInput.trim())
            .putString(KEY_TARGET_APP, targetApp)
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "mirrorbridge_prefs"
        private const val KEY_HOST = "host"
        private const val KEY_PORT = "port"
        private const val KEY_PIN = "pin"
        private const val KEY_TARGET_APP = "target_app"
    }
}
