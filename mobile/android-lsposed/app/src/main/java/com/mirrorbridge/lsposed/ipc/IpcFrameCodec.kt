package com.mirrorbridge.lsposed.ipc

import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

/**
 * Protocol constants & binary codec for MirrorBridge Android Local IPC
 * (`127.0.0.1:7879`) as specified in `shared/PROTOCOL.md` Sections 4 & 5.
 *
 * Frame layout:
 * ```
 * Offset  Size    Field          Description
 * 0       4 bytes body_len       Length of (msg_type + timestamp_ms + payload) in bytes (u32 LE)
 * 4       1 byte  msg_type       0x01 VIDEO_JPEG, 0x02 AUDIO_PC_MIC, 0x03 AUDIO_PHONE_AI, 0x10 IPC_HOOK_STATUS
 * 5       8 bytes timestamp_ms   Sender Unix epoch timestamp in ms (u64 LE)
 * 13      M bytes payload        M = body_len - 9
 * ```
 */
object IpcProtocol {
    const val DEFAULT_HOST = "127.0.0.1"
    const val DEFAULT_PORT = 7879

    const val LENGTH_PREFIX_SIZE = 4
    const val HEADER_SIZE = 9 // 1-byte msg_type + 8-byte timestamp_ms
    const val MAX_BODY_LEN = 8 * 1024 * 1024 // 8 MiB safety cap

    const val MSG_VIDEO_JPEG: Byte = 0x01
    const val MSG_AUDIO_PC_MIC: Byte = 0x02
    const val MSG_AUDIO_PHONE_AI: Byte = 0x03
    const val MSG_IPC_HOOK_STATUS: Byte = 0x10

    const val HOOK_BIT_CAMERA: Int = 0x01
    const val HOOK_BIT_MIC: Int = 0x02
    const val HOOK_BIT_SPEAKER: Int = 0x04
}

data class IpcFrame(
    val msgType: Byte,
    val timestampMs: Long,
    val payload: ByteArray
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is IpcFrame) return false
        return msgType == other.msgType &&
            timestampMs == other.timestampMs &&
            payload.contentEquals(other.payload)
    }

    override fun hashCode(): Int {
        var result = msgType.toInt()
        result = 31 * result + timestampMs.hashCode()
        result = 31 * result + payload.contentHashCode()
        return result
    }
}

object IpcFrameCodec {

    /**
     * Encodes a single length-prefixed IPC frame into a byte array.
     */
    fun encode(
        msgType: Byte,
        timestampMs: Long,
        payload: ByteArray,
        offset: Int = 0,
        length: Int = payload.size - offset
    ): ByteArray {
        require(offset >= 0 && length >= 0 && offset + length <= payload.size) {
            "Invalid payload slice: offset=$offset, length=$length, size=${payload.size}"
        }
        val bodyLen = IpcProtocol.HEADER_SIZE + length
        require(bodyLen <= IpcProtocol.MAX_BODY_LEN) {
            "IPC frame body too large: $bodyLen > ${IpcProtocol.MAX_BODY_LEN}"
        }

        val frame = ByteArray(IpcProtocol.LENGTH_PREFIX_SIZE + bodyLen)
        // u32 LE body_len
        frame[0] = (bodyLen and 0xFF).toByte()
        frame[1] = ((bodyLen ushr 8) and 0xFF).toByte()
        frame[2] = ((bodyLen ushr 16) and 0xFF).toByte()
        frame[3] = ((bodyLen ushr 24) and 0xFF).toByte()

        // u8 msg_type
        frame[4] = msgType

        // u64 LE timestamp_ms
        for (i in 0 until 8) {
            frame[5 + i] = ((timestampMs ushr (i * 8)) and 0xFFL).toByte()
        }

        // payload
        if (length > 0) {
            System.arraycopy(payload, offset, frame, 13, length)
        }
        return frame
    }

    /**
     * Encodes an `IPC_HOOK_STATUS` (`0x10`) frame with a 1-byte active-hook bitmask payload.
     */
    fun encodeHookStatus(bitmask: Int, timestampMs: Long = System.currentTimeMillis()): ByteArray {
        return encode(
            msgType = IpcProtocol.MSG_IPC_HOOK_STATUS,
            timestampMs = timestampMs,
            payload = byteArrayOf((bitmask and 0xFF).toByte())
        )
    }

    /**
     * Writes an encoded IPC frame directly to [output] and flushes.
     */
    @Throws(IOException::class)
    fun writeFrame(
        output: OutputStream,
        msgType: Byte,
        timestampMs: Long,
        payload: ByteArray,
        offset: Int = 0,
        length: Int = payload.size - offset
    ) {
        val bytes = encode(msgType, timestampMs, payload, offset, length)
        output.write(bytes)
        output.flush()
    }

    /**
     * Reads one length-prefixed IPC frame from [input].
     *
     * Returns `null` on clean EOF before the first byte of the length prefix.
     * Throws [EOFException] if the stream terminates mid-frame.
     * Throws [IOException] if `body_len` is out of valid bounds `[9, MAX_BODY_LEN]`.
     */
    @Throws(IOException::class)
    fun readFrame(input: InputStream): IpcFrame? {
        val firstByte = input.read()
        if (firstByte == -1) return null

        val lenBuf = ByteArray(IpcProtocol.LENGTH_PREFIX_SIZE)
        lenBuf[0] = firstByte.toByte()
        readFully(input, lenBuf, 1, 3)

        val bodyLen: Long =
            (lenBuf[0].toLong() and 0xFFL) or
                ((lenBuf[1].toLong() and 0xFFL) shl 8) or
                ((lenBuf[2].toLong() and 0xFFL) shl 16) or
                ((lenBuf[3].toLong() and 0xFFL) shl 24)

        if (bodyLen < IpcProtocol.HEADER_SIZE.toLong() || bodyLen > IpcProtocol.MAX_BODY_LEN.toLong()) {
            throw IOException("Invalid IPC frame body_len=$bodyLen")
        }

        val headerBuf = ByteArray(IpcProtocol.HEADER_SIZE)
        readFully(input, headerBuf, 0, IpcProtocol.HEADER_SIZE)

        val msgType = headerBuf[0]
        var timestampMs = 0L
        for (i in 0 until 8) {
            timestampMs = timestampMs or ((headerBuf[1 + i].toLong() and 0xFFL) shl (i * 8))
        }

        val payloadLen = (bodyLen - IpcProtocol.HEADER_SIZE).toInt()
        val payload = ByteArray(payloadLen)
        if (payloadLen > 0) {
            readFully(input, payload, 0, payloadLen)
        }

        return IpcFrame(msgType = msgType, timestampMs = timestampMs, payload = payload)
    }

    @Throws(IOException::class)
    private fun readFully(input: InputStream, dst: ByteArray, offset: Int, length: Int) {
        var readTotal = 0
        while (readTotal < length) {
            val n = input.read(dst, offset + readTotal, length - readTotal)
            if (n < 0) {
                throw EOFException("Unexpected EOF while reading IPC frame ($readTotal/$length bytes)")
            }
            readTotal += n
        }
    }
}
