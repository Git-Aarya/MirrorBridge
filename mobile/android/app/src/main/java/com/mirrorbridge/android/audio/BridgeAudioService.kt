package com.mirrorbridge.android.audio

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.os.PowerManager
import android.net.wifi.WifiManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.mirrorbridge.android.MirrorBridgeApp
import com.mirrorbridge.android.R
import com.mirrorbridge.android.protocol.MirrorProtocol
import com.mirrorbridge.android.ui.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.sqrt

enum class AudioIsolationMode(val label: String, val shortLabel: String) {
    EXCLUDE_YOUTUBE_MEDIA(
        label = "Exclude YouTube & Media UIDs",
        shortLabel = "YT Excluded"
    ),
    VOICE_ASSISTANT_ONLY(
        label = "AI Voice & Assistant Only",
        shortLabel = "Voice Only"
    )
}

enum class PcMicAudioRouting(val label: String, val audioUsage: Int) {
    VOICE_COMMUNICATION("Voice Comm", AudioAttributes.USAGE_VOICE_COMMUNICATION),
    MEDIA_SPEAKER("Media Speaker", AudioAttributes.USAGE_MEDIA)
}

data class ExcludedMediaApp(
    val packageName: String,
    val displayName: String,
    val uid: Int
)

data class AudioBridgeState(
    val isCapturing: Boolean = false,
    val isMuted: Boolean = false,
    val isolationMode: AudioIsolationMode = AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA,
    val excludedApps: List<ExcludedMediaApp> = emptyList(),
    val pcMicPlaybackEnabled: Boolean = true,
    val pcMicRouting: PcMicAudioRouting = PcMicAudioRouting.VOICE_COMMUNICATION,
    val captureLevel: Float = 0f,
    val pcMicLevel: Float = 0f,
    val lastError: String? = null
)

/**
 * Persistent Foreground Service powering MirrorBridge's YouTube-Isolated Bidirectional Audio Bridge.
 *
 * Outbound (Phone AI -> PC Headset, 0x03):
 * - Uses Android 10+ [AudioPlaybackCaptureConfiguration] via [MediaProjection].
 * - In [AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA], resolves installed UIDs for YouTube, YT Music,
 *   Spotify, Netflix, Twitch, and TikTok via [PackageManager] and excludes them with `.excludeUid(uid)`,
 *   while capturing `USAGE_VOICE_COMMUNICATION`, `USAGE_ASSISTANT`, and `USAGE_MEDIA`.
 * - In [AudioIsolationMode.VOICE_ASSISTANT_ONLY], captures strictly `USAGE_VOICE_COMMUNICATION` and
 *   `USAGE_ASSISTANT`.
 * - Always excludes MirrorBridge's own UID (`Process.myUid()`) to prevent PC-mic loopback echo.
 * - Streams exact 20 ms (640-byte) 16 kHz mono PCM16LE chunks over WebSocket (`0x03`).
 *
 * Inbound (PC Headset Mic -> Phone, 0x02):
 * - Always forwards incoming `0x02` PCM16LE frames to [com.mirrorbridge.android.ipc.LocalIpcServer]
 *   for rooted LSPosed `AudioRecord` hook injection.
 * - Optionally plays low-latency speech via [AudioTrack] (`USAGE_VOICE_COMMUNICATION` or `USAGE_MEDIA`).
 */
class BridgeAudioService : Service() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mainHandler = Handler(Looper.getMainLooper())
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private val captureRunning = AtomicBoolean(false)

    private var mediaProjection: MediaProjection? = null
    private var projectionCallback: MediaProjection.Callback? = null
    private var audioRecord: AudioRecord? = null
    private var captureThread: Thread? = null

    @Volatile
    private var audioTrack: AudioTrack? = null
    private val trackLock = Any()
    private val pcMicQueue = Channel<ByteArray>(
        capacity = 8,
        onBufferOverflow = BufferOverflow.DROP_OLDEST
    )
    private var playbackJob: Job? = null

    private val app: MirrorBridgeApp
        get() = application as MirrorBridgeApp

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START_CAPTURE -> {
                val resultCode = intent.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED)
                val resultData: Intent? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(EXTRA_RESULT_DATA, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(EXTRA_RESULT_DATA)
                }
                val modeName = intent.getStringExtra(EXTRA_ISOLATION_MODE)
                val mode = modeName?.let {
                    runCatching { AudioIsolationMode.valueOf(it) }.getOrNull()
                } ?: _state.value.isolationMode

                if (resultCode != Activity.RESULT_OK || resultData == null) {
                    _state.value = _state.value.copy(
                        isCapturing = false,
                        lastError = "MediaProjection permission was not granted."
                    )
                    stopSelf()
                    return START_NOT_STICKY
                }

                startCapturePipeline(resultCode, resultData, mode)
            }

            ACTION_UPDATE_MODE -> {
                val modeName = intent.getStringExtra(EXTRA_ISOLATION_MODE)
                val newMode = modeName?.let {
                    runCatching { AudioIsolationMode.valueOf(it) }.getOrNull()
                }
                if (newMode != null && newMode != _state.value.isolationMode) {
                    _state.value = _state.value.copy(isolationMode = newMode, lastError = null)
                    if (captureRunning.get() && mediaProjection != null) {
                        restartAudioRecordWithCurrentProjection()
                    }
                    syncClientStatus()
                    updateNotification()
                }
            }

            ACTION_TOGGLE_MUTE -> {
                val muted = !_state.value.isMuted
                _state.value = _state.value.copy(isMuted = muted)
                updateNotification()
            }

            ACTION_SET_PC_MIC_PLAYBACK -> {
                val enabled = intent.getBooleanExtra(EXTRA_ENABLED, true)
                val routingName = intent.getStringExtra(EXTRA_ROUTING)
                val routing = routingName?.let {
                    runCatching { PcMicAudioRouting.valueOf(it) }.getOrNull()
                } ?: _state.value.pcMicRouting

                val routingChanged = routing != _state.value.pcMicRouting
                _state.value = _state.value.copy(
                    pcMicPlaybackEnabled = enabled,
                    pcMicRouting = routing
                )
                if (!enabled || routingChanged) {
                    releaseAudioTrack()
                }
                updateNotification()
            }

            ACTION_STOP_CAPTURE -> {
                stopCapturePipeline(disconnectBridge = false)
                stopSelf()
            }

            ACTION_DISCONNECT -> {
                stopCapturePipeline(disconnectBridge = true)
                stopSelf()
            }
        }

        return START_NOT_STICKY
    }

    override fun onDestroy() {
        stopCapturePipeline(disconnectBridge = false)
        pcMicQueue.close()
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startCapturePipeline(
        resultCode: Int,
        resultData: Intent,
        mode: AudioIsolationMode
    ) {
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO)
            != PackageManager.PERMISSION_GRANTED
        ) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "RECORD_AUDIO permission is required for AudioPlaybackCapture."
            )
            stopSelf()
            return
        }

        stopAudioRecordOnly()
        releaseProjection()

        _state.value = _state.value.copy(
            isolationMode = mode,
            lastError = null
        )

        // Android 10-15 mandates calling startForeground() with MEDIA_PROJECTION BEFORE getMediaProjection()
        try {
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID,
                buildNotification(),
                computeForegroundServiceTypes()
            )
        } catch (e: Exception) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "Failed to promote foreground service: ${e.message}"
            )
            stopSelf()
            return
        }

        val projectionManager = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as? MediaProjectionManager
        val projection = try {
            projectionManager?.getMediaProjection(resultCode, resultData)
        } catch (e: Exception) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "Could not acquire MediaProjection: ${e.message}"
            )
            stopForegroundCompat()
            stopSelf()
            return
        }

        if (projection == null) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "MediaProjection token unavailable."
            )
            stopForegroundCompat()
            stopSelf()
            return
        }

        val cb = object : MediaProjection.Callback() {
            override fun onStop() {
                stopCapturePipeline(disconnectBridge = false)
                stopSelf()
            }
        }
        projection.registerCallback(cb, mainHandler)
        mediaProjection = projection
        projectionCallback = cb

        // Wire incoming PC mic PCM16LE (0x02) -> LocalIpcServer + low-latency AudioTrack
        startPcMicConsumer()

        // Start AudioPlaybackCapture loop
        val started = startAudioRecord(projection, mode)
        if (!started) {
            stopCapturePipeline(disconnectBridge = false)
            stopSelf()
            return
        }

        acquireCaptureLocks()
        syncClientStatus()
        updateNotification()
    }

    @SuppressLint("WakelockTimeout")
    @Suppress("DEPRECATION")
    private fun acquireCaptureLocks() {
        val tag = "MirrorBridge:AudioBridge"
        runCatching {
            if (wakeLock == null) {
                wakeLock = getSystemService(PowerManager::class.java)
                    ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, tag)?.apply { acquire() }
            }
        }.onFailure { Log.w(tag, "CPU wake lock unavailable", it) }
        val wifi = applicationContext.getSystemService(WifiManager::class.java) ?: return
        fun acquire(mode: Int) = wifi.createWifiLock(mode, tag).apply { acquire() }
        if (wifiLock == null) {
            wifiLock = runCatching {
                acquire(WifiManager.WIFI_MODE_FULL_LOW_LATENCY)
            }.recoverCatching {
                acquire(WifiManager.WIFI_MODE_FULL_HIGH_PERF)
            }.onFailure { Log.w(tag, "Wi-Fi lock unavailable", it) }.getOrNull()
        }
    }

    private fun restartAudioRecordWithCurrentProjection() {
        val projection = mediaProjection ?: return
        stopAudioRecordOnly()
        if (!startAudioRecord(projection, _state.value.isolationMode)) {
            stopCapturePipeline(false)
            stopSelf()
        }
    }

    @SuppressLint("MissingPermission")
    private fun startAudioRecord(
        projection: MediaProjection,
        mode: AudioIsolationMode
    ): Boolean {
        val resolvedExcluded = resolveExcludedMediaApps(packageManager)
        val configBuilder = AudioPlaybackCaptureConfiguration.Builder(projection)
            .addMatchingUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
            .addMatchingUsage(AudioAttributes.USAGE_ASSISTANT)

        // Always exclude our own UID so PC mic AudioTrack playback never echoes back to PC
        val excludedUids = LinkedHashSet<Int>()
        excludedUids.add(Process.myUid())

        if (mode == AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA) {
            configBuilder.addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            for (appEntry in resolvedExcluded) {
                excludedUids.add(appEntry.uid)
            }
        }

        for (uid in excludedUids) {
            configBuilder.excludeUid(uid)
        }

        val captureConfig = try {
            configBuilder.build()
        } catch (e: Exception) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "AudioPlaybackCaptureConfiguration error: ${e.message}"
            )
            return false
        }

        val audioFormat = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(MirrorProtocol.AUDIO_SAMPLE_RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .build()

        val minBuf = AudioRecord.getMinBufferSize(
            MirrorProtocol.AUDIO_SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(MirrorProtocol.AUDIO_20MS_PCM_BYTES)
        val bufferSize = maxOf(minBuf * 2, MirrorProtocol.AUDIO_20MS_PCM_BYTES * 8)

        val record = try {
            AudioRecord.Builder()
                .setAudioFormat(audioFormat)
                .setBufferSizeInBytes(bufferSize)
                .setAudioPlaybackCaptureConfig(captureConfig)
                .build()
        } catch (e: Exception) {
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "Failed to initialize AudioRecord: ${e.message}"
            )
            return false
        }

        if (record.state != AudioRecord.STATE_INITIALIZED) {
            record.release()
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "AudioRecord failed to initialize (STATE_UNINITIALIZED)."
            )
            return false
        }

        try {
            record.startRecording()
        } catch (e: Exception) {
            record.release()
            _state.value = _state.value.copy(
                isCapturing = false,
                lastError = "AudioRecord.startRecording failed: ${e.message}"
            )
            return false
        }

        audioRecord = record
        captureRunning.set(true)
        _state.value = _state.value.copy(
            isCapturing = true,
            excludedApps = resolvedExcluded,
            lastError = null
        )

        val worker = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
            val chunk = ByteArray(MirrorProtocol.AUDIO_20MS_PCM_BYTES)
            var lastMeterUpdate = 0L
            var errors = 0

            while (captureRunning.get()) {
                var filled = 0
                while (filled < chunk.size && captureRunning.get()) {
                    val read = record.read(
                        chunk,
                        filled,
                        chunk.size - filled,
                        AudioRecord.READ_BLOCKING
                    )
                    if (read > 0) {
                        filled += read
                        errors = 0
                    } else {
                        if (!captureRunning.get()) return@Thread
                        try {
                            Thread.sleep(50)
                        } catch (_: InterruptedException) {
                            return@Thread
                        }
                        if (++errors >= 10) {
                            mainHandler.post {
                                if (audioRecord === record && captureRunning.get() && mediaProjection != null) {
                                    Log.w("MirrorBridge", "Restarting stalled playback capture ($read)")
                                    restartAudioRecordWithCurrentProjection()
                                }
                            }
                            return@Thread
                        }
                        break
                    }
                }
                if (!captureRunning.get() || filled < chunk.size) continue

                val muted = _state.value.isMuted
                val now = System.currentTimeMillis()
                if (now - lastMeterUpdate >= 66L) {
                    lastMeterUpdate = now
                    val level = if (muted) 0f else computeNormalizedRmsPcm16Le(chunk)
                    _state.value = _state.value.copy(captureLevel = level)
                }

                // Avoid double transmission when rooted LSPosed AudioTrack hook already streams 0x03
                val lsposedAudioTrackHookActive =
                    app.localIpcServer.state.value.hookStatus.audioTrackActive

                if (!muted && !lsposedAudioTrackHookActive) {
                    app.bridgeClient.sendPhoneAiAudio(chunk, now, 0, chunk.size)
                }
            }
        }, "MirrorBridge-AudioCapture")
        worker.isDaemon = true
        captureThread = worker
        worker.start()

        return true
    }

    private fun startPcMicConsumer() {
        var lastMicMeterMs = 0L

        app.bridgeClient.onPcMicAudio = { timestampMs, pcmPayload ->
            // 1. Always forward PC headset mic to rooted LSPosed AudioRecord hook via 127.0.0.1:7879
            app.localIpcServer.broadcastPcMicAudio(timestampMs, pcmPayload)

            val now = System.currentTimeMillis()
            if (now - lastMicMeterMs >= 66L) {
                lastMicMeterMs = now
                _state.value = _state.value.copy(pcMicLevel = computeNormalizedRmsPcm16Le(pcmPayload))
            }

            // 2. Optionally play via low-latency AudioTrack when enabled and not replaced by LSPosed hook
            val cfg = app.bridgeClient.streamConfig.value
            val current = _state.value
            if (current.pcMicPlaybackEnabled && cfg.micToPhoneEnabled && pcmPayload.isNotEmpty()) {
                pcMicQueue.trySend(pcmPayload)
            }
        }

        if (playbackJob?.isActive == true) return
        playbackJob = serviceScope.launch(Dispatchers.IO) {
            for (pcm in pcMicQueue) {
                if (!isActive) break
                val current = _state.value
                if (!current.pcMicPlaybackEnabled) continue
                synchronized(trackLock) {
                    if (!isActive) return@synchronized
                    val track = ensureAudioTrack(current.pcMicRouting) ?: return@synchronized
                    val written = runCatching {
                        track.write(pcm, 0, pcm.size, AudioTrack.WRITE_NON_BLOCKING)
                    }.getOrDefault(AudioTrack.ERROR)
                    if (written < 0) {
                        Log.w("MirrorBridge", "Rebuilding failed PC mic track ($written)")
                        releaseAudioTrack()
                        ensureAudioTrack(current.pcMicRouting)
                    }
                }
            }
        }
    }

    private fun ensureAudioTrack(routing: PcMicAudioRouting): AudioTrack? = synchronized(trackLock) {
        val existing = audioTrack
        if (existing != null) {
            if (existing.state == AudioTrack.STATE_INITIALIZED) {
                if (existing.playState == AudioTrack.PLAYSTATE_PLAYING) return existing
                if (runCatching { existing.play() }.isSuccess) return existing
            }
            releaseAudioTrack()
        }

        val minBuf = AudioTrack.getMinBufferSize(
            MirrorProtocol.AUDIO_SAMPLE_RATE,
            AudioFormat.CHANNEL_OUT_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(MirrorProtocol.AUDIO_20MS_PCM_BYTES * 2)

        val attrs = AudioAttributes.Builder()
            .setUsage(routing.audioUsage)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()

        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(MirrorProtocol.AUDIO_SAMPLE_RATE)
            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
            .build()

        val created = try {
            AudioTrack.Builder()
                .setAudioAttributes(attrs)
                .setAudioFormat(format)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .setBufferSizeInBytes(maxOf(minBuf, MirrorProtocol.AUDIO_20MS_PCM_BYTES * 4))
                .build()
        } catch (_: Exception) {
            null
        } ?: return null

        if (created.state != AudioTrack.STATE_INITIALIZED) {
            created.release()
            return null
        }

        // When Media Speaker routing is chosen, explicitly target the phone's built-in speaker so
        // incoming PC mic audio doesn't bounce back over Bluetooth A2DP to the PC.
        if (routing == PcMicAudioRouting.MEDIA_SPEAKER) {
            val audioManager = getSystemService(AudioManager::class.java)
            val builtInSpeaker = audioManager
                ?.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
                ?.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
            if (builtInSpeaker != null) {
                runCatching { created.setPreferredDevice(builtInSpeaker) }
            }
        }

        if (runCatching { created.play() }.isFailure) {
            created.release()
            return null
        }
        audioTrack = created
        return created
    }

    private fun releaseAudioTrack() = synchronized(trackLock) {
        val track = audioTrack
        audioTrack = null
        if (track != null) {
            runCatching { track.pause() }
            runCatching { track.flush() }
            runCatching { track.stop() }
            runCatching { track.release() }
        }
    }

    private fun stopAudioRecordOnly() {
        captureRunning.set(false)
        val record = audioRecord
        audioRecord = null
        if (record != null) {
            runCatching { record.stop() }
        }
        val thread = captureThread
        captureThread = null
        if (thread != null && thread !== Thread.currentThread()) {
            runCatching { thread.join(400L) }
        }
        if (record != null) {
            runCatching { record.release() }
        }
    }

    private fun releaseProjection() {
        val proj = mediaProjection
        val cb = projectionCallback
        mediaProjection = null
        projectionCallback = null
        if (proj != null) {
            if (cb != null) {
                runCatching { proj.unregisterCallback(cb) }
            }
            runCatching { proj.stop() }
        }
    }

    private fun stopCapturePipeline(disconnectBridge: Boolean) {
        stopAudioRecordOnly()
        wifiLock?.let { if (it.isHeld) it.release() }
        wifiLock = null
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        releaseProjection()
        app.bridgeClient.onPcMicAudio = null
        playbackJob?.cancel()
        playbackJob = null
        releaseAudioTrack()

        _state.value = _state.value.copy(
            isCapturing = false,
            captureLevel = 0f,
            pcMicLevel = 0f
        )
        syncClientStatus()

        if (disconnectBridge) {
            app.bridgeClient.disconnect()
        }
        stopForegroundCompat()
    }

    private fun syncClientStatus() {
        val current = _state.value
        app.bridgeClient.updateClientStatus { prev ->
            prev.copy(
                audioCaptureActive = current.isCapturing,
                youtubeExcluded = current.isolationMode == AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA ||
                    current.isolationMode == AudioIsolationMode.VOICE_ASSISTANT_ONLY
            )
        }
    }

    private fun computeForegroundServiceTypes(): Int {
        var types = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION or
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO)
            == PackageManager.PERMISSION_GRANTED
        ) {
            types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        }
        return types
    }

    private fun stopForegroundCompat() {
        runCatching {
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        }
    }

    private fun createNotificationChannel() {
        val manager = getSystemService(NotificationManager::class.java) ?: return
        val channel = NotificationChannel(
            NOTIFICATION_CHANNEL_ID,
            getString(R.string.notification_channel_name),
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = getString(R.string.notification_channel_desc)
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    private fun updateNotification() {
        if (!_state.value.isCapturing) return
        val manager = getSystemService(NotificationManager::class.java) ?: return
        manager.notify(NOTIFICATION_ID, buildNotification())
    }

    private fun buildNotification(): Notification {
        val current = _state.value
        val openAppIntent = PendingIntent.getActivity(
            this,
            100,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val muteIntent = PendingIntent.getService(
            this,
            101,
            Intent(this, BridgeAudioService::class.java).apply { action = ACTION_TOGGLE_MUTE },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val disconnectIntent = PendingIntent.getService(
            this,
            102,
            Intent(this, BridgeAudioService::class.java).apply { action = ACTION_DISCONNECT },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val modeSummary = when (current.isolationMode) {
            AudioIsolationMode.EXCLUDE_YOUTUBE_MEDIA ->
                "YouTube/Media Excluded (${current.excludedApps.size} apps)"
            AudioIsolationMode.VOICE_ASSISTANT_ONLY ->
                "AI Voice & Assistant Only"
        }

        val statusTitle = if (current.isMuted) {
            "MirrorBridge Audio (Muted)"
        } else {
            "MirrorBridge Audio Active"
        }

        return NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(statusTitle)
            .setContentText("$modeSummary • 16 kHz PCM16LE")
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(openAppIntent)
            .addAction(
                0,
                if (current.isMuted) "Unmute" else "Mute",
                muteIntent
            )
            .addAction(
                0,
                "Disconnect",
                disconnectIntent
            )
            .build()
    }

    companion object {
        private const val NOTIFICATION_CHANNEL_ID = "mirrorbridge_audio_bridge"
        private const val NOTIFICATION_ID = 7878

        const val ACTION_START_CAPTURE = "com.mirrorbridge.android.action.START_CAPTURE"
        const val ACTION_STOP_CAPTURE = "com.mirrorbridge.android.action.STOP_CAPTURE"
        const val ACTION_DISCONNECT = "com.mirrorbridge.android.action.DISCONNECT"
        const val ACTION_TOGGLE_MUTE = "com.mirrorbridge.android.action.TOGGLE_MUTE"
        const val ACTION_UPDATE_MODE = "com.mirrorbridge.android.action.UPDATE_MODE"
        const val ACTION_SET_PC_MIC_PLAYBACK = "com.mirrorbridge.android.action.SET_PC_MIC_PLAYBACK"

        const val EXTRA_RESULT_CODE = "extra_result_code"
        const val EXTRA_RESULT_DATA = "extra_result_data"
        const val EXTRA_ISOLATION_MODE = "extra_isolation_mode"
        const val EXTRA_ENABLED = "extra_enabled"
        const val EXTRA_ROUTING = "extra_routing"

        val EXCLUDED_MEDIA_PACKAGES: List<Pair<String, String>> = listOf(
            "com.google.android.youtube" to "YouTube",
            "com.google.android.apps.youtube.music" to "YT Music",
            "com.spotify.music" to "Spotify",
            "com.netflix.mediaclient" to "Netflix",
            "tv.twitch.android.app" to "Twitch",
            "com.zhiliaoapp.musically" to "TikTok"
        )

        private val _state = MutableStateFlow(AudioBridgeState())
        val state: StateFlow<AudioBridgeState> = _state.asStateFlow()

        fun resolveExcludedMediaApps(packageManager: PackageManager): List<ExcludedMediaApp> {
            val resolved = ArrayList<ExcludedMediaApp>(EXCLUDED_MEDIA_PACKAGES.size)
            for ((pkg, displayName) in EXCLUDED_MEDIA_PACKAGES) {
                val appInfo = try {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        packageManager.getApplicationInfo(
                            pkg,
                            PackageManager.ApplicationInfoFlags.of(0L)
                        )
                    } else {
                        @Suppress("DEPRECATION")
                        packageManager.getApplicationInfo(pkg, 0)
                    }
                } catch (_: PackageManager.NameNotFoundException) {
                    null
                } catch (_: Exception) {
                    null
                }
                if (appInfo != null) {
                    resolved.add(
                        ExcludedMediaApp(
                            packageName = pkg,
                            displayName = displayName,
                            uid = appInfo.uid
                        )
                    )
                }
            }
            return resolved
        }

        fun refreshInstalledExcludedApps(context: Context) {
            val resolved = resolveExcludedMediaApps(context.packageManager)
            _state.value = _state.value.copy(excludedApps = resolved)
        }

        fun startCapture(
            context: Context,
            resultCode: Int,
            resultData: Intent,
            mode: AudioIsolationMode
        ) {
            val intent = Intent(context, BridgeAudioService::class.java).apply {
                action = ACTION_START_CAPTURE
                putExtra(EXTRA_RESULT_CODE, resultCode)
                putExtra(EXTRA_RESULT_DATA, resultData)
                putExtra(EXTRA_ISOLATION_MODE, mode.name)
            }
            ContextCompat.startForegroundService(context, intent)
        }

        fun stopCapture(context: Context) {
            if (!_state.value.isCapturing) return
            val intent = Intent(context, BridgeAudioService::class.java).apply {
                action = ACTION_STOP_CAPTURE
            }
            context.startService(intent)
        }

        fun updateIsolationMode(context: Context, mode: AudioIsolationMode) {
            _state.value = _state.value.copy(isolationMode = mode)
            if (_state.value.isCapturing) {
                val intent = Intent(context, BridgeAudioService::class.java).apply {
                    action = ACTION_UPDATE_MODE
                    putExtra(EXTRA_ISOLATION_MODE, mode.name)
                }
                context.startService(intent)
            }
        }

        fun toggleMute(context: Context) {
            if (_state.value.isCapturing) {
                val intent = Intent(context, BridgeAudioService::class.java).apply {
                    action = ACTION_TOGGLE_MUTE
                }
                context.startService(intent)
            } else {
                _state.value = _state.value.copy(isMuted = !_state.value.isMuted)
            }
        }

        fun updatePcMicPlayback(
            context: Context,
            enabled: Boolean,
            routing: PcMicAudioRouting = _state.value.pcMicRouting
        ) {
            _state.value = _state.value.copy(
                pcMicPlaybackEnabled = enabled,
                pcMicRouting = routing
            )
            if (_state.value.isCapturing) {
                val intent = Intent(context, BridgeAudioService::class.java).apply {
                    action = ACTION_SET_PC_MIC_PLAYBACK
                    putExtra(EXTRA_ENABLED, enabled)
                    putExtra(EXTRA_ROUTING, routing.name)
                }
                context.startService(intent)
            }
        }

        internal fun computeNormalizedRmsPcm16Le(pcm: ByteArray): Float {
            if (pcm.size < 2) return 0f
            val sampleCount = pcm.size / 2
            var sumSq = 0.0
            var i = 0
            while (i + 1 < pcm.size) {
                val lo = pcm[i].toInt() and 0xFF
                val hi = pcm[i + 1].toInt()
                val sample = ((hi shl 8) or lo).toShort().toDouble() / 32768.0
                sumSq += sample * sample
                i += 2
            }
            val rms = sqrt(sumSq / sampleCount)
            return (rms * 3.2).toFloat().coerceIn(0f, 1f)
        }
    }
}
