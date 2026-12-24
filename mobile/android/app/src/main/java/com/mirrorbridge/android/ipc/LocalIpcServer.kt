package com.mirrorbridge.android.ipc

import com.mirrorbridge.android.protocol.HookStatus
import com.mirrorbridge.android.protocol.MirrorProtocol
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
import java.io.EOFException
import java.io.InputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

data class IpcServerState(
    val isRunning: Boolean = false,
    val port: Int = MirrorProtocol.DEFAULT_IPC_PORT,
    val connectedClients: Int = 0,
    val hookStatus: HookStatus = HookStatus(),
    val lastHeartbeatMs: Long? = null,
    val error: String? = null
) {
    val isLsposedConnected: Boolean
        get() = connectedClients > 0
}

/**
 * Local TCP loopback IPC server (`127.0.0.1:7879`) implementing Section 5 of `shared/PROTOCOL.md`.
 *
 * Bridges the MirrorBridge companion app with rooted LSPosed hooks running inside target AI apps:
 * - Outbound to LSPosed: live PC screen JPEG frames (`0x01`) + PC headset mic PCM16LE (`0x02`)
 * - Inbound from LSPosed: intercepted AI voice PCM16LE (`0x03`) + hook bitmask heartbeats (`0x10`)
 */
class LocalIpcServer(
    private val bindPort: Int = MirrorProtocol.DEFAULT_IPC_PORT
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val nextClientId = AtomicInteger(1)
    private val clients = ConcurrentHashMap<Int, ClientSession>()
    private val txPacketCount = AtomicLong(0L)
    private val rxPacketCount = AtomicLong(0L)

    @Volatile
    private var serverSocket: ServerSocket? = null

    @Volatile
    private var acceptJob: Job? = null

    private val _state = MutableStateFlow(IpcServerState(port = bindPort))
    val state: StateFlow<IpcServerState> = _state.asStateFlow()

    @Volatile
    var onPhoneAiAudio: ((timestampMs: Long, pcmPayload: ByteArray) -> Unit)? = null

    @Volatile
    var onHookStateChanged: ((IpcServerState) -> Unit)? = null

    val boundPort: Int
        get() = serverSocket?.localPort ?: bindPort

    @Synchronized
    fun start() {
        if (serverSocket?.isClosed == false) return
        try {
            val socket = ServerSocket().apply {
                reuseAddress = true
                bind(InetSocketAddress(InetAddress.getByName(MirrorProtocol.USB_LOOPBACK_HOST), bindPort), 16)
            }
            serverSocket = socket
            val actualPort = socket.localPort
            _state.value = IpcServerState(
                isRunning = true,
                port = actualPort,
                connectedClients = clients.size,
                hookStatus = computeAggregatedHookStatus()
            )
            acceptJob = scope.launch {
                acceptLoop(socket)
            }
        } catch (e: Exception) {
            _state.value = _state.value.copy(
                isRunning = false,
                error = "IPC bind failed on 127.0.0.1:$bindPort: ${e.message}"
            )
        }
    }

    @Synchronized
    fun stop() {
        acceptJob?.cancel()
        acceptJob = null
        runCatching { serverSocket?.close() }
        serverSocket = null

        val activeClients = clients.values.toList()
        clients.clear()
        for (session in activeClients) {
            session.close()
        }
        val updated = IpcServerState(
            isRunning = false,
            port = bindPort,
            connectedClients = 0,
            hookStatus = HookStatus(),
            lastHeartbeatMs = null
        )
        _state.value = updated
        onHookStateChanged?.invoke(updated)
    }

    fun shutdown() {
        stop()
        scope.cancel()
    }

    fun broadcastVideoFrame(timestampMs: Long, jpegPayload: ByteArray) {
        if (clients.isEmpty()) return
        val packet = MirrorProtocol.encodeIpcPacket(MirrorProtocol.VIDEO_JPEG, timestampMs, jpegPayload)
        broadcastEncodedPacket(packet)
    }

    fun broadcastPcMicAudio(timestampMs: Long, pcmPayload: ByteArray) {
        if (clients.isEmpty()) return
        val packet = MirrorProtocol.encodeIpcPacket(MirrorProtocol.AUDIO_PC_MIC, timestampMs, pcmPayload)
        broadcastEncodedPacket(packet)
    }

    fun broadcastRawWsFrame(wsBinaryFrame: ByteArray) {
        if (clients.isEmpty()) return
        if (wsBinaryFrame.size < MirrorProtocol.BINARY_HEADER_SIZE) return
        val packet = MirrorProtocol.encodeIpcPacketFromBinaryFrame(wsBinaryFrame)
        broadcastEncodedPacket(packet)
    }

    private fun broadcastEncodedPacket(packet: ByteArray) {
        for (session in clients.values) {
            session.enqueue(packet)
        }
        txPacketCount.incrementAndGet()
    }

    private suspend fun acceptLoop(server: ServerSocket) {
        while (scope.isActive && !server.isClosed) {
            val clientSocket = try {
                server.accept()
            } catch (_: SocketException) {
                break
            } catch (_: Exception) {
                if (server.isClosed) break
                continue
            }

            clientSocket.tcpNoDelay = true
            val clientId = nextClientId.getAndIncrement()
            val session = ClientSession(clientId, clientSocket)
            clients[clientId] = session
            publishState(lastHeartbeatMs = _state.value.lastHeartbeatMs)

            session.start(scope) {
                clients.remove(clientId)
                session.close()
                publishState(lastHeartbeatMs = _state.value.lastHeartbeatMs)
            }
        }
    }

    private fun handleInboundPacket(session: ClientSession, body: ByteArray) {
        if (body.size < MirrorProtocol.BINARY_HEADER_SIZE) return
        val frame = MirrorProtocol.decodeBinaryFrame(body)
        rxPacketCount.incrementAndGet()

        when (frame.type) {
            MirrorProtocol.AUDIO_PHONE_AI -> {
                if (frame.payload.isNotEmpty()) {
                    onPhoneAiAudio?.invoke(frame.timestampMs, frame.payload)
                }
            }

            MirrorProtocol.IPC_HOOK_STATUS -> {
                if (frame.payload.isNotEmpty()) {
                    session.hookStatus = HookStatus.fromBitmask(frame.payload[0])
                    publishState(lastHeartbeatMs = System.currentTimeMillis())
                }
            }
        }
    }

    private fun computeAggregatedHookStatus(): HookStatus {
        var combined = HookStatus()
        for (session in clients.values) {
            combined += session.hookStatus
        }
        return combined
    }

    private fun publishState(lastHeartbeatMs: Long?) {
        val updated = _state.value.copy(
            connectedClients = clients.size,
            hookStatus = computeAggregatedHookStatus(),
            lastHeartbeatMs = if (clients.isEmpty()) null else lastHeartbeatMs
        )
        _state.value = updated
        onHookStateChanged?.invoke(updated)
    }

    private inner class ClientSession(
        val id: Int,
        private val socket: Socket
    ) {
        @Volatile
        var hookStatus: HookStatus = HookStatus()

        private val outbound = Channel<ByteArray>(
            capacity = 24,
            onBufferOverflow = BufferOverflow.DROP_OLDEST
        )
        private var readerJob: Job? = null
        private var writerJob: Job? = null

        fun enqueue(packet: ByteArray) {
            outbound.trySend(packet)
        }

        fun start(parentScope: CoroutineScope, onDisconnected: () -> Unit) {
            writerJob = parentScope.launch(Dispatchers.IO) {
                try {
                    val out = socket.getOutputStream()
                    for (packet in outbound) {
                        out.write(packet)
                        out.flush()
                    }
                } catch (_: Exception) {
                    close()
                }
            }

            readerJob = parentScope.launch(Dispatchers.IO) {
                try {
                    val input = socket.getInputStream()
                    val lenPrefix = ByteArray(MirrorProtocol.IPC_LENGTH_PREFIX_SIZE)
                    while (isActive && !socket.isClosed) {
                        readFully(input, lenPrefix, 0, MirrorProtocol.IPC_LENGTH_PREFIX_SIZE)
                        val bodyLen = MirrorProtocol.readU32Le(lenPrefix, 0)
                        if (bodyLen < MirrorProtocol.BINARY_HEADER_SIZE || bodyLen > MirrorProtocol.MAX_IPC_BODY_BYTES) {
                            break
                        }
                        val body = ByteArray(bodyLen)
                        readFully(input, body, 0, bodyLen)
                        handleInboundPacket(this@ClientSession, body)
                    }
                } catch (_: Exception) {
                    // Normal disconnect or malformed stream
                } finally {
                    onDisconnected()
                }
            }
        }

        fun close() {
            outbound.close()
            readerJob?.cancel()
            writerJob?.cancel()
            runCatching { socket.close() }
        }
    }

    companion object {
        private fun readFully(input: InputStream, buffer: ByteArray, offset: Int, length: Int) {
            var remaining = length
            var pos = offset
            while (remaining > 0) {
                val read = input.read(buffer, pos, remaining)
                if (read < 0) throw EOFException("IPC stream closed")
                pos += read
                remaining -= read
            }
        }
    }
}
