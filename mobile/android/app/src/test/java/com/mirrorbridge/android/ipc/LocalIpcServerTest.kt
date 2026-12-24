package com.mirrorbridge.android.ipc

import com.mirrorbridge.android.protocol.HookStatus
import com.mirrorbridge.android.protocol.MirrorProtocol
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.DataInputStream
import java.net.Socket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

class LocalIpcServerTest {

    private var server: LocalIpcServer? = null

    @After
    fun tearDown() {
        server?.shutdown()
        server = null
    }

    @Test
    fun localIpcServer_exchangesHookStatusAiAudioAndBroadcastsMediaFrames() {
        val ipc = LocalIpcServer(bindPort = 0)
        server = ipc
        ipc.start()
        assertTrue(ipc.state.value.isRunning)
        assertTrue(ipc.boundPort > 0)

        val statusLatch = CountDownLatch(1)
        val audioLatch = CountDownLatch(1)
        val receivedAiAudio = AtomicReference<Pair<Long, ByteArray>?>(null)

        ipc.onHookStateChanged = { state ->
            if (state.hookStatus.camera2Active && state.hookStatus.audioRecordActive) {
                statusLatch.countDown()
            }
        }
        ipc.onPhoneAiAudio = { ts, pcm ->
            receivedAiAudio.set(ts to pcm)
            audioLatch.countDown()
        }

        Socket("127.0.0.1", ipc.boundPort).use { client ->
            client.soTimeout = 3000
            val out = client.getOutputStream()
            val input = DataInputStream(client.getInputStream())

            // 1. LSPosed sends 0x10 IPC_HOOK_STATUS (Camera2 + AudioRecord = 0x03)
            val statusPkt = MirrorProtocol.encodeIpcPacket(
                type = MirrorProtocol.IPC_HOOK_STATUS,
                timestampMs = 1_735_000_000_111L,
                payload = byteArrayOf(
                    HookStatus(camera2Active = true, audioRecordActive = true).toBitmask()
                )
            )
            out.write(statusPkt)
            out.flush()
            assertTrue("Expected hook status update", statusLatch.await(3, TimeUnit.SECONDS))
            assertEquals(1, ipc.state.value.connectedClients)
            assertTrue(ipc.state.value.hookStatus.camera2Active)
            assertTrue(ipc.state.value.hookStatus.audioRecordActive)

            // 2. LSPosed sends 0x03 AUDIO_PHONE_AI PCM chunk
            val pcmSample = ByteArray(MirrorProtocol.AUDIO_20MS_PCM_BYTES) { (it and 0x7F).toByte() }
            val aiPkt = MirrorProtocol.encodeIpcPacket(
                type = MirrorProtocol.AUDIO_PHONE_AI,
                timestampMs = 1_735_000_000_222L,
                payload = pcmSample
            )
            out.write(aiPkt)
            out.flush()
            assertTrue("Expected AI audio callback", audioLatch.await(3, TimeUnit.SECONDS))
            val (ts, payload) = receivedAiAudio.get()!!
            assertEquals(1_735_000_000_222L, ts)
            assertArrayEquals(pcmSample, payload)

            // 3. App broadcasts 0x01 VIDEO_JPEG and 0x02 AUDIO_PC_MIC to LSPosed
            val fakeJpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0x01, 0x02, 0xFF.toByte(), 0xD9.toByte())
            ipc.broadcastVideoFrame(1_735_000_000_333L, fakeJpeg)

            val receivedVideo = readNextIpcPacket(input)
            assertEquals(MirrorProtocol.VIDEO_JPEG, receivedVideo.type)
            assertEquals(1_735_000_000_333L, receivedVideo.timestampMs)
            assertArrayEquals(fakeJpeg, receivedVideo.payload)

            val fakeMic = byteArrayOf(0x11, 0x22, 0x33, 0x44)
            ipc.broadcastPcMicAudio(1_735_000_000_444L, fakeMic)

            val receivedMic = readNextIpcPacket(input)
            assertEquals(MirrorProtocol.AUDIO_PC_MIC, receivedMic.type)
            assertEquals(1_735_000_000_444L, receivedMic.timestampMs)
            assertArrayEquals(fakeMic, receivedMic.payload)
        }
    }

    private fun readNextIpcPacket(input: DataInputStream): com.mirrorbridge.android.protocol.BinaryFrame {
        val lenBuf = ByteArray(4)
        input.readFully(lenBuf)
        val bodyLen = MirrorProtocol.readU32Le(lenBuf, 0)
        val body = ByteArray(bodyLen)
        input.readFully(body)
        return MirrorProtocol.decodeBinaryFrame(body)
    }
}
