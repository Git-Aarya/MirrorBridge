package com.mirrorbridge.lsposed.ipc

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import de.robv.android.xposed.XposedBridge
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

/**
 * Background IPC client running inside the hooked Android process.
 *
 * Connects to MirrorBridge Android App's local TCP loopback server (`127.0.0.1:7879`)
 * with automatic exponential reconnect backoff:
 * - Receives `0x01` (`VIDEO_JPEG`): decodes and stores the latest PC screen [Bitmap] atomically.
 * - Receives `0x02` (`AUDIO_PC_MIC`): writes 16 kHz mono PCM16 into [pcMicRingBuffer].
 * - Sends `0x03` (`AUDIO_PHONE_AI`): streams intercepted AI voice (16 kHz mono PCM16) asynchronously.
 * - Sends `0x10` (`IPC_HOOK_STATUS`): periodic heartbeat & instant change bitmask of active hooks.
 */
object IpcBridgeClient {

    private const val CONNECT_TIMEOUT_MS = 1_500
    private const val INITIAL_RECONNECT_DELAY_MS = 500L
    private const val MAX_RECONNECT_DELAY_MS = 3_000L
    private const val HEARTBEAT_INTERVAL_MS = 1_000L
    private const val HOOK_ACTIVITY_TTL_MS = 2_500L
    private const val PC_MIC_JITTER_HOLD_MS = 350L
    private const val OUTBOUND_QUEUE_CAPACITY = 64

    private val started = AtomicBoolean(false)
    private val connected = AtomicBoolean(false)
    private val activeSocket = AtomicReference<Socket?>(null)

    private val latestVideoBitmap = AtomicReference<Bitmap?>(null)
    private val lastVideoFrameMs = AtomicLong(0L)
    private val videoFrameSequence = AtomicLong(0L)

    val pcMicRingBuffer = PcmRingBuffer(PcmRingBuffer.DEFAULT_CAPACITY_BYTES)
    private val lastPcMicAudioMs = AtomicLong(0L)

    private val outboundQueue = ArrayBlockingQueue<ByteArray>(OUTBOUND_QUEUE_CAPACITY)

    // Hook activity state
    private val activeCameraSessions = AtomicInteger(0)
    private val lastMicHookActiveMs = AtomicLong(0L)
    private val lastSpeakerHookActiveMs = AtomicLong(0L)
    private val lastReportedBitmask = AtomicInteger(-1)

    @Volatile
    private var hostPackage: String = "unknown"

    val isConnected: Boolean
        get() = connected.get()

    /**
     * Starts the background IPC daemon threads once per hooked process.
     */
    fun start(packageName: String) {
        hostPackage = packageName
        if (!started.compareAndSet(false, true)) return

        val readerThread = Thread({ connectionLoop() }, "MirrorBridge-IpcReader").apply {
            isDaemon = true
            priority = Thread.NORM_PRIORITY
        }
        val writerThread = Thread({ writerLoop() }, "MirrorBridge-IpcWriter").apply {
            isDaemon = true
            priority = Thread.NORM_PRIORITY
        }
        val heartbeatThread = Thread({ heartbeatLoop() }, "MirrorBridge-IpcHeartbeat").apply {
            isDaemon = true
            priority = Thread.MIN_PRIORITY + 1
        }

        readerThread.start()
        writerThread.start()
        heartbeatThread.start()
        log("IPC bridge daemon started for $packageName -> ${IpcProtocol.DEFAULT_HOST}:${IpcProtocol.DEFAULT_PORT}")
    }

    /**
     * Returns the latest decoded PC screen frame, or `null` if unavailable / shutter active.
     */
    fun getLatestVideoFrame(): Bitmap? = latestVideoBitmap.get()

    fun getVideoFrameSequence(): Long = videoFrameSequence.get()

    fun getLastVideoFrameTimestampMs(): Long = lastVideoFrameMs.get()

    /**
     * Returns true when MirrorBridge IPC is connected AND live PC headset microphone audio
     * is currently flowing (either bytes waiting in ring buffer or received within jitter window).
     */
    fun shouldInjectPcMic(): Boolean {
        if (!connected.get()) return false
        if (pcMicRingBuffer.availableBytes() >= 2) return true
        val lastMs = lastPcMicAudioMs.get()
        return lastMs > 0L && (System.currentTimeMillis() - lastMs) <= PC_MIC_JITTER_HOLD_MS
    }

    /**
     * Enqueues intercepted AI voice (16 kHz mono signed 16-bit LE PCM) to be sent
     * as `0x03` (`AUDIO_PHONE_AI`). Never blocks the caller's audio thread.
     */
    fun sendPhoneAiAudio(pcm16Mono16k: ByteArray, offset: Int = 0, length: Int = pcm16Mono16k.size - offset) {
        if (!connected.get() || length <= 0) return
        val frame = IpcFrameCodec.encode(
            msgType = IpcProtocol.MSG_AUDIO_PHONE_AI,
            timestampMs = System.currentTimeMillis(),
            payload = pcm16Mono16k,
            offset = offset,
            length = length
        )
        enqueueOutbound(frame)
    }

    fun setCameraHookCount(activeSessions: Int) {
        activeCameraSessions.set(activeSessions.coerceAtLeast(0))
        maybePushStatusIfChanged()
    }

    fun incrementCameraHookActive() {
        activeCameraSessions.incrementAndGet()
        maybePushStatusIfChanged()
    }

    fun decrementCameraHookActive() {
        activeCameraSessions.updateAndGet { current -> (current - 1).coerceAtLeast(0) }
        maybePushStatusIfChanged()
    }

    fun notifyMicHookActive() {
        lastMicHookActiveMs.set(System.currentTimeMillis())
        maybePushStatusIfChanged()
    }

    fun notifySpeakerHookActive() {
        lastSpeakerHookActiveMs.set(System.currentTimeMillis())
        maybePushStatusIfChanged()
    }

    fun computeHookStatusBitmask(nowMs: Long = System.currentTimeMillis()): Int {
        var mask = 0
        if (activeCameraSessions.get() > 0) {
            mask = mask or IpcProtocol.HOOK_BIT_CAMERA
        }
        val micTs = lastMicHookActiveMs.get()
        if (micTs > 0L && (nowMs - micTs) <= HOOK_ACTIVITY_TTL_MS) {
            mask = mask or IpcProtocol.HOOK_BIT_MIC
        }
        val spkTs = lastSpeakerHookActiveMs.get()
        if (spkTs > 0L && (nowMs - spkTs) <= HOOK_ACTIVITY_TTL_MS) {
            mask = mask or IpcProtocol.HOOK_BIT_SPEAKER
        }
        return mask
    }

    private fun enqueueOutbound(encodedFrame: ByteArray) {
        if (!outboundQueue.offer(encodedFrame)) {
            // Bounded queue full: drop oldest packet to keep voice real-time
            outboundQueue.poll()
            outboundQueue.offer(encodedFrame)
        }
    }

    private fun maybePushStatusIfChanged() {
        if (!connected.get()) return
        val currentMask = computeHookStatusBitmask()
        val prev = lastReportedBitmask.getAndSet(currentMask)
        if (prev != currentMask) {
            enqueueOutbound(IpcFrameCodec.encodeHookStatus(currentMask))
        }
    }

    private fun connectionLoop() {
        var backoffMs = INITIAL_RECONNECT_DELAY_MS
        val decodeOptions = BitmapFactory.Options().apply {
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inMutable = false
        }

        while (true) {
            var socket: Socket? = null
            try {
                socket = Socket().apply {
                    tcpNoDelay = true
                    receiveBufferSize = 256 * 1024
                    sendBufferSize = 64 * 1024
                }
                socket.connect(
                    InetSocketAddress(IpcProtocol.DEFAULT_HOST, IpcProtocol.DEFAULT_PORT),
                    CONNECT_TIMEOUT_MS
                )

                activeSocket.set(socket)
                connected.set(true)
                backoffMs = INITIAL_RECONNECT_DELAY_MS
                lastReportedBitmask.set(-1)
                log("Connected to MirrorBridge IPC (${hostPackage})")

                // Immediately report initial hook status on connect
                maybePushStatusIfChanged()

                val input = BufferedInputStream(socket.getInputStream(), 65_536)
                while (connected.get()) {
                    val frame = IpcFrameCodec.readFrame(input) ?: break
                    handleInboundFrame(frame, decodeOptions)
                }
            } catch (_: IOException) {
                // MirrorBridge app not listening or socket disconnected; retry silently with backoff
            } catch (t: Throwable) {
                log("IPC reader error in $hostPackage: ${t.javaClass.simpleName}: ${t.message}")
            } finally {
                val wasConnected = connected.getAndSet(false)
                activeSocket.compareAndSet(socket, null)
                closeQuietly(socket)
                latestVideoBitmap.set(null)
                pcMicRingBuffer.clear()
                outboundQueue.clear()
                lastPcMicAudioMs.set(0L)
                lastReportedBitmask.set(-1)
                if (wasConnected) {
                    log("Disconnected from MirrorBridge IPC ($hostPackage), reconnecting...")
                }
            }

            try {
                Thread.sleep(backoffMs)
            } catch (_: InterruptedException) {
                return
            }
            backoffMs = (backoffMs * 2L).coerceAtMost(MAX_RECONNECT_DELAY_MS)
        }
    }

    private fun handleInboundFrame(frame: IpcFrame, decodeOptions: BitmapFactory.Options) {
        when (frame.msgType) {
            IpcProtocol.MSG_VIDEO_JPEG -> {
                if (frame.payload.isEmpty()) {
                    // Empty JPEG payload signals privacy shutter / frame clear
                    latestVideoBitmap.set(null)
                    videoFrameSequence.incrementAndGet()
                    lastVideoFrameMs.set(System.currentTimeMillis())
                } else {
                    try {
                        val bmp = BitmapFactory.decodeByteArray(
                            frame.payload,
                            0,
                            frame.payload.size,
                            decodeOptions
                        )
                        if (bmp != null) {
                            // Atomic swap without manual recycle so concurrent Canvas draw never hits recycled bitmap
                            latestVideoBitmap.set(bmp)
                            videoFrameSequence.incrementAndGet()
                            lastVideoFrameMs.set(System.currentTimeMillis())
                        }
                    } catch (_: Throwable) {
                        // Ignore malformed JPEG frame cleanly
                    }
                }
            }

            IpcProtocol.MSG_AUDIO_PC_MIC -> {
                if (frame.payload.isNotEmpty()) {
                    pcMicRingBuffer.write(frame.payload, 0, frame.payload.size)
                    lastPcMicAudioMs.set(System.currentTimeMillis())
                }
            }
        }
    }

    private fun writerLoop() {
        var currentSocket: Socket? = null
        var bufferedOut: BufferedOutputStream? = null

        while (true) {
            try {
                val packet = outboundQueue.poll(500, TimeUnit.MILLISECONDS) ?: continue
                if (!connected.get()) continue

                val sock = activeSocket.get()
                if (sock == null || sock.isClosed || !sock.isConnected) continue

                if (sock !== currentSocket || bufferedOut == null) {
                    currentSocket = sock
                    bufferedOut = BufferedOutputStream(sock.getOutputStream(), 16_384)
                }

                bufferedOut.write(packet)
                // Drain any immediately queued packets before flushing for lower syscall overhead
                var drained = 0
                while (drained < 8) {
                    val next = outboundQueue.poll() ?: break
                    bufferedOut.write(next)
                    drained++
                }
                bufferedOut.flush()
            } catch (_: IOException) {
                currentSocket = null
                bufferedOut = null
                val sock = activeSocket.getAndSet(null)
                connected.set(false)
                closeQuietly(sock)
            } catch (_: InterruptedException) {
                return
            } catch (_: Throwable) {
                currentSocket = null
                bufferedOut = null
            }
        }
    }

    private fun heartbeatLoop() {
        while (true) {
            try {
                Thread.sleep(HEARTBEAT_INTERVAL_MS)
                if (!connected.get()) continue
                val mask = computeHookStatusBitmask()
                lastReportedBitmask.set(mask)
                enqueueOutbound(IpcFrameCodec.encodeHookStatus(mask))
            } catch (_: InterruptedException) {
                return
            } catch (_: Throwable) {
                // Never crash daemon heartbeat thread
            }
        }
    }

    private fun closeQuietly(socket: Socket?) {
        try {
            socket?.close()
        } catch (_: Throwable) {
        }
    }

    private fun log(msg: String) {
        try {
            XposedBridge.log("[MirrorBridge][IPC] $msg")
        } catch (_: Throwable) {
        }
    }
}
