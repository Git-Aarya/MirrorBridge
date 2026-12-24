package com.mirrorbridge.lsposed.hooks

import android.media.AudioFormat
import android.media.AudioTrack
import com.mirrorbridge.lsposed.audio.MonoStreamResampler
import com.mirrorbridge.lsposed.audio.PcmResampler
import com.mirrorbridge.lsposed.ipc.IpcBridgeClient
import de.robv.android.xposed.XC_MethodHook
import de.robv.android.xposed.XposedBridge
import java.nio.ByteBuffer
import java.util.WeakHashMap
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Hooks `android.media.AudioTrack.write` (all `byte[]`, `short[]`, `float[]`, and `ByteBuffer`
 * overloads, including `writeMode` and timestamp variants).
 *
 * Only intercepts when MirrorBridge IPC is connected:
 * 1. Replaces the outgoing local playback buffer with silence (when [silentLocalPlayback] is enabled)
 *    so the AI's voice does NOT play aloud over the phone speaker while preserving exact 1.0x
 *    real-time AudioFlinger pacing and without mutating the caller's original buffer.
 * 2. After `AudioTrack.write` returns the exact number of elements accepted (handling both
 *    `WRITE_BLOCKING` and partial `WRITE_NON_BLOCKING` writes cleanly), downmixes & resamples
 *    the accepted audio to 16,000 Hz mono PCM16 and streams it as `0x03` (`AUDIO_PHONE_AI`)
 *    back to the MirrorBridge Android App -> PC headset.
 */
object AudioTrackHook {

    private const val EXTRA_PENDING_WRITE = "mb_pending_audio_track_write"

    @Volatile
    var silentLocalPlayback: Boolean = true

    private val installed = AtomicBoolean(false)

    // Prevents double-interception when write(arr, off, len) delegates internally to write(arr, off, len, mode)
    private val callDepth = ThreadLocal<Int>()

    private val resamplerLock = Any()
    private val resamplers = WeakHashMap<AudioTrack, MonoStreamResampler>()

    // Per-thread reusable zero buffers for local silencing without constant allocations
    private val zeroBytesTl = ThreadLocal<ByteArray>()
    private val zeroShortsTl = ThreadLocal<ShortArray>()
    private val zeroFloatsTl = ThreadLocal<FloatArray>()
    private val zeroDirectBufTl = ThreadLocal<ByteBuffer>()
    private val zeroHeapBufTl = ThreadLocal<ByteBuffer>()

    private class PendingWrite(
        val track: AudioTrack,
        val sampleRate: Int,
        val channelCount: Int,
        val audioFormat: Int,
        val origBuffer: Any,
        val origOffset: Int,
        val swappedByteBuffer: Boolean
    )

    fun install() {
        if (!installed.compareAndSet(false, true)) return

        try {
            XposedBridge.hookAllMethods(
                AudioTrack::class.java,
                "write",
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        val depth = callDepth.get() ?: 0
                        callDepth.set(depth + 1)
                        if (depth != 0) return

                        try {
                            handleBeforeWrite(param)
                        } catch (t: Throwable) {
                            log("AudioTrack.write beforeHook error: ${t.javaClass.simpleName}: ${t.message}")
                        }
                    }

                    override fun afterHookedMethod(param: MethodHookParam) {
                        val remaining = ((callDepth.get() ?: 1) - 1).coerceAtLeast(0)
                        callDepth.set(remaining)
                        if (remaining != 0) return

                        try {
                            handleAfterWrite(param)
                        } catch (t: Throwable) {
                            log("AudioTrack.write afterHook error: ${t.javaClass.simpleName}: ${t.message}")
                        }
                    }
                }
            )
            log("AudioTrack.write hooks installed")
        } catch (t: Throwable) {
            log("Failed to install AudioTrack hooks: ${t.message}")
        }
    }

    private fun handleBeforeWrite(param: XC_MethodHook.MethodHookParam) {
        if (!IpcBridgeClient.isConnected) return

        val track = param.thisObject as? AudioTrack ?: return
        val sampleRate = track.sampleRate
        val channelCount = track.channelCount.coerceAtLeast(1)
        val audioFormat = track.audioFormat
        if (sampleRate <= 0 || !isSupportedPcmFormat(audioFormat)) return

        val args = param.args
        if (args.size < 3) return

        when (val buf = args[0]) {
            is ByteArray -> {
                val offset = (args[1] as? Int) ?: return
                val size = (args[2] as? Int) ?: return
                if (size <= 0 || offset < 0 || offset + size > buf.size) return

                param.setObjectExtra(
                    EXTRA_PENDING_WRITE,
                    PendingWrite(track, sampleRate, channelCount, audioFormat, buf, offset, false)
                )
                if (silentLocalPlayback) {
                    args[0] = getZeroBytes(size)
                    args[1] = 0
                }
            }

            is ShortArray -> {
                val offset = (args[1] as? Int) ?: return
                val size = (args[2] as? Int) ?: return
                if (size <= 0 || offset < 0 || offset + size > buf.size) return

                param.setObjectExtra(
                    EXTRA_PENDING_WRITE,
                    PendingWrite(track, sampleRate, channelCount, audioFormat, buf, offset, false)
                )
                if (silentLocalPlayback) {
                    args[0] = getZeroShorts(size)
                    args[1] = 0
                }
            }

            is FloatArray -> {
                val offset = (args[1] as? Int) ?: return
                val size = (args[2] as? Int) ?: return
                if (size <= 0 || offset < 0 || offset + size > buf.size) return

                param.setObjectExtra(
                    EXTRA_PENDING_WRITE,
                    PendingWrite(track, sampleRate, channelCount, audioFormat, buf, offset, false)
                )
                if (silentLocalPlayback) {
                    args[0] = getZeroFloats(size)
                    args[1] = 0
                }
            }

            is ByteBuffer -> {
                val size = (args[1] as? Int) ?: return
                val origPos = buf.position()
                val available = minOf(size, buf.remaining())
                if (available <= 0) return

                val swapped = silentLocalPlayback
                param.setObjectExtra(
                    EXTRA_PENDING_WRITE,
                    PendingWrite(track, sampleRate, channelCount, audioFormat, buf, origPos, swapped)
                )
                if (swapped) {
                    args[0] = getZeroByteBuffer(available, buf.isDirect)
                }
            }
        }
    }

    private fun handleAfterWrite(param: XC_MethodHook.MethodHookParam) {
        val pending = param.getObjectExtra(EXTRA_PENDING_WRITE) as? PendingWrite ?: return
        param.setObjectExtra(EXTRA_PENDING_WRITE, null)

        val written = (param.result as? Int) ?: return
        if (written <= 0) return

        // Mirror native AudioTrack.write(ByteBuffer, ...) position advancement on the original buffer
        if (pending.swappedByteBuffer && pending.origBuffer is ByteBuffer) {
            val newPos = (pending.origOffset + written).coerceAtMost(pending.origBuffer.limit())
            pending.origBuffer.position(newPos)
        }

        if (!IpcBridgeClient.isConnected) return

        val pcm16Interleaved: ShortArray = when (val buf = pending.origBuffer) {
            is ByteArray -> decodeByteSliceToPcm16(
                buf,
                pending.origOffset,
                written,
                pending.audioFormat
            )

            is ShortArray -> {
                val safeCount = minOf(written, (buf.size - pending.origOffset).coerceAtLeast(0))
                if (safeCount <= 0) ShortArray(0)
                else buf.copyOfRange(pending.origOffset, pending.origOffset + safeCount)
            }

            is FloatArray -> PcmResampler.floatToPcm16(buf, pending.origOffset, written)

            is ByteBuffer -> {
                val dup = buf.duplicate()
                val safeLen = minOf(written, (dup.limit() - pending.origOffset).coerceAtLeast(0))
                if (safeLen <= 0) {
                    ShortArray(0)
                } else {
                    dup.position(pending.origOffset)
                    val copy = ByteArray(safeLen)
                    dup.get(copy, 0, safeLen)
                    decodeByteSliceToPcm16(copy, 0, safeLen, pending.audioFormat)
                }
            }

            else -> ShortArray(0)
        }

        val inputFrames = pcm16Interleaved.size / pending.channelCount
        if (inputFrames <= 0) return

        val resampler = getOrCreateResampler(pending.track, pending.sampleRate, pending.channelCount)
        val mono16k = resampler.process(pcm16Interleaved, inputFrames)
        if (mono16k.isEmpty()) return

        val pcmBytes = PcmResampler.shortsToBytesLe(mono16k)
        IpcBridgeClient.sendPhoneAiAudio(pcmBytes)
        IpcBridgeClient.notifySpeakerHookActive()
    }

    private fun decodeByteSliceToPcm16(
        bytes: ByteArray,
        offset: Int,
        length: Int,
        audioFormat: Int
    ): ShortArray {
        return when (audioFormat) {
            AudioFormat.ENCODING_PCM_16BIT -> PcmResampler.bytesToShortsLe(bytes, offset, length)
            AudioFormat.ENCODING_PCM_FLOAT -> PcmResampler.floatBytesLeToPcm16(bytes, offset, length)
            AudioFormat.ENCODING_PCM_8BIT -> PcmResampler.pcm8ToPcm16(bytes, offset, length)
            else -> ShortArray(0)
        }
    }

    private fun isSupportedPcmFormat(audioFormat: Int): Boolean {
        return audioFormat == AudioFormat.ENCODING_PCM_16BIT ||
            audioFormat == AudioFormat.ENCODING_PCM_FLOAT ||
            audioFormat == AudioFormat.ENCODING_PCM_8BIT
    }

    private fun getOrCreateResampler(
        track: AudioTrack,
        srcSampleRate: Int,
        srcChannels: Int
    ): MonoStreamResampler {
        synchronized(resamplerLock) {
            val existing = resamplers[track]
            if (existing != null &&
                existing.srcSampleRate == srcSampleRate &&
                existing.srcChannels == srcChannels
            ) {
                return existing
            }
            val created = MonoStreamResampler(
                srcSampleRate = srcSampleRate,
                srcChannels = srcChannels,
                dstSampleRate = PcmResampler.BRIDGE_SAMPLE_RATE
            )
            resamplers[track] = created
            return created
        }
    }

    private fun getZeroBytes(minSize: Int): ByteArray {
        val current = zeroBytesTl.get()
        if (current != null && current.size >= minSize) return current
        val allocated = ByteArray(maxOf(minSize, 8192))
        zeroBytesTl.set(allocated)
        return allocated
    }

    private fun getZeroShorts(minSize: Int): ShortArray {
        val current = zeroShortsTl.get()
        if (current != null && current.size >= minSize) return current
        val allocated = ShortArray(maxOf(minSize, 4096))
        zeroShortsTl.set(allocated)
        return allocated
    }

    private fun getZeroFloats(minSize: Int): FloatArray {
        val current = zeroFloatsTl.get()
        if (current != null && current.size >= minSize) return current
        val allocated = FloatArray(maxOf(minSize, 4096))
        zeroFloatsTl.set(allocated)
        return allocated
    }

    private fun getZeroByteBuffer(size: Int, direct: Boolean): ByteBuffer {
        val tl = if (direct) zeroDirectBufTl else zeroHeapBufTl
        var buf = tl.get()
        if (buf == null || buf.capacity() < size) {
            val cap = maxOf(size, 8192)
            buf = if (direct) ByteBuffer.allocateDirect(cap) else ByteBuffer.allocate(cap)
            tl.set(buf)
        }
        buf.clear()
        buf.limit(size)
        return buf
    }

    private fun log(msg: String) {
        try {
            XposedBridge.log("[MirrorBridge][AudioTrack] $msg")
        } catch (_: Throwable) {
        }
    }
}
