package com.mirrorbridge.lsposed.audio

import kotlin.math.roundToInt

/**
 * Pure-Kotlin PCM audio format converter and linear resampler.
 *
 * MirrorBridge transports bidirectional voice audio at 16,000 Hz, mono (1 channel),
 * signed 16-bit little-endian PCM (see shared/PROTOCOL.md Section 4 & 5).
 * Target Android apps (Gemini Live, ChatGPT, etc.) may open AudioRecord / AudioTrack
 * at arbitrary sample rates (16 / 24 / 44.1 / 48 kHz) and channel layouts (mono / stereo).
 */
object PcmResampler {

    const val BRIDGE_SAMPLE_RATE = 16_000
    const val BRIDGE_CHANNELS = 1

    /**
     * Computes the expected number of output frames when converting [inputFrames]
     * from [srcSampleRate] to [dstSampleRate].
     */
    fun computeOutputFrames(inputFrames: Int, srcSampleRate: Int, dstSampleRate: Int): Int {
        if (inputFrames <= 0 || srcSampleRate <= 0 || dstSampleRate <= 0) return 0
        if (srcSampleRate == dstSampleRate) return inputFrames
        return ((inputFrames.toLong() * dstSampleRate.toLong()) / srcSampleRate.toLong())
            .toInt()
            .coerceAtLeast(1)
    }

    /**
     * Downmixes interleaved multi-channel PCM16 to mono by averaging channels per frame.
     */
    fun downmixToMono(
        input: ShortArray,
        inputFrames: Int,
        channels: Int,
        inputOffsetShorts: Int = 0
    ): ShortArray {
        if (inputFrames <= 0 || channels <= 0) return ShortArray(0)
        val availableFrames = ((input.size - inputOffsetShorts) / channels).coerceAtLeast(0)
        val frames = minOf(inputFrames, availableFrames)
        if (frames <= 0) return ShortArray(0)

        if (channels == 1) {
            return input.copyOfRange(inputOffsetShorts, inputOffsetShorts + frames)
        }

        val mono = ShortArray(frames)
        if (channels == 2) {
            var srcIdx = inputOffsetShorts
            for (i in 0 until frames) {
                val avg = (input[srcIdx].toInt() + input[srcIdx + 1].toInt()) / 2
                mono[i] = avg.toShort()
                srcIdx += 2
            }
        } else {
            var srcIdx = inputOffsetShorts
            for (i in 0 until frames) {
                var sum = 0
                for (c in 0 until channels) {
                    sum += input[srcIdx + c].toInt()
                }
                mono[i] = (sum / channels).toShort()
                srcIdx += channels
            }
        }
        return mono
    }

    /**
     * Expands mono PCM16 samples to [dstChannels] interleaved channels by duplication.
     */
    fun expandMonoToChannels(
        mono: ShortArray,
        monoFrames: Int = mono.size,
        dstChannels: Int
    ): ShortArray {
        if (monoFrames <= 0 || dstChannels <= 0) return ShortArray(0)
        val frames = minOf(monoFrames, mono.size)
        if (dstChannels == 1) {
            return if (frames == mono.size) mono.copyOf() else mono.copyOf(frames)
        }
        val out = ShortArray(frames * dstChannels)
        var dstIdx = 0
        for (i in 0 until frames) {
            val s = mono[i]
            for (c in 0 until dstChannels) {
                out[dstIdx++] = s
            }
        }
        return out
    }

    /**
     * Linearly resamples mono PCM16 audio from [srcSampleRate] to [dstSampleRate].
     */
    fun resampleMono(
        input: ShortArray,
        inputLength: Int = input.size,
        srcSampleRate: Int,
        dstSampleRate: Int,
        outputLength: Int = computeOutputFrames(inputLength, srcSampleRate, dstSampleRate)
    ): ShortArray {
        val safeInLen = minOf(inputLength, input.size)
        if (safeInLen <= 0 || outputLength <= 0 || srcSampleRate <= 0 || dstSampleRate <= 0) {
            return ShortArray(0)
        }
        if (srcSampleRate == dstSampleRate && safeInLen == outputLength) {
            return input.copyOf(outputLength)
        }
        if (safeInLen == 1) {
            return ShortArray(outputLength) { input[0] }
        }

        val output = ShortArray(outputLength)
        val step = srcSampleRate.toDouble() / dstSampleRate.toDouble()
        val lastIdx = safeInLen - 1

        for (i in 0 until outputLength) {
            val pos = i * step
            val idx0 = pos.toInt().coerceIn(0, lastIdx)
            val idx1 = (idx0 + 1).coerceAtMost(lastIdx)
            val frac = (pos - idx0).coerceIn(0.0, 1.0)
            val s0 = input[idx0].toInt()
            val s1 = input[idx1].toInt()
            val sample = (s0 + (s1 - s0) * frac)
                .roundToInt()
                .coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt())
            output[i] = sample.toShort()
        }
        return output
    }

    /**
     * Converts interleaved PCM16 audio between arbitrary sample rates and channel counts.
     */
    fun convertPcm16(
        input: ShortArray,
        inputFrames: Int,
        srcSampleRate: Int,
        srcChannels: Int,
        dstSampleRate: Int,
        dstChannels: Int,
        dstFrames: Int = computeOutputFrames(inputFrames, srcSampleRate, dstSampleRate)
    ): ShortArray {
        if (inputFrames <= 0 || dstFrames <= 0 ||
            srcSampleRate <= 0 || dstSampleRate <= 0 ||
            srcChannels <= 0 || dstChannels <= 0
        ) {
            return ShortArray(0)
        }
        val availableFrames = (input.size / srcChannels).coerceAtLeast(0)
        val safeFrames = minOf(inputFrames, availableFrames)
        if (safeFrames <= 0) return ShortArray(0)

        if (srcSampleRate == dstSampleRate && srcChannels == dstChannels && safeFrames == dstFrames) {
            return input.copyOf(safeFrames * srcChannels)
        }

        val monoSrc = if (srcChannels == 1) {
            if (safeFrames == input.size) input else input.copyOf(safeFrames)
        } else {
            downmixToMono(input, safeFrames, srcChannels)
        }

        val monoDst = if (srcSampleRate == dstSampleRate && monoSrc.size == dstFrames) {
            monoSrc
        } else {
            resampleMono(monoSrc, monoSrc.size, srcSampleRate, dstSampleRate, dstFrames)
        }

        return if (dstChannels == 1) {
            monoDst
        } else {
            expandMonoToChannels(monoDst, monoDst.size, dstChannels)
        }
    }

    /**
     * Decodes signed 16-bit little-endian PCM bytes into a [ShortArray].
     */
    fun bytesToShortsLe(
        bytes: ByteArray,
        offset: Int = 0,
        byteLength: Int = bytes.size - offset
    ): ShortArray {
        val safeLen = minOf(byteLength, (bytes.size - offset).coerceAtLeast(0))
        val shortCount = safeLen / 2
        if (shortCount <= 0) return ShortArray(0)
        val out = ShortArray(shortCount)
        var bIdx = offset
        for (i in 0 until shortCount) {
            val lo = bytes[bIdx].toInt() and 0xFF
            val hi = bytes[bIdx + 1].toInt() shl 8
            out[i] = (hi or lo).toShort()
            bIdx += 2
        }
        return out
    }

    /**
     * Encodes a [ShortArray] into signed 16-bit little-endian PCM bytes inside [dst].
     * Returns the number of bytes written.
     */
    fun shortsToBytesLe(
        shorts: ShortArray,
        offset: Int = 0,
        shortLength: Int = shorts.size - offset,
        dst: ByteArray,
        dstOffset: Int = 0
    ): Int {
        val maxFromSrc = minOf(shortLength, (shorts.size - offset).coerceAtLeast(0))
        val maxToDst = ((dst.size - dstOffset).coerceAtLeast(0)) / 2
        val count = minOf(maxFromSrc, maxToDst)
        if (count <= 0) return 0
        var bIdx = dstOffset
        for (i in 0 until count) {
            val v = shorts[offset + i].toInt()
            dst[bIdx] = (v and 0xFF).toByte()
            dst[bIdx + 1] = ((v ushr 8) and 0xFF).toByte()
            bIdx += 2
        }
        return count * 2
    }

    /**
     * Encodes a [ShortArray] into a new signed 16-bit little-endian PCM [ByteArray].
     */
    fun shortsToBytesLe(
        shorts: ShortArray,
        offset: Int = 0,
        shortLength: Int = shorts.size - offset
    ): ByteArray {
        val count = minOf(shortLength, (shorts.size - offset).coerceAtLeast(0))
        if (count <= 0) return ByteArray(0)
        val out = ByteArray(count * 2)
        shortsToBytesLe(shorts, offset, count, out, 0)
        return out
    }

    /**
     * Converts normalized PCM float samples in [-1.0, 1.0] to signed 16-bit PCM.
     */
    fun floatToPcm16(
        floats: FloatArray,
        offset: Int = 0,
        length: Int = floats.size - offset
    ): ShortArray {
        val count = minOf(length, (floats.size - offset).coerceAtLeast(0))
        if (count <= 0) return ShortArray(0)
        val out = ShortArray(count)
        for (i in 0 until count) {
            val clamped = floats[offset + i].coerceIn(-1.0f, 1.0f)
            val scaled = if (clamped < 0f) {
                (clamped * 32768.0f).roundToInt()
            } else {
                (clamped * 32767.0f).roundToInt()
            }
            out[i] = scaled.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort()
        }
        return out
    }

    /**
     * Converts signed 16-bit PCM samples into normalized float samples in [-1.0, 1.0].
     */
    fun pcm16ToFloat(
        shorts: ShortArray,
        offset: Int = 0,
        length: Int = shorts.size - offset,
        dst: FloatArray,
        dstOffset: Int = 0
    ): Int {
        val count = minOf(
            minOf(length, (shorts.size - offset).coerceAtLeast(0)),
            (dst.size - dstOffset).coerceAtLeast(0)
        )
        if (count <= 0) return 0
        for (i in 0 until count) {
            val s = shorts[offset + i].toInt()
            dst[dstOffset + i] = if (s < 0) s / 32768.0f else s / 32767.0f
        }
        return count
    }

    /**
     * Converts unsigned 8-bit PCM bytes ([0..255], center 128) to signed 16-bit PCM.
     */
    fun pcm8ToPcm16(
        bytes: ByteArray,
        offset: Int = 0,
        length: Int = bytes.size - offset
    ): ShortArray {
        val count = minOf(length, (bytes.size - offset).coerceAtLeast(0))
        if (count <= 0) return ShortArray(0)
        val out = ShortArray(count)
        for (i in 0 until count) {
            val centered = (bytes[offset + i].toInt() and 0xFF) - 128
            out[i] = (centered shl 8).toShort()
        }
        return out
    }

    /**
     * Converts signed 16-bit PCM samples to unsigned 8-bit PCM bytes ([0..255], center 128).
     */
    fun pcm16ToPcm8(
        shorts: ShortArray,
        offset: Int = 0,
        length: Int = shorts.size - offset,
        dst: ByteArray,
        dstOffset: Int = 0
    ): Int {
        val count = minOf(
            minOf(length, (shorts.size - offset).coerceAtLeast(0)),
            (dst.size - dstOffset).coerceAtLeast(0)
        )
        if (count <= 0) return 0
        for (i in 0 until count) {
            val u8 = ((shorts[offset + i].toInt() shr 8) + 128).coerceIn(0, 255)
            dst[dstOffset + i] = u8.toByte()
        }
        return count
    }

    /**
     * Decodes little-endian IEEE-754 float32 bytes into PCM16 shorts.
     */
    fun floatBytesLeToPcm16(
        bytes: ByteArray,
        offset: Int = 0,
        byteLength: Int = bytes.size - offset
    ): ShortArray {
        val safeLen = minOf(byteLength, (bytes.size - offset).coerceAtLeast(0))
        val count = safeLen / 4
        if (count <= 0) return ShortArray(0)
        val out = ShortArray(count)
        var bIdx = offset
        for (i in 0 until count) {
            val bits = (bytes[bIdx].toInt() and 0xFF) or
                ((bytes[bIdx + 1].toInt() and 0xFF) shl 8) or
                ((bytes[bIdx + 2].toInt() and 0xFF) shl 16) or
                ((bytes[bIdx + 3].toInt() and 0xFF) shl 24)
            val f = java.lang.Float.intBitsToFloat(bits).coerceIn(-1.0f, 1.0f)
            val scaled = if (f < 0f) (f * 32768.0f).roundToInt() else (f * 32767.0f).roundToInt()
            out[i] = scaled.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort()
            bIdx += 4
        }
        return out
    }

    /**
     * Encodes PCM16 shorts as little-endian IEEE-754 float32 bytes into [dst].
     */
    fun pcm16ToFloatBytesLe(
        shorts: ShortArray,
        offset: Int = 0,
        shortLength: Int = shorts.size - offset,
        dst: ByteArray,
        dstOffset: Int = 0
    ): Int {
        val maxFromSrc = minOf(shortLength, (shorts.size - offset).coerceAtLeast(0))
        val maxToDst = ((dst.size - dstOffset).coerceAtLeast(0)) / 4
        val count = minOf(maxFromSrc, maxToDst)
        if (count <= 0) return 0
        var bIdx = dstOffset
        for (i in 0 until count) {
            val s = shorts[offset + i].toInt()
            val f = if (s < 0) s / 32768.0f else s / 32767.0f
            val bits = java.lang.Float.floatToRawIntBits(f)
            dst[bIdx] = (bits and 0xFF).toByte()
            dst[bIdx + 1] = ((bits ushr 8) and 0xFF).toByte()
            dst[bIdx + 2] = ((bits ushr 16) and 0xFF).toByte()
            dst[bIdx + 3] = ((bits ushr 24) and 0xFF).toByte()
            bIdx += 4
        }
        return count * 4
    }
}

/**
 * Stateful streaming resampler converting continuous interleaved PCM16 chunks
 * (arbitrary sample rate & channel count) to mono PCM16 at [dstSampleRate]
 * without fractional phase drift or chunk-boundary clicks.
 */
class MonoStreamResampler(
    val srcSampleRate: Int,
    val srcChannels: Int,
    val dstSampleRate: Int = PcmResampler.BRIDGE_SAMPLE_RATE
) {
    private val step: Double = srcSampleRate.toDouble() / dstSampleRate.toDouble()
    private var srcPos: Double = 0.0
    private var prevSample: Short = 0
    private var hasPrev: Boolean = false

    fun reset() {
        srcPos = 0.0
        prevSample = 0
        hasPrev = false
    }

    /**
     * Processes one interleaved PCM16 chunk and returns resampled mono PCM16 samples.
     */
    fun process(input: ShortArray, inputFrames: Int = input.size / srcChannels.coerceAtLeast(1)): ShortArray {
        if (inputFrames <= 0 || srcSampleRate <= 0 || dstSampleRate <= 0 || srcChannels <= 0) {
            return ShortArray(0)
        }

        val mono = if (srcChannels == 1) {
            if (inputFrames == input.size) input else input.copyOf(inputFrames)
        } else {
            PcmResampler.downmixToMono(input, inputFrames, srcChannels)
        }
        val n = mono.size
        if (n == 0) return ShortArray(0)

        if (srcSampleRate == dstSampleRate) {
            prevSample = mono[n - 1]
            hasPrev = true
            return mono
        }

        val maxOut = (((n - srcPos) / step).toInt() + 2).coerceAtLeast(1)
        val out = ShortArray(maxOut)
        var outCount = 0
        val lastIdx = n - 1

        while (srcPos <= lastIdx.toDouble()) {
            val sample: Int = if (srcPos < 0.0) {
                val s0 = if (hasPrev) prevSample.toInt() else mono[0].toInt()
                val s1 = mono[0].toInt()
                val frac = (srcPos + 1.0).coerceIn(0.0, 1.0)
                (s0 + (s1 - s0) * frac).roundToInt()
            } else {
                val idx0 = srcPos.toInt().coerceIn(0, lastIdx)
                val idx1 = (idx0 + 1).coerceAtMost(lastIdx)
                val frac = (srcPos - idx0).coerceIn(0.0, 1.0)
                val s0 = mono[idx0].toInt()
                val s1 = mono[idx1].toInt()
                (s0 + (s1 - s0) * frac).roundToInt()
            }
            if (outCount < out.size) {
                out[outCount++] = sample
                    .coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt())
                    .toShort()
            }
            srcPos += step
        }

        prevSample = mono[lastIdx]
        hasPrev = true
        srcPos -= n.toDouble()

        return if (outCount == out.size) out else out.copyOf(outCount)
    }
}

/**
 * Stateful pull-based linear resampler for synthesizing exact [dstFrames] at
 * ([dstSampleRate], [dstChannels]) from a mono [srcSampleRate] source callback
 * (such as [com.mirrorbridge.lsposed.ipc.PcmRingBuffer]).
 */
class PullStreamResampler(
    val srcSampleRate: Int = PcmResampler.BRIDGE_SAMPLE_RATE,
    val dstSampleRate: Int,
    val dstChannels: Int
) {
    private val step: Double = srcSampleRate.toDouble() / dstSampleRate.toDouble()
    private var initialized: Boolean = false
    private var currSample: Short = 0
    private var nextSample: Short = 0
    private var phase: Double = 0.0
    private var scratchSrc = ShortArray(1024)
    private var bufferedStart: Int = 0
    private var bufferedEnd: Int = 0

    fun reset() {
        initialized = false
        currSample = 0
        nextSample = 0
        phase = 0.0
        bufferedStart = 0
        bufferedEnd = 0
    }

    /**
     * Synthesizes exactly [dstFrames] interleaved frames into a [ShortArray] of size
     * `dstFrames * dstChannels`, pulling mono source samples via [readMonoSource].
     * Any momentary source underrun is cleanly zero-padded, and any lookahead sample
     * fetched beyond this chunk is preserved for the next call with zero loss.
     */
    fun pullInterleaved(
        dstFrames: Int,
        readMonoSource: (dst: ShortArray, count: Int) -> Int
    ): ShortArray {
        if (dstFrames <= 0 || dstSampleRate <= 0 || srcSampleRate <= 0 || dstChannels <= 0) {
            return ShortArray(0)
        }

        if (srcSampleRate == dstSampleRate) {
            val mono = ShortArray(dstFrames)
            val got = readMonoSource(mono, dstFrames).coerceIn(0, dstFrames)
            if (got < dstFrames) {
                mono.fill(0, got, dstFrames)
            }
            return if (dstChannels == 1) {
                mono
            } else {
                PcmResampler.expandMonoToChannels(mono, dstFrames, dstChannels)
            }
        }

        // Upper bound of source advances needed during [0, dstFrames - 1]
        val neededAdvances = kotlin.math.floor(phase + (dstFrames - 1).coerceAtLeast(0) * step).toInt() + 1
        val extraInit = if (initialized) 0 else 2
        val maxRequired = (neededAdvances + extraInit).coerceAtLeast(0)

        // Compact any leftover lookahead samples from the previous call
        val leftover = bufferedEnd - bufferedStart
        if (leftover > 0 && bufferedStart > 0) {
            System.arraycopy(scratchSrc, bufferedStart, scratchSrc, 0, leftover)
        }
        bufferedStart = 0
        bufferedEnd = leftover

        val toFetch = (maxRequired - leftover).coerceAtLeast(0)
        if (toFetch > 0) {
            if (scratchSrc.size < maxRequired) {
                val resized = ShortArray(maxOf(maxRequired, scratchSrc.size * 2))
                if (leftover > 0) {
                    System.arraycopy(scratchSrc, 0, resized, 0, leftover)
                }
                scratchSrc = resized
            }
            val temp = ShortArray(toFetch)
            val got = readMonoSource(temp, toFetch).coerceIn(0, toFetch)
            if (got > 0) {
                System.arraycopy(temp, 0, scratchSrc, bufferedEnd, got)
                bufferedEnd += got
            }
        }

        fun takeNextSrc(): Short {
            return if (bufferedStart < bufferedEnd) scratchSrc[bufferedStart++] else 0
        }

        if (!initialized) {
            currSample = takeNextSrc()
            nextSample = takeNextSrc()
            initialized = true
        }

        val out = ShortArray(dstFrames * dstChannels)
        var outIdx = 0

        for (i in 0 until dstFrames) {
            while (phase >= 1.0) {
                currSample = nextSample
                nextSample = takeNextSrc()
                phase -= 1.0
            }
            val s0 = currSample.toInt()
            val s1 = nextSample.toInt()
            val sample = (s0 + (s1 - s0) * phase)
                .roundToInt()
                .coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt())
                .toShort()

            if (dstChannels == 1) {
                out[outIdx++] = sample
            } else {
                for (c in 0 until dstChannels) {
                    out[outIdx++] = sample
                }
            }
            phase += step
        }

        return out
    }
}
