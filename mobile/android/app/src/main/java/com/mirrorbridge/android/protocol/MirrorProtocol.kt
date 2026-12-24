package com.mirrorbridge.android.protocol

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

/**
 * Byte-exact implementation of MirrorBridge Wire Protocol Specification (v1).
 *
 * Covers:
 * - Section 2: QR code URI parsing (`mirrorbridge://connect?...` and `http://ip:port/?pin=...`)
 * - Section 3: JSON WebSocket control handshake & status messages
 * - Section 4: 9-byte little-endian binary media frames
 * - Section 5: Android local TCP IPC framing (127.0.0.1:7879) + LSPosed hook bitmask
 */
object MirrorProtocol {

    const val DEFAULT_PORT = 7878
    const val DEFAULT_IPC_PORT = 7879
    const val USB_LOOPBACK_HOST = "127.0.0.1"
    const val MDNS_SERVICE_TYPE = "_mirrorbridge._tcp."
    const val WS_CLOSE_AUTH_ERR = 4001

    const val AUDIO_SAMPLE_RATE = 16_000
    const val AUDIO_CHANNELS = 1
    const val AUDIO_20MS_PCM_BYTES = 640 // 16000 Hz * 0.020 s * 2 bytes (PCM16LE mono)

    // Binary message types (Section 4 & Section 5)
    const val VIDEO_JPEG: Byte = 0x01
    const val AUDIO_PC_MIC: Byte = 0x02
    const val AUDIO_PHONE_AI: Byte = 0x03
    const val IPC_HOOK_STATUS: Byte = 0x10

    const val BINARY_HEADER_SIZE = 9
    const val IPC_LENGTH_PREFIX_SIZE = 4
    const val IPC_HEADER_SIZE = IPC_LENGTH_PREFIX_SIZE + BINARY_HEADER_SIZE // 13 bytes
    const val MAX_IPC_BODY_BYTES = 16 * 1024 * 1024 // 16 MB safety cap

    val json: Json = Json {
        classDiscriminator = "type"
        ignoreUnknownKeys = true
        encodeDefaults = true
        explicitNulls = false
    }

    // -------------------------------------------------------------------------
    // Section 4: Binary Media Frames (9-byte LE header: [type: u8][ts_ms: u64 LE][payload])
    // -------------------------------------------------------------------------

    fun encodeBinaryFrame(
        type: Byte,
        timestampMs: Long,
        payload: ByteArray,
        offset: Int = 0,
        length: Int = payload.size
    ): ByteArray {
        require(offset >= 0 && length >= 0 && offset + length <= payload.size) {
            "Invalid slice offset=$offset length=$length for payload size=${payload.size}"
        }
        val out = ByteArray(BINARY_HEADER_SIZE + length)
        writeBinaryHeader(out, 0, type, timestampMs)
        if (length > 0) {
            System.arraycopy(payload, offset, out, BINARY_HEADER_SIZE, length)
        }
        return out
    }

    fun decodeBinaryFrame(
        bytes: ByteArray,
        offset: Int = 0,
        length: Int = bytes.size
    ): BinaryFrame {
        require(offset >= 0 && length >= BINARY_HEADER_SIZE && offset + length <= bytes.size) {
            "Binary frame too short: length=$length (minimum $BINARY_HEADER_SIZE)"
        }
        val type = bytes[offset]
        val timestampMs = readU64Le(bytes, offset + 1)
        val payloadLen = length - BINARY_HEADER_SIZE
        val payload = ByteArray(payloadLen)
        if (payloadLen > 0) {
            System.arraycopy(bytes, offset + BINARY_HEADER_SIZE, payload, 0, payloadLen)
        }
        return BinaryFrame(type = type, timestampMs = timestampMs, payload = payload)
    }

    // -------------------------------------------------------------------------
    // Section 5: Android Local IPC Packets (4-byte u32 LE body_len + 9-byte header + payload)
    // -------------------------------------------------------------------------

    fun encodeIpcPacket(
        type: Byte,
        timestampMs: Long,
        payload: ByteArray,
        offset: Int = 0,
        length: Int = payload.size
    ): ByteArray {
        require(offset >= 0 && length >= 0 && offset + length <= payload.size) {
            "Invalid slice offset=$offset length=$length for payload size=${payload.size}"
        }
        val bodyLen = BINARY_HEADER_SIZE + length
        val out = ByteArray(IPC_LENGTH_PREFIX_SIZE + bodyLen)
        writeU32Le(out, 0, bodyLen)
        writeBinaryHeader(out, IPC_LENGTH_PREFIX_SIZE, type, timestampMs)
        if (length > 0) {
            System.arraycopy(payload, offset, out, IPC_HEADER_SIZE, length)
        }
        return out
    }

    /**
     * Wraps an already-encoded Section 4 WebSocket binary frame (`[type][ts_ms][payload]`)
     * into a Section 5 IPC packet by prepending the 4-byte u32 LE `body_len`.
     */
    fun encodeIpcPacketFromBinaryFrame(wsBinaryFrame: ByteArray): ByteArray {
        require(wsBinaryFrame.size >= BINARY_HEADER_SIZE) {
            "WebSocket binary frame too short: ${wsBinaryFrame.size}"
        }
        val out = ByteArray(IPC_LENGTH_PREFIX_SIZE + wsBinaryFrame.size)
        writeU32Le(out, 0, wsBinaryFrame.size)
        System.arraycopy(wsBinaryFrame, 0, out, IPC_LENGTH_PREFIX_SIZE, wsBinaryFrame.size)
        return out
    }

    fun decodeIpcPacket(packetBytes: ByteArray): BinaryFrame {
        require(packetBytes.size >= IPC_HEADER_SIZE) {
            "IPC packet too short: ${packetBytes.size} (minimum $IPC_HEADER_SIZE)"
        }
        val bodyLen = readU32Le(packetBytes, 0)
        require(bodyLen >= BINARY_HEADER_SIZE) {
            "Invalid IPC body_len=$bodyLen (minimum $BINARY_HEADER_SIZE)"
        }
        require(packetBytes.size == IPC_LENGTH_PREFIX_SIZE + bodyLen) {
            "IPC packet size mismatch: expected ${IPC_LENGTH_PREFIX_SIZE + bodyLen}, got ${packetBytes.size}"
        }
        return decodeBinaryFrame(packetBytes, offset = IPC_LENGTH_PREFIX_SIZE, length = bodyLen)
    }

    internal fun writeBinaryHeader(dst: ByteArray, offset: Int, type: Byte, timestampMs: Long) {
        dst[offset] = type
        writeU64Le(dst, offset + 1, timestampMs)
    }

    fun writeU32Le(dst: ByteArray, offset: Int, value: Int) {
        dst[offset] = (value and 0xFF).toByte()
        dst[offset + 1] = ((value ushr 8) and 0xFF).toByte()
        dst[offset + 2] = ((value ushr 16) and 0xFF).toByte()
        dst[offset + 3] = ((value ushr 24) and 0xFF).toByte()
    }

    fun readU32Le(src: ByteArray, offset: Int): Int {
        return (src[offset].toInt() and 0xFF) or
            ((src[offset + 1].toInt() and 0xFF) shl 8) or
            ((src[offset + 2].toInt() and 0xFF) shl 16) or
            ((src[offset + 3].toInt() and 0xFF) shl 24)
    }

    fun writeU64Le(dst: ByteArray, offset: Int, value: Long) {
        dst[offset] = (value and 0xFFL).toByte()
        dst[offset + 1] = ((value ushr 8) and 0xFFL).toByte()
        dst[offset + 2] = ((value ushr 16) and 0xFFL).toByte()
        dst[offset + 3] = ((value ushr 24) and 0xFFL).toByte()
        dst[offset + 4] = ((value ushr 32) and 0xFFL).toByte()
        dst[offset + 5] = ((value ushr 40) and 0xFFL).toByte()
        dst[offset + 6] = ((value ushr 48) and 0xFFL).toByte()
        dst[offset + 7] = ((value ushr 56) and 0xFFL).toByte()
    }

    fun readU64Le(src: ByteArray, offset: Int): Long {
        return (src[offset].toLong() and 0xFFL) or
            ((src[offset + 1].toLong() and 0xFFL) shl 8) or
            ((src[offset + 2].toLong() and 0xFFL) shl 16) or
            ((src[offset + 3].toLong() and 0xFFL) shl 24) or
            ((src[offset + 4].toLong() and 0xFFL) shl 32) or
            ((src[offset + 5].toLong() and 0xFFL) shl 40) or
            ((src[offset + 6].toLong() and 0xFFL) shl 48) or
            ((src[offset + 7].toLong() and 0xFFL) shl 56)
    }

    // -------------------------------------------------------------------------
    // Section 3: JSON Control Messages
    // -------------------------------------------------------------------------

    fun encodeControl(message: ControlMessage): String {
        return json.encodeToString(ControlMessage.serializer(), message)
    }

    fun decodeControl(rawJson: String): ControlMessage {
        val obj = try {
            json.parseToJsonElement(rawJson).jsonObject
        } catch (e: Exception) {
            throw IllegalArgumentException("Malformed JSON control message: ${e.message}", e)
        }
        val type = obj["type"]?.jsonPrimitive?.contentOrNull
            ?: throw IllegalArgumentException("Missing 'type' field in control message")

        return when (type) {
            "hello" -> json.decodeFromJsonElement(ControlMessage.Hello.serializer(), obj)
            "auth_ok" -> json.decodeFromJsonElement(ControlMessage.AuthOk.serializer(), obj)
            "auth_err" -> json.decodeFromJsonElement(ControlMessage.AuthErr.serializer(), obj)
            "ping" -> json.decodeFromJsonElement(ControlMessage.Ping.serializer(), obj)
            "pong" -> json.decodeFromJsonElement(ControlMessage.Pong.serializer(), obj)
            "config" -> json.decodeFromJsonElement(ControlMessage.Config.serializer(), obj)
            "shutter" -> json.decodeFromJsonElement(ControlMessage.Shutter.serializer(), obj)
            "client_status" -> json.decodeFromJsonElement(ControlMessage.ClientStatus.serializer(), obj)
            "caption" -> json.decodeFromJsonElement(ControlMessage.Caption.serializer(), obj)
            else -> ControlMessage.Unknown(rawType = type, rawJson = rawJson)
        }
    }

    // -------------------------------------------------------------------------
    // Section 2: QR Code URI Parser
    // -------------------------------------------------------------------------

    /**
     * Parses either MirrorBridge QR format:
     * 1. `mirrorbridge://connect?host=<lan_ip>&port=<port>&pin=<6_digit_pin>&web=http://<lan_ip>:<port>/?pin=<6_digit_pin>`
     * 2. `http://<lan_ip>:<port>/?pin=<6_digit_pin>` (also `https://`, `ws://`, `wss://`)
     */
    fun parseQrUri(rawInput: String): ParsedQrEndpoint? {
        val trimmed = rawInput.trim()
        if (trimmed.isEmpty()) return null

        val uri = try {
            URI(trimmed)
        } catch (_: Exception) {
            return null
        }

        val scheme = uri.scheme?.lowercase() ?: return null
        val params = parseQueryParams(uri.rawQuery)

        return when (scheme) {
            "mirrorbridge" -> {
                val hostParam = params["host"]?.trim().orEmpty()
                val portParam = params["port"]?.trim()?.toIntOrNull()
                val pinParam = params["pin"]?.trim().orEmpty()
                val webParam = params["web"]?.trim()?.takeIf { it.isNotEmpty() }

                if (hostParam.isNotEmpty()) {
                    val port = portParam ?: DEFAULT_PORT
                    if (port !in 1..65535) return null
                    ParsedQrEndpoint(
                        host = hostParam,
                        port = port,
                        pin = pinParam,
                        webUrl = webParam
                    )
                } else if (webParam != null) {
                    parseQrUri(webParam)?.copy(
                        pin = pinParam.ifEmpty { parseQrUri(webParam)?.pin.orEmpty() },
                        webUrl = webParam
                    )
                } else {
                    null
                }
            }

            "http", "https", "ws", "wss" -> {
                val host = uri.host?.trim().orEmpty()
                if (host.isEmpty()) return null
                val port = if (uri.port in 1..65535) uri.port else DEFAULT_PORT
                val pin = params["pin"]?.trim().orEmpty()
                val webUrl = if (scheme == "http" || scheme == "https") trimmed else null
                ParsedQrEndpoint(
                    host = host,
                    port = port,
                    pin = pin,
                    webUrl = webUrl
                )
            }

            else -> null
        }
    }

    private fun parseQueryParams(rawQuery: String?): Map<String, String> {
        if (rawQuery.isNullOrEmpty()) return emptyMap()
        val result = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isEmpty()) continue
            val eqIdx = pair.indexOf('=')
            val key = if (eqIdx >= 0) pair.substring(0, eqIdx) else pair
            val rawValue = if (eqIdx >= 0) pair.substring(eqIdx + 1) else ""
            val decodedKey = urlDecodeSafe(key)
            val decodedValue = urlDecodeSafe(rawValue)
            if (decodedKey.isNotEmpty()) {
                result[decodedKey] = decodedValue
            }
        }
        return result
    }

    private fun urlDecodeSafe(value: String): String {
        return try {
            URLDecoder.decode(value, StandardCharsets.UTF_8.name())
        } catch (_: Exception) {
            value
        }
    }
}

data class BinaryFrame(
    val type: Byte,
    val timestampMs: Long,
    val payload: ByteArray
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is BinaryFrame) return false
        return type == other.type &&
            timestampMs == other.timestampMs &&
            payload.contentEquals(other.payload)
    }

    override fun hashCode(): Int {
        var result = type.hashCode()
        result = 31 * result + timestampMs.hashCode()
        result = 31 * result + payload.contentHashCode()
        return result
    }
}

data class ParsedQrEndpoint(
    val host: String,
    val port: Int = MirrorProtocol.DEFAULT_PORT,
    val pin: String = "",
    val webUrl: String? = null
)

/**
 * Section 5 `0x10` (`IPC_HOOK_STATUS`) 1-byte bitmask sent by the rooted LSPosed module.
 */
data class HookStatus(
    val camera2Active: Boolean = false,
    val audioRecordActive: Boolean = false,
    val audioTrackActive: Boolean = false
) {
    val anyActive: Boolean
        get() = camera2Active || audioRecordActive || audioTrackActive

    fun toBitmask(): Byte {
        var mask = 0
        if (camera2Active) mask = mask or BIT_CAMERA2
        if (audioRecordActive) mask = mask or BIT_AUDIO_RECORD
        if (audioTrackActive) mask = mask or BIT_AUDIO_TRACK
        return mask.toByte()
    }

    operator fun plus(other: HookStatus): HookStatus = HookStatus(
        camera2Active = camera2Active || other.camera2Active,
        audioRecordActive = audioRecordActive || other.audioRecordActive,
        audioTrackActive = audioTrackActive || other.audioTrackActive
    )

    companion object {
        const val BIT_CAMERA2 = 0x01
        const val BIT_AUDIO_RECORD = 0x02
        const val BIT_AUDIO_TRACK = 0x04

        fun fromBitmask(mask: Byte): HookStatus {
            val bits = mask.toInt() and 0xFF
            return HookStatus(
                camera2Active = (bits and BIT_CAMERA2) != 0,
                audioRecordActive = (bits and BIT_AUDIO_RECORD) != 0,
                audioTrackActive = (bits and BIT_AUDIO_TRACK) != 0
            )
        }
    }
}

@Serializable
data class ClientCapabilities(
    @SerialName("screen_viewer") val screenViewer: Boolean = true,
    @SerialName("audio_playback_capture") val audioPlaybackCapture: Boolean = true,
    @SerialName("youtube_uid_exclusion") val youtubeUidExclusion: Boolean = true,
    @SerialName("lsposed_hooks") val lsposedHooks: Boolean = false,
    val pip: Boolean = true
)

@Serializable
data class StreamConfig(
    val fps: Int = 6,
    @SerialName("max_width") val maxWidth: Int = 1280,
    @SerialName("jpeg_quality") val jpegQuality: Int = 72,
    @SerialName("audio_sample_rate") val audioSampleRate: Int = MirrorProtocol.AUDIO_SAMPLE_RATE,
    @SerialName("audio_channels") val audioChannels: Int = MirrorProtocol.AUDIO_CHANNELS,
    @SerialName("shutter_active") val shutterActive: Boolean = false,
    @SerialName("mic_to_phone_enabled") val micToPhoneEnabled: Boolean = true,
    @SerialName("phone_to_pc_enabled") val phoneToPcEnabled: Boolean = true
)

@Serializable
sealed interface ControlMessage {

    @Serializable
    @SerialName("hello")
    data class Hello(
        val pin: String,
        @SerialName("device_name") val deviceName: String,
        val platform: String = "android",
        val capabilities: ClientCapabilities = ClientCapabilities()
    ) : ControlMessage

    @Serializable
    @SerialName("auth_ok")
    data class AuthOk(
        @SerialName("session_id") val sessionId: String,
        @SerialName("host_name") val hostName: String,
        @SerialName("host_os") val hostOs: String,
        val config: StreamConfig = StreamConfig()
    ) : ControlMessage

    @Serializable
    @SerialName("auth_err")
    data class AuthErr(
        val reason: String
    ) : ControlMessage

    @Serializable
    @SerialName("ping")
    data class Ping(
        @SerialName("ts_ms") val tsMs: Long
    ) : ControlMessage

    @Serializable
    @SerialName("pong")
    data class Pong(
        @SerialName("ts_ms") val tsMs: Long
    ) : ControlMessage

    @Serializable
    @SerialName("config")
    data class Config(
        val fps: Int = 6,
        @SerialName("max_width") val maxWidth: Int = 1280,
        @SerialName("jpeg_quality") val jpegQuality: Int = 72,
        @SerialName("audio_sample_rate") val audioSampleRate: Int = MirrorProtocol.AUDIO_SAMPLE_RATE,
        @SerialName("audio_channels") val audioChannels: Int = MirrorProtocol.AUDIO_CHANNELS,
        @SerialName("shutter_active") val shutterActive: Boolean = false,
        @SerialName("mic_to_phone_enabled") val micToPhoneEnabled: Boolean = true,
        @SerialName("phone_to_pc_enabled") val phoneToPcEnabled: Boolean = true
    ) : ControlMessage {
        fun toStreamConfig(): StreamConfig = StreamConfig(
            fps = fps,
            maxWidth = maxWidth,
            jpegQuality = jpegQuality,
            audioSampleRate = audioSampleRate,
            audioChannels = audioChannels,
            shutterActive = shutterActive,
            micToPhoneEnabled = micToPhoneEnabled,
            phoneToPcEnabled = phoneToPcEnabled
        )
    }

    @Serializable
    @SerialName("shutter")
    data class Shutter(
        val active: Boolean
    ) : ControlMessage

    @Serializable
    @SerialName("client_status")
    data class ClientStatus(
        @SerialName("audio_capture_active") val audioCaptureActive: Boolean = false,
        @SerialName("youtube_excluded") val youtubeExcluded: Boolean = true,
        @SerialName("lsposed_connected") val lsposedConnected: Boolean = false,
        @SerialName("pip_active") val pipActive: Boolean = false,
        @SerialName("target_app") val targetApp: String = "gemini"
    ) : ControlMessage

    @Serializable
    @SerialName("caption")
    data class Caption(
        val speaker: String = "ai",
        val text: String,
        @SerialName("is_final") val isFinal: Boolean = true
    ) : ControlMessage

    @Serializable
    @SerialName("unknown")
    data class Unknown(
        val rawType: String,
        val rawJson: String
    ) : ControlMessage
}
