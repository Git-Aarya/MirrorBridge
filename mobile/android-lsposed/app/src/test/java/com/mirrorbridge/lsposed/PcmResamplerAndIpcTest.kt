package com.mirrorbridge.lsposed

import com.mirrorbridge.lsposed.audio.MonoStreamResampler
import com.mirrorbridge.lsposed.audio.PcmResampler
import com.mirrorbridge.lsposed.audio.PullStreamResampler
import com.mirrorbridge.lsposed.ipc.IpcFrame
import com.mirrorbridge.lsposed.ipc.IpcFrameCodec
import com.mirrorbridge.lsposed.ipc.IpcProtocol
import com.mirrorbridge.lsposed.ipc.PcmRingBuffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin

class PcmResamplerAndIpcTest {

    // -------------------------------------------------------------------------
    // 1. PCM Resampler & Channel Conversion Tests
    // -------------------------------------------------------------------------

    @Test
    fun downsample48kStereoTo16kMono_preservesExactFrameCountAndAverage() {
        val srcFrames = 960 // 20 ms at 48 kHz
        val stereo48k = ShortArray(srcFrames * 2)
        for (i in 0 until srcFrames) {
            // Left = +20000, Right = +10000 -> downmixed mono should be +15000
            stereo48k[i * 2] = 20_000
            stereo48k[i * 2 + 1] = 10_000
        }

        val mono16k = PcmResampler.convertPcm16(
            input = stereo48k,
            inputFrames = srcFrames,
            srcSampleRate = 48_000,
            srcChannels = 2,
            dstSampleRate = 16_000,
            dstChannels = 1
        )

        assertEquals(320, mono16k.size) // 20 ms at 16 kHz mono
        for (s in mono16k) {
            assertEquals(15_000.toShort(), s)
        }
    }

    @Test
    fun downsample48kStereoSineTo16kMono_matchesTargetSineWave() {
        val freqHz = 500.0
        val amplitude = 16_000.0
        val srcFrames = 4_800 // 100 ms at 48 kHz
        val stereo48k = ShortArray(srcFrames * 2)

        for (i in 0 until srcFrames) {
            val t = i.toDouble() / 48_000.0
            val v = (sin(2.0 * PI * freqHz * t) * amplitude).roundToInt().toShort()
            stereo48k[i * 2] = v
            stereo48k[i * 2 + 1] = v
        }

        val mono16k = PcmResampler.convertPcm16(
            input = stereo48k,
            inputFrames = srcFrames,
            srcSampleRate = 48_000,
            srcChannels = 2,
            dstSampleRate = 16_000,
            dstChannels = 1
        )

        assertEquals(1_600, mono16k.size) // 100 ms at 16 kHz
        var maxError = 0
        for (i in mono16k.indices) {
            val t = i.toDouble() / 16_000.0
            val expected = (sin(2.0 * PI * freqHz * t) * amplitude).roundToInt()
            val err = abs(mono16k[i].toInt() - expected)
            if (err > maxError) maxError = err
        }
        assertTrue("Expected tight sine match after 48k->16k downsample, maxError=$maxError", maxError <= 2)
    }

    @Test
    fun upsample16kMonoTo48kStereo_interpolatesLinearlyAndDuplicatesChannels() {
        val mono16k = shortArrayOf(0, 300, 600, 900)
        val stereo48k = PcmResampler.convertPcm16(
            input = mono16k,
            inputFrames = mono16k.size,
            srcSampleRate = 16_000,
            srcChannels = 1,
            dstSampleRate = 48_000,
            dstChannels = 2
        )

        // 4 frames * 3 = 12 stereo frames = 24 shorts
        assertEquals(24, stereo48k.size)

        val expectedMonoRamp = intArrayOf(0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 900, 900)
        for (frame in expectedMonoRamp.indices) {
            val left = stereo48k[frame * 2].toInt()
            val right = stereo48k[frame * 2 + 1].toInt()
            assertEquals("L/R channels must match at frame $frame", left, right)
            assertTrue(
                "Frame $frame expected ${expectedMonoRamp[frame]}, got $left",
                abs(left - expectedMonoRamp[frame]) <= 1
            )
        }
    }

    @Test
    fun streamDownsampler44100StereoTo16kMono_maintainsPhaseAcrossChunks() {
        val resampler = MonoStreamResampler(
            srcSampleRate = 44_100,
            srcChannels = 2,
            dstSampleRate = 16_000
        )

        val freqHz = 400.0
        val amp = 14_000.0
        val totalSrcFrames = 4_410 // 100 ms at 44.1 kHz
        val chunkFrames = 439 // deliberately non-divisible chunk size to exercise cross-boundary interpolation
        val emitted = ArrayList<Short>()

        var frameCursor = 0
        while (frameCursor < totalSrcFrames) {
            val n = minOf(chunkFrames, totalSrcFrames - frameCursor)
            val chunk = ShortArray(n * 2)
            for (i in 0 until n) {
                val t = (frameCursor + i).toDouble() / 44_100.0
                val sample = (sin(2.0 * PI * freqHz * t) * amp).roundToInt().toShort()
                chunk[i * 2] = sample
                chunk[i * 2 + 1] = sample
            }
            val out = resampler.process(chunk, n)
            for (s in out) emitted.add(s)
            frameCursor += n
        }

        // 100 ms at 16 kHz = 1,600 samples (+/- 1 due to tail sample waiting for next chunk)
        assertTrue("Expected ~1600 output samples, got ${emitted.size}", emitted.size in 1598..1601)

        var maxErr = 0
        for (i in emitted.indices) {
            val t = i.toDouble() / 16_000.0
            val expected = (sin(2.0 * PI * freqHz * t) * amp).roundToInt()
            val err = abs(emitted[i].toInt() - expected)
            if (err > maxErr) maxErr = err
        }
        assertTrue("Continuous streaming phase error too large: $maxErr", maxErr < 150)
    }

    @Test
    fun pullStreamResampler16kMonoTo48kStereo_continuousAcrossMultipleReads() {
        val ring = PcmRingBuffer(capacityBytes = 16_000)
        val freqHz = 440.0
        val amp = 15_000.0
        val srcSamples = ShortArray(1_600) { i ->
            val t = i.toDouble() / 16_000.0
            (sin(2.0 * PI * freqHz * t) * amp).roundToInt().toShort()
        }
        ring.write(PcmResampler.shortsToBytesLe(srcSamples))

        val puller = PullStreamResampler(
            srcSampleRate = 16_000,
            dstSampleRate = 48_000,
            dstChannels = 2
        )

        val collectedMono = ArrayList<Short>()
        // Pull 4 consecutive 20 ms chunks at 48 kHz = 4 * 960 = 3840 frames (~80 ms = 1280 source samples)
        repeat(4) {
            val interleaved = puller.pullInterleaved(960) { dst, count ->
                ring.readShorts(dst, 0, count)
            }
            assertEquals(960 * 2, interleaved.size)
            for (f in 0 until 960) {
                assertEquals(interleaved[f * 2], interleaved[f * 2 + 1])
                collectedMono.add(interleaved[f * 2])
            }
        }

        assertEquals(3_840, collectedMono.size)
        var maxErr = 0
        for (i in collectedMono.indices) {
            val t = i.toDouble() / 48_000.0
            val expected = (sin(2.0 * PI * freqHz * t) * amp).roundToInt()
            val err = abs(collectedMono[i].toInt() - expected)
            if (err > maxErr) maxErr = err
        }
        // Linear interpolation on 440 Hz @ 16 kHz has theoretical peak sag < 1.5% (~225 on 15000)
        assertTrue("Continuous pull upsampling error too high: $maxErr", maxErr < 300)
    }

    @Test
    fun pcmSampleEncodingRoundTrips_bytesFloatsAndPcm8() {
        val original = shortArrayOf(Short.MIN_VALUE, -12345, -1, 0, 1, 12345, Short.MAX_VALUE)
        val leBytes = PcmResampler.shortsToBytesLe(original)
        assertEquals(original.size * 2, leBytes.size)
        assertArrayEquals(original, PcmResampler.bytesToShortsLe(leBytes))

        val floats = FloatArray(original.size)
        PcmResampler.pcm16ToFloat(original, 0, original.size, floats, 0)
        val fromFloats = PcmResampler.floatToPcm16(floats)
        assertArrayEquals(original, fromFloats)

        val floatBytes = ByteArray(original.size * 4)
        assertEquals(floatBytes.size, PcmResampler.pcm16ToFloatBytesLe(original, 0, original.size, floatBytes, 0))
        assertArrayEquals(original, PcmResampler.floatBytesLeToPcm16(floatBytes))

        val pcm8 = ByteArray(original.size)
        assertEquals(original.size, PcmResampler.pcm16ToPcm8(original, 0, original.size, pcm8, 0))
        val fromPcm8 = PcmResampler.pcm8ToPcm16(pcm8)
        for (i in original.indices) {
            assertTrue(abs(original[i].toInt() - fromPcm8[i].toInt()) <= 256)
        }
    }

    // -------------------------------------------------------------------------
    // 2. Circular Ring Buffer Wraparound & Overflow Tests
    // -------------------------------------------------------------------------

    @Test
    fun ringBuffer_wraparoundPreservesExactByteAndShortOrder() {
        val ring = PcmRingBuffer(capacityBytes = 12)

        // Write 10 bytes: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
        assertEquals(0, ring.write(byteArrayOf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10)))
        assertEquals(10, ring.availableBytes())

        // Read 6 bytes -> readPos=6, writePos=10, size=4 (remaining: 7, 8, 9, 10)
        val firstRead = ByteArray(6)
        assertEquals(6, ring.read(firstRead))
        assertArrayEquals(byteArrayOf(1, 2, 3, 4, 5, 6), firstRead)
        assertEquals(4, ring.availableBytes())

        // Write 8 bytes -> wraps past index 12 back to index 0..5 (total size = 12)
        assertEquals(0, ring.write(byteArrayOf(11, 12, 13, 14, 15, 16, 17, 18)))
        assertEquals(12, ring.availableBytes())

        // Read all 12 bytes across wraparound boundary
        val wrappedRead = ByteArray(12)
        assertEquals(12, ring.read(wrappedRead))
        assertArrayEquals(byteArrayOf(7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18), wrappedRead)
        assertEquals(0, ring.availableBytes())
    }

    @Test
    fun ringBuffer_readShortsAcrossOddByteWrapBoundary() {
        val ring = PcmRingBuffer(capacityBytes = 8)

        // Advance readPos to 7 (odd index!) so the next 16-bit LE short straddles index 7 and index 0
        ring.write(ByteArray(7) { 0x55 })
        val discard = ByteArray(7)
        assertEquals(7, ring.read(discard))
        assertEquals(0, ring.availableBytes())

        val samples = shortArrayOf(0x1234, -0x2345, 0x7FFF, -0x8000)
        val encoded = PcmResampler.shortsToBytesLe(samples)
        assertEquals(0, ring.write(encoded))
        assertEquals(4, ring.availableShorts())

        val decoded = ShortArray(4)
        assertEquals(4, ring.readShorts(decoded))
        assertArrayEquals(samples, decoded)
        assertEquals(0, ring.availableBytes())
    }

    @Test
    fun ringBuffer_overflowDropsOldestAndPreservesNewestSamplesAligned() {
        val ring = PcmRingBuffer(capacityBytes = 8) // holds 4 PCM16 samples

        val s1 = shortArrayOf(10, 20, 30) // 6 bytes
        val s2 = shortArrayOf(40, 50, 60) // 6 bytes -> total 12 bytes, 4 bytes (10, 20) evicted
        assertEquals(0, ring.write(PcmResampler.shortsToBytesLe(s1)))
        val dropped = ring.write(PcmResampler.shortsToBytesLe(s2))
        assertEquals(4, dropped)
        assertEquals(8, ring.availableBytes())

        val out = ShortArray(4)
        assertEquals(4, ring.readShorts(out))
        assertArrayEquals(shortArrayOf(30, 40, 50, 60), out)

        // Single oversized write larger than capacity keeps newest capacityBytes
        val oversized = shortArrayOf(1, 2, 3, 4, 5, 6, 7) // 14 bytes
        val droppedOversized = ring.write(PcmResampler.shortsToBytesLe(oversized))
        assertEquals(6, droppedOversized)
        assertEquals(4, ring.readShorts(out))
        assertArrayEquals(shortArrayOf(4, 5, 6, 7), out)
    }

    @Test
    fun ringBuffer_concurrentProducerConsumerIsThreadSafe() {
        val ring = PcmRingBuffer(capacityBytes = 256)
        val done = CountDownLatch(1)
        val producer = Thread {
            val chunk = ByteArray(64)
            for (i in 0 until 500) {
                chunk.fill((i and 0x7F).toByte())
                ring.write(chunk)
            }
            done.countDown()
        }
        producer.start()

        val readBuf = ByteArray(48)
        var totalRead = 0
        while (done.count > 0 || ring.availableBytes() > 0) {
            totalRead += ring.read(readBuf)
        }
        assertTrue(done.await(5, TimeUnit.SECONDS))
        assertTrue(totalRead > 0)
    }

    // -------------------------------------------------------------------------
    // 3. Length-Prefixed IPC Framing Tests (shared/PROTOCOL.md Section 5)
    // -------------------------------------------------------------------------

    @Test
    fun ipcFrameCodec_exactWireLayoutMatchesProtocolSpec() {
        val ts = 1_735_000_000_123L // 0x0000_0193_F6B0_75FB
        val payload = byteArrayOf(0x07) // camera + mic + speaker bitmask
        val encoded = IpcFrameCodec.encode(
            msgType = IpcProtocol.MSG_IPC_HOOK_STATUS,
            timestampMs = ts,
            payload = payload
        )

        // 4 (body_len) + 1 (msg_type) + 8 (timestamp_ms) + 1 (payload) = 14 bytes
        assertEquals(14, encoded.size)

        // Offset 0..3: body_len = 1 + 8 + 1 = 10 in u32 LE -> [0x0A, 0x00, 0x00, 0x00]
        assertEquals(0x0A.toByte(), encoded[0])
        assertEquals(0x00.toByte(), encoded[1])
        assertEquals(0x00.toByte(), encoded[2])
        assertEquals(0x00.toByte(), encoded[3])

        // Offset 4: msg_type = 0x10
        assertEquals(0x10.toByte(), encoded[4])

        // Offset 5..12: timestamp_ms in u64 LE
        var decodedTs = 0L
        for (i in 0 until 8) {
            decodedTs = decodedTs or ((encoded[5 + i].toLong() and 0xFFL) shl (i * 8))
        }
        assertEquals(ts, decodedTs)

        // Offset 13: payload
        assertEquals(0x07.toByte(), encoded[13])
    }

    @Test
    fun ipcFrameCodec_multiFrameStreamRoundTripAllMessageTypes() {
        val expectedFrames = listOf(
            IpcFrame(IpcProtocol.MSG_VIDEO_JPEG, 1_735_000_001_000L, byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xD9.toByte())),
            IpcFrame(IpcProtocol.MSG_VIDEO_JPEG, 1_735_000_001_100L, ByteArray(0)), // shutter clear (empty payload)
            IpcFrame(IpcProtocol.MSG_AUDIO_PC_MIC, 1_735_000_001_120L, ByteArray(640) { (it % 127).toByte() }),
            IpcFrame(IpcProtocol.MSG_AUDIO_PHONE_AI, 1_735_000_001_140L, ByteArray(1280) { ((it * 3) % 127).toByte() }),
            IpcFrame(
                IpcProtocol.MSG_IPC_HOOK_STATUS,
                1_735_000_001_200L,
                byteArrayOf((IpcProtocol.HOOK_BIT_CAMERA or IpcProtocol.HOOK_BIT_MIC or IpcProtocol.HOOK_BIT_SPEAKER).toByte())
            )
        )

        val baos = ByteArrayOutputStream()
        for (frame in expectedFrames) {
            IpcFrameCodec.writeFrame(baos, frame.msgType, frame.timestampMs, frame.payload)
        }

        val input = ByteArrayInputStream(baos.toByteArray())
        val actualFrames = ArrayList<IpcFrame>()
        while (true) {
            val decoded = IpcFrameCodec.readFrame(input) ?: break
            actualFrames.add(decoded)
        }

        assertEquals(expectedFrames, actualFrames)
        assertNull(IpcFrameCodec.readFrame(input))
    }

    @Test
    fun ipcFrameCodec_rejectsInvalidBodyLenAndTruncatedStream() {
        // body_len = 8 (< HEADER_SIZE=9)
        val tooSmall = byteArrayOf(8, 0, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0)
        try {
            IpcFrameCodec.readFrame(ByteArrayInputStream(tooSmall))
            fail("Expected IOException for body_len < 9")
        } catch (_: IOException) {
            // expected
        }

        // body_len = 0x7FFFFFFF (> MAX_BODY_LEN)
        val tooLarge = byteArrayOf(0xFF.toByte(), 0xFF.toByte(), 0xFF.toByte(), 0x7F)
        try {
            IpcFrameCodec.readFrame(ByteArrayInputStream(tooLarge))
            fail("Expected IOException for oversized body_len")
        } catch (_: IOException) {
            // expected
        }

        // Truncated payload
        val valid = IpcFrameCodec.encode(IpcProtocol.MSG_AUDIO_PC_MIC, 1234L, ByteArray(20))
        val truncated = valid.copyOf(valid.size - 5)
        try {
            IpcFrameCodec.readFrame(ByteArrayInputStream(truncated))
            fail("Expected EOFException for truncated IPC frame")
        } catch (_: EOFException) {
            // expected
        }
    }

    @Test
    fun ipcFrameCodec_tcpLoopbackExchange() {
        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { server ->
            val receivedByServer = ArrayList<IpcFrame>()
            val serverDone = CountDownLatch(1)

            val serverThread = Thread {
                server.accept().use { conn ->
                    val input = conn.getInputStream()
                    val output = conn.getOutputStream()

                    // Read status + AI audio from client
                    receivedByServer.add(IpcFrameCodec.readFrame(input)!!)
                    receivedByServer.add(IpcFrameCodec.readFrame(input)!!)

                    // Reply with PC mic audio
                    val replyPcm = ByteArray(640) { (it and 0xFF).toByte() }
                    IpcFrameCodec.writeFrame(output, IpcProtocol.MSG_AUDIO_PC_MIC, 9_999L, replyPcm)
                }
                serverDone.countDown()
            }
            serverThread.start()

            Socket("127.0.0.1", server.localPort).use { client ->
                val out = client.getOutputStream()
                val inp = client.getInputStream()

                out.write(IpcFrameCodec.encodeHookStatus(IpcProtocol.HOOK_BIT_CAMERA or IpcProtocol.HOOK_BIT_SPEAKER, 1_000L))
                IpcFrameCodec.writeFrame(out, IpcProtocol.MSG_AUDIO_PHONE_AI, 1_020L, byteArrayOf(1, 2, 3, 4))

                val reply = IpcFrameCodec.readFrame(inp)!!
                assertEquals(IpcProtocol.MSG_AUDIO_PC_MIC, reply.msgType)
                assertEquals(9_999L, reply.timestampMs)
                assertEquals(640, reply.payload.size)
            }

            assertTrue(serverDone.await(5, TimeUnit.SECONDS))
            assertEquals(2, receivedByServer.size)
            assertEquals(IpcProtocol.MSG_IPC_HOOK_STATUS, receivedByServer[0].msgType)
            assertEquals((IpcProtocol.HOOK_BIT_CAMERA or IpcProtocol.HOOK_BIT_SPEAKER).toByte(), receivedByServer[0].payload[0])
            assertEquals(IpcProtocol.MSG_AUDIO_PHONE_AI, receivedByServer[1].msgType)
            assertArrayEquals(byteArrayOf(1, 2, 3, 4), receivedByServer[1].payload)
        }
    }

    // -------------------------------------------------------------------------
    // 4. Module Scope Filtering Tests
    // -------------------------------------------------------------------------

    @Test
    fun moduleSkipsCompanionSelfAndSystemServer() {
        assertTrue(MirrorBridgeModule.shouldSkipPackage("com.mirrorbridge.android", "com.mirrorbridge.android"))
        assertTrue(MirrorBridgeModule.shouldSkipPackage("com.mirrorbridge.lsposed", "com.mirrorbridge.lsposed"))
        assertTrue(MirrorBridgeModule.shouldSkipPackage("android", "system_server"))
        assertTrue(MirrorBridgeModule.shouldSkipPackage("com.android.systemui", "com.android.systemui"))

        assertFalse(MirrorBridgeModule.shouldSkipPackage("com.google.android.googlequicksearchbox", "com.google.android.googlequicksearchbox:interactor"))
        assertFalse(MirrorBridgeModule.shouldSkipPackage("com.google.android.apps.bard", "com.google.android.apps.bard"))
        assertFalse(MirrorBridgeModule.shouldSkipPackage("com.openai.chatgpt", "com.openai.chatgpt"))
    }
}
