package com.mirrorbridge.lsposed.hooks

import android.media.AudioFormat
import android.media.AudioRecord
import com.mirrorbridge.lsposed.audio.PcmResampler
import com.mirrorbridge.lsposed.audio.PullStreamResampler
import com.mirrorbridge.lsposed.ipc.IpcBridgeClient
import de.robv.android.xposed.XC_MethodHook
import de.robv.android.xposed.XposedBridge
import java.nio.ByteBuffer
import java.util.WeakHashMap
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Hooks `android.media.AudioRecord.read` (all `byte[]`, `short[]`, `float[]`, and `ByteBuffer`
 * overloads, including API 23+ `readMode` variants).
 *
 * When [IpcBridgeClient] is connected and live PC headset microphone PCM (`0x02`) is flowing,
 * replaces the audio buffer returned to the target AI app with resampled PC headset microphone
 * PCM converted cleanly from 16,000 Hz mono PCM16 to the `AudioRecord`'s configured sample rate,
 * channel count, and encoding.
 *
 * Falls back transparently to the real phone microphone when MirrorBridge IPC is disconnected
 * or PC mic streaming is disabled.
 */
object AudioRecordHook {

    private val installed = AtomicBoolean(false)

    // Prevents double-injection when 3-arg read(...) internally delegates to 4-arg read(..., readMode)
    private val callDepth = ThreadLocal<Int>()

    private val resamplerLock = Any()
    private val resamplers = WeakHashMap<AudioRecord, PullStreamResampler>()

    fun install() {
        if (!installed.compareAndSet(false, true)) return

        try {
            XposedBridge.hookAllMethods(
                AudioRecord::class.java,
                "read",
                object : XC_MethodHook() {
                    override fun beforeHookedMethod(param: MethodHookParam) {
                        val depth = callDepth.get() ?: 0
                        callDepth.set(depth + 1)
                    }

                    override fun afterHookedMethod(param: MethodHookParam) {
                        val remaining = ((callDepth.get() ?: 1) - 1).coerceAtLeast(0)
                        callDepth.set(remaining)
                        if (remaining != 0) return

                        try {
                            handleReadCompleted(param)
                        } catch (t: Throwable) {
                            log("AudioRecord.read hook error: ${t.javaClass.simpleName}: ${t.message}")
                        }
                    }
                }
            )
            log("AudioRecord.read hooks installed")
        } catch (t: Throwable) {
            log("Failed to install AudioRecord hooks: ${t.message}")
        }
    }

    private fun handleReadCompleted(param: XC_MethodHook.MethodHookParam) {
        if (!IpcBridgeClient.shouldInjectPcMic()) return

        val readCount = (param.result as? Int) ?: return
        if (readCount <= 0) return

        val record = param.thisObject as? AudioRecord ?: return
        val sampleRate = record.sampleRate
        val channelCount = record.channelCount.coerceAtLeast(1)
        val audioFormat = record.audioFormat
        if (sampleRate <= 0) return

        val args = param.args
        if (args.isEmpty()) return

        val resampler = getOrCreateResampler(record, sampleRate, channelCount)

        when (val buf = args[0]) {
            is ByteArray -> {
                val offset = (args.getOrNull(1) as? Int) ?: return
                if (offset < 0 || offset + readCount > buf.size) return
                injectIntoByteArray(buf, offset, readCount, audioFormat, channelCount, resampler)
            }

            is ShortArray -> {
                val offset = (args.getOrNull(1) as? Int) ?: return
                if (offset < 0 || offset + readCount > buf.size) return
                injectIntoShortArray(buf, offset, readCount, channelCount, resampler)
            }

            is FloatArray -> {
                val offset = (args.getOrNull(1) as? Int) ?: return
                if (offset < 0 || offset + readCount > buf.size) return
                injectIntoFloatArray(buf, offset, readCount, channelCount, resampler)
            }

            is ByteBuffer -> {
                if (buf.isReadOnly) return
                injectIntoByteBuffer(buf, readCount, audioFormat, channelCount, resampler)
            }
        }
    }

    private fun getOrCreateResampler(
        record: AudioRecord,
        dstSampleRate: Int,
        dstChannels: Int
    ): PullStreamResampler {
        synchronized(resamplerLock) {
            val existing = resamplers[record]
            if (existing != null &&
                existing.dstSampleRate == dstSampleRate &&
                existing.dstChannels == dstChannels
            ) {
                return existing
            }
            val created = PullStreamResampler(
                srcSampleRate = PcmResampler.BRIDGE_SAMPLE_RATE,
                dstSampleRate = dstSampleRate,
                dstChannels = dstChannels
            )
            resamplers[record] = created
            return created
        }
    }

    private fun pullInterleavedPcm16(
        resampler: PullStreamResampler,
        frames: Int
    ): ShortArray {
        val ring = IpcBridgeClient.pcMicRingBuffer
        return resampler.pullInterleaved(frames) { dst, count ->
            ring.readShorts(dst, 0, count)
        }
    }

    private fun injectIntoByteArray(
        dst: ByteArray,
        offset: Int,
        byteCount: Int,
        audioFormat: Int,
        channelCount: Int,
        resampler: PullStreamResampler
    ) {
        when (audioFormat) {
            AudioFormat.ENCODING_PCM_16BIT -> {
                val bytesPerFrame = 2 * channelCount
                val frames = byteCount / bytesPerFrame
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.shortsToBytesLe(pcm16, 0, pcm16.size, dst, offset)
                IpcBridgeClient.notifyMicHookActive()
            }

            AudioFormat.ENCODING_PCM_FLOAT -> {
                val bytesPerFrame = 4 * channelCount
                val frames = byteCount / bytesPerFrame
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.pcm16ToFloatBytesLe(pcm16, 0, pcm16.size, dst, offset)
                IpcBridgeClient.notifyMicHookActive()
            }

            AudioFormat.ENCODING_PCM_8BIT -> {
                val frames = byteCount / channelCount
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.pcm16ToPcm8(pcm16, 0, pcm16.size, dst, offset)
                IpcBridgeClient.notifyMicHookActive()
            }
        }
    }

    private fun injectIntoShortArray(
        dst: ShortArray,
        offset: Int,
        shortCount: Int,
        channelCount: Int,
        resampler: PullStreamResampler
    ) {
        val frames = shortCount / channelCount
        if (frames <= 0) return
        val pcm16 = pullInterleavedPcm16(resampler, frames)
        val copyCount = minOf(pcm16.size, shortCount)
        System.arraycopy(pcm16, 0, dst, offset, copyCount)
        IpcBridgeClient.notifyMicHookActive()
    }

    private fun injectIntoFloatArray(
        dst: FloatArray,
        offset: Int,
        floatCount: Int,
        channelCount: Int,
        resampler: PullStreamResampler
    ) {
        val frames = floatCount / channelCount
        if (frames <= 0) return
        val pcm16 = pullInterleavedPcm16(resampler, frames)
        PcmResampler.pcm16ToFloat(pcm16, 0, pcm16.size, dst, offset)
        IpcBridgeClient.notifyMicHookActive()
    }

    private fun injectIntoByteBuffer(
        dst: ByteBuffer,
        byteCount: Int,
        audioFormat: Int,
        channelCount: Int,
        resampler: PullStreamResampler
    ) {
        val safeCount = minOf(byteCount, dst.capacity())
        if (safeCount <= 0) return

        val temp = ByteArray(safeCount)
        when (audioFormat) {
            AudioFormat.ENCODING_PCM_16BIT -> {
                val frames = safeCount / (2 * channelCount)
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.shortsToBytesLe(pcm16, 0, pcm16.size, temp, 0)
            }

            AudioFormat.ENCODING_PCM_FLOAT -> {
                val frames = safeCount / (4 * channelCount)
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.pcm16ToFloatBytesLe(pcm16, 0, pcm16.size, temp, 0)
            }

            AudioFormat.ENCODING_PCM_8BIT -> {
                val frames = safeCount / channelCount
                if (frames <= 0) return
                val pcm16 = pullInterleavedPcm16(resampler, frames)
                PcmResampler.pcm16ToPcm8(pcm16, 0, pcm16.size, temp, 0)
            }

            else -> return
        }

        // AudioRecord.read(ByteBuffer, ...) writes at index 0..readCount-1 without advancing position
        val savedPos = dst.position()
        val savedLimit = dst.limit()
        try {
            if (savedLimit < safeCount) {
                dst.limit(safeCount)
            }
            dst.position(0)
            dst.put(temp, 0, safeCount)
        } finally {
            dst.limit(savedLimit)
            dst.position(savedPos.coerceAtMost(savedLimit))
        }
        IpcBridgeClient.notifyMicHookActive()
    }

    private fun log(msg: String) {
        try {
            XposedBridge.log("[MirrorBridge][AudioRecord] $msg")
        } catch (_: Throwable) {
        }
    }
}
