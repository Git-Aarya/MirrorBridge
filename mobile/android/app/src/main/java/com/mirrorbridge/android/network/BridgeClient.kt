package com.mirrorbridge.android.network

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.SystemClock
import com.mirrorbridge.android.ipc.LocalIpcServer
import com.mirrorbridge.android.protocol.ClientCapabilities
import com.mirrorbridge.android.protocol.ControlMessage
import com.mirrorbridge.android.protocol.MirrorProtocol
import com.mirrorbridge.android.protocol.StreamConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import java.net.Inet4Address
import java.nio.charset.StandardCharsets
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

sealed interface ConnectionState {
    data object Disconnected : ConnectionState
    data class Connecting(val host: String, val port: Int, val isUsb: Boolean) : ConnectionState
    data class Authenticating(val host: String, val port: Int, val isUsb: Boolean) : ConnectionState
    data class Connected(
        val sessionId: String,
        val hostName: String,
        val hostOs: String,
        val host: String,
        val port: Int,
        val isUsb: Boolean
    ) : ConnectionState

    data class Error(val message: String, val isAuthError: Boolean = false) : ConnectionState
}

data class VideoFrame(
    val bitmap: Bitmap,
    val sequence: Long,
    val timestampMs: Long,
    val width: Int,
    val height: Int
)

data class StreamStats(
    val rttMs: Long? = null,
    val fps: Float = 0f,
    val kbps: Int = 0,
    val frameWidth: Int = 0,
    val frameHeight: Int = 0,
    val rxVideoFrames: Long = 0L,
    val rxMicFrames: Long = 0L,
    val txAiAudioFrames: Long = 0L
)

data class DiscoveredDesktop(
    val serviceName: String,
    val hostName: String,
    val hostAddress: String,
    val port: Int,
    val os: String,
    val protocolVersion: String
)

/**
 * MirrorBridge WebSocket + mDNS (`_mirrorbridge._tcp.`) client.
 *
 * Features:
 * - 1-tap USB ADB reverse tunnel (`ws://127.0.0.1:7878/ws`) and LAN Wi-Fi (`ws://<host>:<port>/ws`)
 * - PIN authentication handshake (`hello` -> `auth_ok` / `auth_err`)
 * - RTT ping/pong heartbeat & live FPS / Kbps telemetry
 * - Latest-frame-wins JPEG decoder using double-buffered reusable Bitmaps (`inBitmap`)
 * - Immediate privacy shutter clearing (`shutter` message)
 * - Incoming PC mic PCM16LE callback (`0x02`) + outgoing Phone AI PCM16LE sender (`0x03`)
 */
class BridgeClient(
    context: Context,
    private val localIpcServer: LocalIpcServer
) {
    private val appContext = context.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val okHttpClient: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(6, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .writeTimeout(5, TimeUnit.SECONDS)
        .pingInterval(10, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .build()

    // Dedicated single-threaded decoder so WebSocket reads never stall on JPEG decoding
    private val decodeExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "MirrorBridge-JpegDecoder").apply { isDaemon = true }
    }
    private val latestPendingJpeg = AtomicReference<PendingJpeg?>(null)
    private val decodeScheduled = AtomicBoolean(false)
    private val frameSequence = AtomicLong(0L)

    // Double-buffered mutable bitmaps for zero-churn BitmapFactory.Options.inBitmap reuse
    private val bitmapSlots = arrayOfNulls<Bitmap>(2)
    private var nextSlotIndex = 0

    @Volatile
    private var webSocket: WebSocket? = null

    @Volatile
    private var activeAttemptId = 0L
    private val attemptCounter = AtomicLong(0L)

    @Volatile
    private var currentHost: String = MirrorProtocol.USB_LOOPBACK_HOST

    @Volatile
    private var currentPort: Int = MirrorProtocol.DEFAULT_PORT

    @Volatile
    private var currentPin: String = ""

    @Volatile
    private var currentIsUsb: Boolean = true

    private var retryJob: Job? = null
    private var retryDelayMs = 1000L
    private var userInitiatedDisconnect = true
    @Volatile private var lastReceivedAtMs = 0L
    private var heartbeatJob: Job? = null
    private var statsJob: Job? = null

    // Telemetry accumulators (reset every 1 s)
    private val windowBytes = AtomicLong(0L)
    private val windowVideoFrames = AtomicLong(0L)
    private val totalRxVideoFrames = AtomicLong(0L)
    private val totalRxMicFrames = AtomicLong(0L)
    private val totalTxAiFrames = AtomicLong(0L)

    private val _connectionState = MutableStateFlow<ConnectionState>(ConnectionState.Disconnected)
    val connectionState: StateFlow<ConnectionState> = _connectionState.asStateFlow()

    private val _streamConfig = MutableStateFlow(StreamConfig())
    val streamConfig: StateFlow<StreamConfig> = _streamConfig.asStateFlow()

    private val _shutterActive = MutableStateFlow(false)
    val shutterActive: StateFlow<Boolean> = _shutterActive.asStateFlow()

    private val _currentVideoFrame = MutableStateFlow<VideoFrame?>(null)
    val currentVideoFrame: StateFlow<VideoFrame?> = _currentVideoFrame.asStateFlow()

    private val _currentBitmap = MutableStateFlow<Bitmap?>(null)
    val currentBitmap: StateFlow<Bitmap?> = _currentBitmap.asStateFlow()

    private val _stats = MutableStateFlow(StreamStats())
    val stats: StateFlow<StreamStats> = _stats.asStateFlow()

    private val _clientStatus = MutableStateFlow(ControlMessage.ClientStatus())
    val clientStatus: StateFlow<ControlMessage.ClientStatus> = _clientStatus.asStateFlow()

    // mDNS discovery state
    private val _discoveredDesktops = MutableStateFlow<List<DiscoveredDesktop>>(emptyList())
    val discoveredDesktops: StateFlow<List<DiscoveredDesktop>> = _discoveredDesktops.asStateFlow()

    private val _isDiscovering = MutableStateFlow(false)
    val isDiscovering: StateFlow<Boolean> = _isDiscovering.asStateFlow()

    private val discoveredMap = ConcurrentHashMap<String, DiscoveredDesktop>()
    private val nsdManager: NsdManager? =
        appContext.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private var multicastLock: WifiManager.MulticastLock? = null
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private val serviceInfoCallbacks = ConcurrentHashMap<String, Any>()
    private val resolveExecutor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "MirrorBridge-NsdResolve").apply { isDaemon = true }
    }

    /**
     * Consumer for incoming PC headset mic PCM16LE audio (`0x02`).
     * When null (e.g. AudioService stopped), BridgeClient still forwards `0x02` directly
     * to [LocalIpcServer] so rooted LSPosed AudioRecord hooks remain active.
     */
    @Volatile
    var onPcMicAudio: ((timestampMs: Long, pcmPayload: ByteArray) -> Unit)? = null

    init {
        // Wire rooted LSPosed intercepted AI voice (0x03) -> WebSocket upstream
        localIpcServer.onPhoneAiAudio = { tsMs, pcmPayload ->
            sendPhoneAiAudio(pcmPayload, tsMs)
        }
        localIpcServer.onHookStateChanged = { ipcState ->
            updateClientStatus { it.copy(lsposedConnected = ipcState.isLsposedConnected) }
        }
    }

    val isConnected: Boolean
        get() = _connectionState.value is ConnectionState.Connected

    fun connectUsb(pin: String) {
        connect(
            host = MirrorProtocol.USB_LOOPBACK_HOST,
            port = MirrorProtocol.DEFAULT_PORT,
            pin = pin,
            isUsb = true
        )
    }

    @Synchronized
    fun connect(host: String, port: Int, pin: String, isUsb: Boolean = false) {
        val cleanHost = host.trim()
        val cleanPin = pin.trim()
        if (cleanHost.isEmpty()) {
            _connectionState.value = ConnectionState.Error("Host address is required")
            return
        }
        if (port !in 1..65535) {
            _connectionState.value = ConnectionState.Error("Port must be between 1 and 65535")
            return
        }

        disconnectInternal(emitDisconnected = false)
        userInitiatedDisconnect = false
        retryDelayMs = 1000L
        currentHost = cleanHost
        currentPort = port
        currentPin = cleanPin
        currentIsUsb = isUsb

        openSocket()
    }

    private fun openSocket() {
        retryJob?.cancel()
        retryJob = null
        val attemptId = attemptCounter.incrementAndGet()
        activeAttemptId = attemptId
        _connectionState.value = ConnectionState.Connecting(currentHost, currentPort, currentIsUsb)
        val request = Request.Builder().url("ws://$currentHost:$currentPort/ws").build()
        webSocket = okHttpClient.newWebSocket(request, BridgeWebSocketListener(attemptId))
    }

    @Synchronized
    fun disconnect() {
        userInitiatedDisconnect = true
        currentPin = ""
        disconnectInternal(emitDisconnected = true)
    }

    private fun stale() = isConnected && SystemClock.elapsedRealtime() - lastReceivedAtMs > 14_000L

    @Synchronized
    fun reconnectIfNeeded() {
        if (userInitiatedDisconnect) return
        if (retryJob != null || stale()) {
            disconnectInternal(false)
            openSocket()
        }
    }

    @Synchronized
    private fun socketLost(attemptId: Long, authError: String? = null) {
        if (attemptId != activeAttemptId || userInitiatedDisconnect) return
        disconnectInternal(false)
        if (authError != null) {
            currentPin = ""
            _connectionState.value = ConnectionState.Error(authError, isAuthError = true)
            return
        }
        _connectionState.value = ConnectionState.Connecting(currentHost, currentPort, currentIsUsb)
        val generation = activeAttemptId
        val waitMs = retryDelayMs
        retryDelayMs = (waitMs * 2).coerceAtMost(8000L)
        retryJob = scope.launch {
            delay(waitMs)
            synchronized(this@BridgeClient) {
                if (generation == activeAttemptId && !userInitiatedDisconnect) openSocket()
            }
        }
    }

    private fun disconnectInternal(emitDisconnected: Boolean) {
        retryJob?.cancel()
        retryJob = null
        activeAttemptId = attemptCounter.incrementAndGet()
        heartbeatJob?.cancel()
        heartbeatJob = null
        statsJob?.cancel()
        statsJob = null

        val ws = webSocket
        webSocket = null
        if (emitDisconnected) ws?.close(1000, "client_disconnect") else ws?.cancel()

        latestPendingJpeg.set(null)
        clearDisplayedFrame()
        _shutterActive.value = false
        resetStats()

        if (emitDisconnected) {
            _connectionState.value = ConnectionState.Disconnected
        }
    }

    fun sendPhoneAiAudio(
        pcmBytes: ByteArray,
        timestampMs: Long = System.currentTimeMillis(),
        offset: Int = 0,
        length: Int = pcmBytes.size
    ): Boolean {
        val ws = webSocket ?: return false
        if (_connectionState.value !is ConnectionState.Connected) return false
        if (!_streamConfig.value.phoneToPcEnabled) return false
        if (length <= 0) return false

        // Drop frame rather than letting WebSocket outbound queue build latency
        if (ws.queueSize() > MAX_WS_QUEUE_BYTES) return false

        val frame = MirrorProtocol.encodeBinaryFrame(
            type = MirrorProtocol.AUDIO_PHONE_AI,
            timestampMs = timestampMs,
            payload = pcmBytes,
            offset = offset,
            length = length
        )
        val sent = ws.send(frame.toByteString(0, frame.size))
        if (sent) {
            totalTxAiFrames.incrementAndGet()
        }
        return sent
    }

    fun updateClientStatus(transform: (ControlMessage.ClientStatus) -> ControlMessage.ClientStatus) {
        val next = transform(_clientStatus.value)
        if (next != _clientStatus.value) {
            _clientStatus.value = next
            sendControlMessage(next)
        }
    }

    fun sendControlMessage(message: ControlMessage): Boolean {
        val ws = webSocket ?: return false
        val payload = MirrorProtocol.encodeControl(message)
        return ws.send(payload)
    }

    fun sendCaption(
        text: String,
        speaker: String = "ai",
        isFinal: Boolean = false
    ): Boolean {
        if (text.isBlank()) return false
        if (_connectionState.value !is ConnectionState.Connected) return false
        return sendControlMessage(
            ControlMessage.Caption(
                speaker = speaker,
                text = text,
                isFinal = isFinal
            )
        )
    }

    // -------------------------------------------------------------------------
    // Android NsdManager mDNS Discovery (`_mirrorbridge._tcp.`)
    // -------------------------------------------------------------------------

    fun startLanDiscovery() {
        val mgr = nsdManager ?: return
        if (_isDiscovering.value) return

        discoveredMap.clear()
        _discoveredDesktops.value = emptyList()

        runCatching {
            val wifiManager = appContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            if (multicastLock == null && wifiManager != null) {
                multicastLock = wifiManager.createMulticastLock("MirrorBridge-mDNS").apply {
                    setReferenceCounted(false)
                }
            }
            multicastLock?.acquire()
        }

        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {
                _isDiscovering.value = true
            }

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                val type = serviceInfo.serviceType
                if (!type.contains("_mirrorbridge._tcp")) return
                resolveDiscoveredService(mgr, serviceInfo)
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                discoveredMap.remove(serviceInfo.serviceName)
                publishDiscoveredList()
            }

            override fun onDiscoveryStopped(serviceType: String) {
                _isDiscovering.value = false
            }

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                _isDiscovering.value = false
                runCatching { mgr.stopServiceDiscovery(this) }
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {
                _isDiscovering.value = false
            }
        }

        discoveryListener = listener
        runCatching {
            mgr.discoverServices(
                MirrorProtocol.MDNS_SERVICE_TYPE,
                NsdManager.PROTOCOL_DNS_SD,
                listener
            )
        }.onFailure {
            _isDiscovering.value = false
        }
    }

    fun stopLanDiscovery() {
        val mgr = nsdManager
        val listener = discoveryListener
        discoveryListener = null

        if (mgr != null && listener != null) {
            runCatching { mgr.stopServiceDiscovery(listener) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE && mgr != null) {
            for (cb in serviceInfoCallbacks.values) {
                runCatching {
                    mgr.unregisterServiceInfoCallback(cb as NsdManager.ServiceInfoCallback)
                }
            }
        }
        serviceInfoCallbacks.clear()
        runCatching {
            if (multicastLock?.isHeld == true) multicastLock?.release()
        }
        _isDiscovering.value = false
    }

    fun refreshLanDiscovery() {
        stopLanDiscovery()
        startLanDiscovery()
    }

    private fun resolveDiscoveredService(mgr: NsdManager, serviceInfo: NsdServiceInfo) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val key = serviceInfo.serviceName
            val existing = serviceInfoCallbacks.remove(key)
            if (existing != null) {
                runCatching {
                    mgr.unregisterServiceInfoCallback(existing as NsdManager.ServiceInfoCallback)
                }
            }
            val callback = object : NsdManager.ServiceInfoCallback {
                override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) = Unit

                override fun onServiceUpdated(resolved: NsdServiceInfo) {
                    val hostAddr = resolved.hostAddresses
                        .firstOrNull { it is Inet4Address }?.hostAddress
                        ?: resolved.hostAddresses.firstOrNull()?.hostAddress
                        ?: return
                    recordDiscoveredDesktop(resolved, hostAddr)
                }

                override fun onServiceLost() {
                    discoveredMap.remove(key)
                    publishDiscoveredList()
                }

                override fun onServiceInfoCallbackUnregistered() = Unit
            }
            serviceInfoCallbacks[key] = callback
            runCatching {
                mgr.registerServiceInfoCallback(serviceInfo, resolveExecutor, callback)
            }
        } else {
            resolveExecutor.execute {
                val latch = java.util.concurrent.CountDownLatch(1)
                @Suppress("DEPRECATION")
                mgr.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                        latch.countDown()
                    }

                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        @Suppress("DEPRECATION")
                        val hostAddr = resolved.host?.hostAddress
                        if (!hostAddr.isNullOrBlank()) {
                            recordDiscoveredDesktop(resolved, hostAddr)
                        }
                        latch.countDown()
                    }
                })
                runCatching { latch.await(3, TimeUnit.SECONDS) }
            }
        }
    }

    private fun recordDiscoveredDesktop(resolved: NsdServiceInfo, hostAddr: String) {
        val attrs = resolved.attributes
        fun attr(key: String): String? =
            attrs[key]?.let { String(it, StandardCharsets.UTF_8).trim() }?.takeIf { it.isNotEmpty() }

        val port = attr("port")?.toIntOrNull()
            ?: resolved.port.takeIf { it in 1..65535 }
            ?: MirrorProtocol.DEFAULT_PORT
        val hostName = attr("host") ?: resolved.serviceName
        val os = attr("os") ?: "desktop"
        val version = attr("v") ?: "1"

        val entry = DiscoveredDesktop(
            serviceName = resolved.serviceName,
            hostName = hostName,
            hostAddress = hostAddr,
            port = port,
            os = os,
            protocolVersion = version
        )
        discoveredMap[resolved.serviceName] = entry
        publishDiscoveredList()
    }

    private fun publishDiscoveredList() {
        _discoveredDesktops.value = discoveredMap.values
            .sortedBy { it.hostName.lowercase() }
    }

    // -------------------------------------------------------------------------
    // WebSocket Listener & Frame Pipeline
    // -------------------------------------------------------------------------

    private inner class BridgeWebSocketListener(
        private val attemptId: Long
    ) : WebSocketListener() {

        override fun onOpen(webSocket: WebSocket, response: Response) = synchronized(this@BridgeClient) {
            if (attemptId != activeAttemptId) {
                webSocket.close(1000, "stale")
                return
            }
            _connectionState.value = ConnectionState.Authenticating(
                host = currentHost,
                port = currentPort,
                isUsb = currentIsUsb
            )

            val deviceName = buildDeviceName()
            val hello = ControlMessage.Hello(
                pin = currentPin,
                deviceName = deviceName,
                platform = "android",
                capabilities = ClientCapabilities(
                    screenViewer = true,
                    audioPlaybackCapture = true,
                    youtubeUidExclusion = true,
                    lsposedHooks = localIpcServer.state.value.hookStatus.anyActive,
                    pip = true
                )
            )
            webSocket.send(MirrorProtocol.encodeControl(hello))
            Unit
        }

        override fun onMessage(webSocket: WebSocket, text: String) = synchronized(this@BridgeClient) {
            if (attemptId != activeAttemptId) return
            lastReceivedAtMs = SystemClock.elapsedRealtime()
            windowBytes.addAndGet(text.length.toLong())

            val msg = try {
                MirrorProtocol.decodeControl(text)
            } catch (_: Exception) {
                return
            }

            when (msg) {
                is ControlMessage.AuthOk -> {
                    retryDelayMs = 1000L
                    _streamConfig.value = msg.config
                    applyShutterState(msg.config.shutterActive)
                    _connectionState.value = ConnectionState.Connected(
                        sessionId = msg.sessionId,
                        hostName = msg.hostName,
                        hostOs = msg.hostOs,
                        host = currentHost,
                        port = currentPort,
                        isUsb = currentIsUsb
                    )
                    startHeartbeatAndStatsLoops(attemptId)
                    sendControlMessage(_clientStatus.value)
                }

                is ControlMessage.AuthErr -> {
                    val readableReason = when (msg.reason) {
                        "invalid_pin" -> "Invalid PIN. Check the 6-digit PIN on your PC."
                        else -> "Authentication rejected: ${msg.reason}"
                    }
                    socketLost(attemptId, readableReason)
                }

                is ControlMessage.Ping -> {
                    sendControlMessage(ControlMessage.Pong(tsMs = msg.tsMs))
                }

                is ControlMessage.Pong -> {
                    val rtt = (System.currentTimeMillis() - msg.tsMs).coerceAtLeast(0L)
                    _stats.value = _stats.value.copy(rttMs = rtt)
                }

                is ControlMessage.Caption -> Unit

                is ControlMessage.Config -> {
                    val cfg = msg.toStreamConfig()
                    _streamConfig.value = cfg
                    applyShutterState(cfg.shutterActive)
                }

                is ControlMessage.Shutter -> {
                    applyShutterState(msg.active)
                }

                is ControlMessage.Hello,
                is ControlMessage.ClientStatus,
                is ControlMessage.Unknown -> Unit
            }
            Unit
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            if (attemptId != activeAttemptId) return
            lastReceivedAtMs = SystemClock.elapsedRealtime()
            val raw = bytes.toByteArray()
            windowBytes.addAndGet(raw.size.toLong())
            if (raw.size < MirrorProtocol.BINARY_HEADER_SIZE) return

            val msgType = raw[0]
            when (msgType) {
                MirrorProtocol.VIDEO_JPEG -> {
                    if (_shutterActive.value) return
                    val tsMs = MirrorProtocol.readU64Le(raw, 1)
                    // Forward directly to LSPosed Camera2 hook over local TCP IPC
                    localIpcServer.broadcastRawWsFrame(raw)
                    enqueueJpegDecode(tsMs, raw)
                }

                MirrorProtocol.AUDIO_PC_MIC -> {
                    val frame = MirrorProtocol.decodeBinaryFrame(raw)
                    totalRxMicFrames.incrementAndGet()
                    val audioCallback = onPcMicAudio
                    if (audioCallback != null) {
                        audioCallback.invoke(frame.timestampMs, frame.payload)
                    } else {
                        // Even without BridgeAudioService running, deliver PC mic to LSPosed AudioRecord hook
                        localIpcServer.broadcastPcMicAudio(frame.timestampMs, frame.payload)
                    }
                }
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            if (code == MirrorProtocol.WS_CLOSE_AUTH_ERR) {
                socketLost(attemptId, "Invalid PIN (code 4001)")
            } else {
                webSocket.close(code, reason)
            }
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
            socketLost(attemptId, if (code == MirrorProtocol.WS_CLOSE_AUTH_ERR) "Invalid PIN (code 4001)" else null)
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            socketLost(attemptId)
        }
    }

    private fun applyShutterState(active: Boolean) {
        _shutterActive.value = active
        if (active) {
            latestPendingJpeg.set(null)
            clearDisplayedFrame()
        }
    }

    private fun enqueueJpegDecode(timestampMs: Long, rawWsFrame: ByteArray) {
        latestPendingJpeg.set(PendingJpeg(timestampMs, rawWsFrame))
        if (decodeScheduled.compareAndSet(false, true)) {
            decodeExecutor.execute(::drainDecodeQueue)
        }
    }

    private fun drainDecodeQueue() {
        try {
            while (true) {
                val item = latestPendingJpeg.getAndSet(null) ?: break
                if (_shutterActive.value) continue
                val payloadOffset = MirrorProtocol.BINARY_HEADER_SIZE
                val payloadLen = item.rawWsFrame.size - payloadOffset
                if (payloadLen <= 0) continue

                val decoded = decodeJpegIntoPool(item.rawWsFrame, payloadOffset, payloadLen) ?: continue
                if (_shutterActive.value) continue

                val seq = frameSequence.incrementAndGet()
                windowVideoFrames.incrementAndGet()
                totalRxVideoFrames.incrementAndGet()

                _currentVideoFrame.value = VideoFrame(
                    bitmap = decoded,
                    sequence = seq,
                    timestampMs = item.timestampMs,
                    width = decoded.width,
                    height = decoded.height
                )
                _currentBitmap.value = decoded
            }
        } finally {
            decodeScheduled.set(false)
            if (latestPendingJpeg.get() != null && decodeScheduled.compareAndSet(false, true)) {
                decodeExecutor.execute(::drainDecodeQueue)
            }
        }
    }

    private fun decodeJpegIntoPool(data: ByteArray, offset: Int, length: Int): Bitmap? {
        val boundsOpts = BitmapFactory.Options().apply {
            inJustDecodeBounds = true
        }
        BitmapFactory.decodeByteArray(data, offset, length, boundsOpts)
        val width = boundsOpts.outWidth
        val height = boundsOpts.outHeight
        if (width <= 0 || height <= 0) return null

        val slot = nextSlotIndex
        val reusable = bitmapSlots[slot]
        val canReuse = reusable != null &&
            !reusable.isRecycled &&
            reusable.isMutable &&
            reusable.width == width &&
            reusable.height == height &&
            reusable.config == Bitmap.Config.ARGB_8888

        val decodeOpts = BitmapFactory.Options().apply {
            inMutable = true
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inSampleSize = 1
            if (canReuse) {
                inBitmap = reusable
            }
        }

        val bitmap = try {
            BitmapFactory.decodeByteArray(data, offset, length, decodeOpts)
        } catch (_: IllegalArgumentException) {
            decodeOpts.inBitmap = null
            runCatching { BitmapFactory.decodeByteArray(data, offset, length, decodeOpts) }.getOrNull()
        } catch (_: OutOfMemoryError) {
            null
        } ?: return null

        bitmapSlots[slot] = bitmap
        nextSlotIndex = (slot + 1) and 1
        return bitmap
    }

    private fun clearDisplayedFrame() {
        _currentVideoFrame.value = null
        _currentBitmap.value = null
    }

    private fun startHeartbeatAndStatsLoops(attemptId: Long) {
        heartbeatJob?.cancel()
        heartbeatJob = scope.launch {
            while (isActive && attemptId == activeAttemptId) {
                if (stale() || !sendControlMessage(ControlMessage.Ping(tsMs = System.currentTimeMillis()))) {
                    socketLost(attemptId)
                    break
                }
                delay(HEARTBEAT_INTERVAL_MS)
            }
        }

        statsJob?.cancel()
        statsJob = scope.launch {
            var lastTick = System.currentTimeMillis()
            while (isActive && attemptId == activeAttemptId) {
                delay(1000L)
                val now = System.currentTimeMillis()
                val elapsedSec = ((now - lastTick).coerceAtLeast(1L)) / 1000f
                lastTick = now

                val bytes = windowBytes.getAndSet(0L)
                val frames = windowVideoFrames.getAndSet(0L)
                val frame = _currentVideoFrame.value

                _stats.value = _stats.value.copy(
                    fps = frames / elapsedSec,
                    kbps = ((bytes * 8.0) / 1000.0 / elapsedSec).toInt(),
                    frameWidth = frame?.width ?: _stats.value.frameWidth,
                    frameHeight = frame?.height ?: _stats.value.frameHeight,
                    rxVideoFrames = totalRxVideoFrames.get(),
                    rxMicFrames = totalRxMicFrames.get(),
                    txAiAudioFrames = totalTxAiFrames.get()
                )
            }
        }
    }

    private fun resetStats() {
        windowBytes.set(0L)
        windowVideoFrames.set(0L)
        totalRxVideoFrames.set(0L)
        totalRxMicFrames.set(0L)
        totalTxAiFrames.set(0L)
        _stats.value = StreamStats()
    }

    private fun buildDeviceName(): String {
        val manufacturer = Build.MANUFACTURER?.trim().orEmpty()
        val model = Build.MODEL?.trim().orEmpty()
        return when {
            model.isEmpty() -> "Android Device"
            manufacturer.isEmpty() || model.startsWith(manufacturer, ignoreCase = true) -> model
            else -> "${manufacturer.replaceFirstChar { it.uppercase() }} $model"
        }
    }

    private class PendingJpeg(
        val timestampMs: Long,
        val rawWsFrame: ByteArray
    )

    companion object {
        private const val HEARTBEAT_INTERVAL_MS = 2000L
        private const val MAX_WS_QUEUE_BYTES = 64 * 1024L
    }
}
