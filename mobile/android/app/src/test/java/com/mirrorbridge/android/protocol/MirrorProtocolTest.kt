package com.mirrorbridge.android.protocol

import com.mirrorbridge.android.captions.CaptionTextExtractor
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MirrorProtocolTest {

    @Test
    fun binaryFrame_exactLittleEndianHeaderAndRoundTrip() {
        // 0x0102030405060708L -> LE bytes: 08 07 06 05 04 03 02 01
        val ts = 0x0102030405060708L
        val payload = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(), 0x42)

        val encoded = MirrorProtocol.encodeBinaryFrame(
            type = MirrorProtocol.VIDEO_JPEG,
            timestampMs = ts,
            payload = payload
        )

        assertEquals(MirrorProtocol.BINARY_HEADER_SIZE + payload.size, encoded.size)
        // Exact header byte verification
        assertArrayEquals(
            byteArrayOf(
                0x01, // VIDEO_JPEG
                0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01 // u64 LE timestamp
            ),
            encoded.copyOfRange(0, 9)
        )
        assertArrayEquals(payload, encoded.copyOfRange(9, encoded.size))

        val decoded = MirrorProtocol.decodeBinaryFrame(encoded)
        assertEquals(MirrorProtocol.VIDEO_JPEG, decoded.type)
        assertEquals(ts, decoded.timestampMs)
        assertArrayEquals(payload, decoded.payload)
    }

    @Test
    fun binaryFrame_allMessageTypesAndRealisticEpochTimestamp() {
        val epochMs = 1_735_000_000_123L
        val pcm20ms = ByteArray(MirrorProtocol.AUDIO_20MS_PCM_BYTES) { idx -> (idx * 31).toByte() }

        for (type in listOf(
            MirrorProtocol.VIDEO_JPEG,
            MirrorProtocol.AUDIO_PC_MIC,
            MirrorProtocol.AUDIO_PHONE_AI,
            MirrorProtocol.IPC_HOOK_STATUS
        )) {
            val payload = if (type == MirrorProtocol.IPC_HOOK_STATUS) byteArrayOf(0x07) else pcm20ms
            val encoded = MirrorProtocol.encodeBinaryFrame(type, epochMs, payload)
            val decoded = MirrorProtocol.decodeBinaryFrame(encoded)

            assertEquals(type, decoded.type)
            assertEquals(epochMs, decoded.timestampMs)
            assertArrayEquals(payload, decoded.payload)
        }
    }

    @Test
    fun binaryFrame_supportsEmptyPayloadAndSubSlice() {
        val src = byteArrayOf(10, 20, 30, 40, 50)
        val encodedSlice = MirrorProtocol.encodeBinaryFrame(
            type = MirrorProtocol.AUDIO_PHONE_AI,
            timestampMs = 9876543210L,
            payload = src,
            offset = 1,
            length = 3
        )
        val decodedSlice = MirrorProtocol.decodeBinaryFrame(encodedSlice)
        assertEquals(MirrorProtocol.AUDIO_PHONE_AI, decodedSlice.type)
        assertEquals(9876543210L, decodedSlice.timestampMs)
        assertArrayEquals(byteArrayOf(20, 30, 40), decodedSlice.payload)

        val encodedEmpty = MirrorProtocol.encodeBinaryFrame(
            type = MirrorProtocol.AUDIO_PC_MIC,
            timestampMs = 0L,
            payload = ByteArray(0)
        )
        assertEquals(9, encodedEmpty.size)
        val decodedEmpty = MirrorProtocol.decodeBinaryFrame(encodedEmpty)
        assertEquals(0, decodedEmpty.payload.size)
    }

    @Test(expected = IllegalArgumentException::class)
    fun binaryFrame_rejectsTruncatedHeader() {
        MirrorProtocol.decodeBinaryFrame(ByteArray(8))
    }

    @Test
    fun ipcPacket_exactSection5LengthPrefixAndRoundTrip() {
        val ts = 1_735_000_000_999L
        val payload = byteArrayOf(0x05)
        val ipcBytes = MirrorProtocol.encodeIpcPacket(
            type = MirrorProtocol.IPC_HOOK_STATUS,
            timestampMs = ts,
            payload = payload
        )

        // body_len = 9 + 1 = 10 -> u32 LE: 0x0A, 0x00, 0x00, 0x00
        assertEquals(14, ipcBytes.size)
        assertArrayEquals(byteArrayOf(0x0A, 0x00, 0x00, 0x00), ipcBytes.copyOfRange(0, 4))
        assertEquals(MirrorProtocol.IPC_HOOK_STATUS, ipcBytes[4])
        assertEquals(ts, MirrorProtocol.readU64Le(ipcBytes, 5))
        assertEquals(0x05.toByte(), ipcBytes[13])

        val decoded = MirrorProtocol.decodeIpcPacket(ipcBytes)
        assertEquals(MirrorProtocol.IPC_HOOK_STATUS, decoded.type)
        assertEquals(ts, decoded.timestampMs)
        assertArrayEquals(payload, decoded.payload)

        // Verify encodeIpcPacketFromBinaryFrame matches encodeIpcPacket byte-for-byte
        val wsFrame = MirrorProtocol.encodeBinaryFrame(MirrorProtocol.IPC_HOOK_STATUS, ts, payload)
        val wrapped = MirrorProtocol.encodeIpcPacketFromBinaryFrame(wsFrame)
        assertArrayEquals(ipcBytes, wrapped)
    }

    @Test
    fun hookStatus_bitmaskRoundTrip() {
        val none = HookStatus.fromBitmask(0x00)
        assertFalse(none.anyActive)
        assertEquals(0x00.toByte(), none.toBitmask())

        val camAndTrack = HookStatus.fromBitmask(0x05)
        assertTrue(camAndTrack.camera2Active)
        assertFalse(camAndTrack.audioRecordActive)
        assertTrue(camAndTrack.audioTrackActive)
        assertTrue(camAndTrack.anyActive)
        assertEquals(0x05.toByte(), camAndTrack.toBitmask())

        val all = HookStatus(camera2Active = true, audioRecordActive = true, audioTrackActive = true)
        assertEquals(0x07.toByte(), all.toBitmask())
        assertEquals(all, HookStatus.fromBitmask(0x07))
    }

    @Test
    fun parseQrUri_mirrorbridgeSchemeWithWebParam() {
        val uri = "mirrorbridge://connect?host=192.168.1.42&port=7878&pin=482910&web=http://192.168.1.42:7878/?pin=482910"
        val parsed = MirrorProtocol.parseQrUri(uri)
        assertNotNull(parsed)
        assertEquals("192.168.1.42", parsed!!.host)
        assertEquals(7878, parsed.port)
        assertEquals("482910", parsed.pin)
        assertEquals("http://192.168.1.42:7878/?pin=482910", parsed.webUrl)
    }

    @Test
    fun parseQrUri_directHttpWebReceiverUri() {
        val parsed = MirrorProtocol.parseQrUri("http://10.0.0.15:8181/?pin=990123")
        assertNotNull(parsed)
        assertEquals("10.0.0.15", parsed!!.host)
        assertEquals(8181, parsed.port)
        assertEquals("990123", parsed.pin)
        assertEquals("http://10.0.0.15:8181/?pin=990123", parsed.webUrl)
    }

    @Test
    fun parseQrUri_defaultsPortAndRejectsInvalid() {
        val defaultPort = MirrorProtocol.parseQrUri("  mirrorbridge://connect?host=192.168.0.5&pin=112233  ")
        assertNotNull(defaultPort)
        assertEquals("192.168.0.5", defaultPort!!.host)
        assertEquals(MirrorProtocol.DEFAULT_PORT, defaultPort.port)
        assertEquals("112233", defaultPort.pin)

        val wsDefault = MirrorProtocol.parseQrUri("ws://127.0.0.1/?pin=000000")
        assertNotNull(wsDefault)
        assertEquals("127.0.0.1", wsDefault!!.host)
        assertEquals(MirrorProtocol.DEFAULT_PORT, wsDefault.port)

        assertNull(MirrorProtocol.parseQrUri(""))
        assertNull(MirrorProtocol.parseQrUri("not a valid uri"))
        assertNull(MirrorProtocol.parseQrUri("ftp://192.168.1.1:21"))
        assertNull(MirrorProtocol.parseQrUri("mirrorbridge://connect?port=7878"))
    }

    @Test
    fun jsonControl_helloAndClientStatusExactWireSchema() {
        val hello = ControlMessage.Hello(
            pin = "482910",
            deviceName = "Pixel 9 Pro",
            platform = "android",
            capabilities = ClientCapabilities(
                screenViewer = true,
                audioPlaybackCapture = true,
                youtubeUidExclusion = true,
                lsposedHooks = false,
                pip = true
            )
        )
        val encodedHello = MirrorProtocol.encodeControl(hello)
        val helloObj = Json.parseToJsonElement(encodedHello).jsonObject
        assertEquals("hello", helloObj["type"]!!.jsonPrimitive.content)
        assertEquals("482910", helloObj["pin"]!!.jsonPrimitive.content)
        assertEquals("Pixel 9 Pro", helloObj["device_name"]!!.jsonPrimitive.content)
        assertEquals("android", helloObj["platform"]!!.jsonPrimitive.content)
        val caps = helloObj["capabilities"]!!.jsonObject
        assertTrue(caps["screen_viewer"]!!.jsonPrimitive.boolean)
        assertTrue(caps["audio_playback_capture"]!!.jsonPrimitive.boolean)
        assertTrue(caps["youtube_uid_exclusion"]!!.jsonPrimitive.boolean)
        assertFalse(caps["lsposed_hooks"]!!.jsonPrimitive.boolean)
        assertTrue(caps["pip"]!!.jsonPrimitive.boolean)
        assertEquals(hello, MirrorProtocol.decodeControl(encodedHello))

        val status = ControlMessage.ClientStatus(
            audioCaptureActive = true,
            youtubeExcluded = true,
            lsposedConnected = true,
            pipActive = false,
            targetApp = "chatgpt"
        )
        val encodedStatus = MirrorProtocol.encodeControl(status)
        val statusObj = Json.parseToJsonElement(encodedStatus).jsonObject
        assertEquals("client_status", statusObj["type"]!!.jsonPrimitive.content)
        assertTrue(statusObj["audio_capture_active"]!!.jsonPrimitive.boolean)
        assertTrue(statusObj["youtube_excluded"]!!.jsonPrimitive.boolean)
        assertTrue(statusObj["lsposed_connected"]!!.jsonPrimitive.boolean)
        assertFalse(statusObj["pip_active"]!!.jsonPrimitive.boolean)
        assertEquals("chatgpt", statusObj["target_app"]!!.jsonPrimitive.content)
        assertEquals(status, MirrorProtocol.decodeControl(encodedStatus))
    }

    @Test
    fun jsonControl_decodeAllServerMessagesFromSpecExamples() {
        val authOkJson = """
            {
              "type": "auth_ok",
              "session_id": "550e8400-e29b-41d4-a716-446655440000",
              "host_name": "WORKSTATION",
              "host_os": "windows",
              "config": {
                "fps": 6,
                "max_width": 1280,
                "jpeg_quality": 72,
                "audio_sample_rate": 16000,
                "audio_channels": 1,
                "shutter_active": false,
                "mic_to_phone_enabled": true,
                "phone_to_pc_enabled": true
              }
            }
        """.trimIndent()

        val authOk = MirrorProtocol.decodeControl(authOkJson) as ControlMessage.AuthOk
        assertEquals("550e8400-e29b-41d4-a716-446655440000", authOk.sessionId)
        assertEquals("WORKSTATION", authOk.hostName)
        assertEquals("windows", authOk.hostOs)
        assertEquals(6, authOk.config.fps)
        assertEquals(1280, authOk.config.maxWidth)
        assertEquals(72, authOk.config.jpegQuality)
        assertEquals(16000, authOk.config.audioSampleRate)
        assertEquals(1, authOk.config.audioChannels)
        assertFalse(authOk.config.shutterActive)
        assertTrue(authOk.config.micToPhoneEnabled)
        assertTrue(authOk.config.phoneToPcEnabled)

        val authErr = MirrorProtocol.decodeControl("""{"type":"auth_err","reason":"invalid_pin"}""")
        assertEquals(ControlMessage.AuthErr("invalid_pin"), authErr)

        val ping = MirrorProtocol.decodeControl("""{"type":"ping","ts_ms":1735000000123}""")
        assertEquals(ControlMessage.Ping(1_735_000_000_123L), ping)

        val encodedPong = MirrorProtocol.encodeControl(ControlMessage.Pong(1_735_000_000_123L))
        val pongObj = Json.parseToJsonElement(encodedPong).jsonObject
        assertEquals("pong", pongObj["type"]!!.jsonPrimitive.content)
        assertEquals(1_735_000_000_123L, pongObj["ts_ms"]!!.jsonPrimitive.long)

        val configMsg = MirrorProtocol.decodeControl(
            """
            {
              "type": "config",
              "fps": 8,
              "max_width": 1280,
              "jpeg_quality": 75,
              "audio_sample_rate": 16000,
              "audio_channels": 1,
              "shutter_active": true,
              "mic_to_phone_enabled": false,
              "phone_to_pc_enabled": true
            }
            """.trimIndent()
        ) as ControlMessage.Config
        assertEquals(8, configMsg.fps)
        assertEquals(75, configMsg.jpegQuality)
        assertTrue(configMsg.shutterActive)
        assertFalse(configMsg.micToPhoneEnabled)
        assertEquals(8, configMsg.toStreamConfig().fps)

        val shutter = MirrorProtocol.decodeControl("""{"type":"shutter","active":true}""")
        assertEquals(ControlMessage.Shutter(active = true), shutter)

        val unknown = MirrorProtocol.decodeControl("""{"type":"future_event","extra":123}""")
        assertTrue(unknown is ControlMessage.Unknown)
        assertEquals("future_event", (unknown as ControlMessage.Unknown).rawType)
    }

    @Test
    fun jsonControl_roundTripPingConfigShutter() {
        val cfg = ControlMessage.Config(fps = 12, maxWidth = 1920, jpegQuality = 80)
        val rawCfg = MirrorProtocol.encodeControl(cfg)
        val obj = Json.parseToJsonElement(rawCfg).jsonObject
        assertEquals("config", obj["type"]!!.jsonPrimitive.content)
        assertEquals(12, obj["fps"]!!.jsonPrimitive.int)
        assertEquals(1920, obj["max_width"]!!.jsonPrimitive.int)
        assertEquals(cfg, MirrorProtocol.decodeControl(rawCfg))
    }

    @Test
    fun jsonControl_roundTripCaption() {
        val msg = ControlMessage.Caption(
            speaker = "ai",
            text = "Try checking line 42 in your build script.",
            isFinal = false
        )
        val encoded = MirrorProtocol.encodeControl(msg)
        val obj = Json.parseToJsonElement(encoded).jsonObject
        assertEquals("caption", obj["type"]!!.jsonPrimitive.content)
        assertEquals("ai", obj["speaker"]!!.jsonPrimitive.content)
        assertEquals(false, obj["is_final"]!!.jsonPrimitive.content.toBoolean())
        assertEquals(msg, MirrorProtocol.decodeControl(encoded))
    }

    @Test
    fun captionExtractor_filtersUiChromeAndExtractsLiveSentence() {
        val rawNodes = listOf(
            "Gemini Live",
            "Share screen",
            "Mute",
            "End",
            "11:45 AM",
            "Here is how you can fix that layout overflow in your CSS grid."
        )
        val best = CaptionTextExtractor.extractBestCaption(rawNodes)
        assertEquals("Here is how you can fix that layout overflow in your CSS grid.", best)
        assertTrue(
            CaptionTextExtractor.isStreamingContinuation(
                "Here is how you can fix",
                "Here is how you can fix that layout overflow in your CSS grid."
            )
        )
        assertFalse(
            CaptionTextExtractor.isStreamingContinuation(
                "First complete answer.",
                "Now let's look at the second file."
            )
        )
    }
}
