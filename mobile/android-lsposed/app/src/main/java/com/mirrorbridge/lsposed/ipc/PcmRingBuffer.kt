package com.mirrorbridge.lsposed.ipc

/**
 * Thread-safe circular byte ring buffer for low-latency streaming PCM16 audio.
 *
 * On overflow, the oldest unread bytes are discarded so real-time voice latency
 * remains strictly bounded and the IPC reader thread is never blocked.
 */
class PcmRingBuffer(val capacityBytes: Int = DEFAULT_CAPACITY_BYTES) {

    init {
        require(capacityBytes >= 2 && capacityBytes % 2 == 0) {
            "capacityBytes must be an even positive integer, got $capacityBytes"
        }
    }

    private val lock = Any()
    private val buffer = ByteArray(capacityBytes)
    private var readPos = 0
    private var writePos = 0
    private var size = 0

    /**
     * Writes [length] bytes starting at [offset] from [data] into the ring buffer.
     * If writing would exceed [capacityBytes], oldest bytes are evicted first.
     * Returns the number of bytes dropped (evicted) due to overflow.
     */
    fun write(data: ByteArray, offset: Int = 0, length: Int = data.size - offset): Int {
        if (length <= 0 || offset < 0 || offset >= data.size) return 0
        val safeLen = minOf(length, data.size - offset)
        if (safeLen <= 0) return 0

        synchronized(lock) {
            if (safeLen >= capacityBytes) {
                // Keep only the newest capacityBytes bytes (2-byte aligned if possible)
                val keepLen = capacityBytes
                val srcStart = offset + (safeLen - keepLen)
                val dropped = size + (safeLen - keepLen)
                System.arraycopy(data, srcStart, buffer, 0, keepLen)
                readPos = 0
                writePos = 0
                size = keepLen
                return dropped
            }

            var dropped = 0
            val overflow = (size + safeLen) - capacityBytes
            if (overflow > 0) {
                // Keep 2-byte PCM16 sample alignment when discarding overflow if buffer is aligned
                val dropBytes = if (overflow % 2 != 0 && overflow + 1 <= size) {
                    overflow + 1
                } else {
                    overflow
                }
                readPos = (readPos + dropBytes) % capacityBytes
                size -= dropBytes
                dropped = dropBytes
            }

            val firstChunk = minOf(safeLen, capacityBytes - writePos)
            System.arraycopy(data, offset, buffer, writePos, firstChunk)
            val secondChunk = safeLen - firstChunk
            if (secondChunk > 0) {
                System.arraycopy(data, offset + firstChunk, buffer, 0, secondChunk)
            }
            writePos = (writePos + safeLen) % capacityBytes
            size += safeLen
            return dropped
        }
    }

    /**
     * Reads up to [length] bytes into [dst] starting at [offset].
     * Returns the actual number of bytes read.
     */
    fun read(dst: ByteArray, offset: Int = 0, length: Int = dst.size - offset): Int {
        if (length <= 0 || offset < 0 || offset >= dst.size) return 0
        val maxRead = minOf(length, dst.size - offset)
        if (maxRead <= 0) return 0

        synchronized(lock) {
            val toRead = minOf(maxRead, size)
            if (toRead <= 0) return 0

            val firstChunk = minOf(toRead, capacityBytes - readPos)
            System.arraycopy(buffer, readPos, dst, offset, firstChunk)
            val secondChunk = toRead - firstChunk
            if (secondChunk > 0) {
                System.arraycopy(buffer, 0, dst, offset + firstChunk, secondChunk)
            }
            readPos = (readPos + toRead) % capacityBytes
            size -= toRead
            return toRead
        }
    }

    /**
     * Reads up to [maxShorts] signed 16-bit little-endian PCM samples directly into [dst].
     * Returns the actual number of shorts read.
     */
    fun readShorts(dst: ShortArray, offset: Int = 0, maxShorts: Int = dst.size - offset): Int {
        if (maxShorts <= 0 || offset < 0 || offset >= dst.size) return 0
        val capShorts = minOf(maxShorts, dst.size - offset)
        if (capShorts <= 0) return 0

        synchronized(lock) {
            val availableShorts = size / 2
            val toReadShorts = minOf(capShorts, availableShorts)
            if (toReadShorts <= 0) return 0

            var r = readPos
            for (i in 0 until toReadShorts) {
                val lo = buffer[r].toInt() and 0xFF
                r++
                if (r == capacityBytes) r = 0
                val hi = buffer[r].toInt() shl 8
                r++
                if (r == capacityBytes) r = 0
                dst[offset + i] = (hi or lo).toShort()
            }
            readPos = r
            size -= toReadShorts * 2
            return toReadShorts
        }
    }

    fun availableBytes(): Int = synchronized(lock) { size }

    fun availableShorts(): Int = synchronized(lock) { size / 2 }

    fun clear() {
        synchronized(lock) {
            readPos = 0
            writePos = 0
            size = 0
        }
    }

    companion object {
        // 500 ms of 16 kHz mono 16-bit PCM = 16,000 bytes
        const val DEFAULT_CAPACITY_BYTES = 16_000
    }
}
