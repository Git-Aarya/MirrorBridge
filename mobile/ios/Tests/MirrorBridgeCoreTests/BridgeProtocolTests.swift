import Foundation
import XCTest
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
@testable import MirrorBridgeCore

final class BridgeProtocolTests: XCTestCase {

    // MARK: - Binary Frame Header & Little-Endian Byte Ordering

    func testBinaryFrameExactLittleEndianEncodingAndRoundTrip() throws {
        let timestamp: UInt64 = 0x01AB_CDEF_1234_5678
        let payload = Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]) // JPEG SOI + APP0 prefix

        let frame = BridgeBinaryFrame(type: .videoJPEG, timestampMs: timestamp, payload: payload)
        let wire = frame.encode()

        XCTAssertEqual(wire.count, 9 + payload.count)
        let bytes = [UInt8](wire)
        XCTAssertEqual(bytes[0], 0x01)
        // Explicit little-endian byte order for 0x01ABCDEF12345678:
        XCTAssertEqual(
            Array(bytes[1..<9]),
            [0x78, 0x56, 0x34, 0x12, 0xEF, 0xCD, 0xAB, 0x01]
        )
        XCTAssertEqual(Data(bytes[9...]), payload)

        let decoded = try BridgeBinaryFrame.decode(wire)
        XCTAssertEqual(decoded, frame)
    }

    func testBinaryFrameRoundTripAllTypesAndNonZeroSlice() throws {
        let cases: [(BridgeFrameType, UInt64, Data)] = [
            (.videoJPEG, 1_735_000_000_001, Data([0x01, 0x02, 0x03])),
            (.audioPCMic, 1_735_000_000_021, Data(repeating: 0xAA, count: 640)),
            (.audioPhoneAI, 1_735_000_000_041, Data(repeating: 0x55, count: 1280)),
            (.audioPhoneAI, 0, Data()),
        ]

        for (type, ts, payload) in cases {
            let encoded = BridgeBinaryFrame.encode(type: type, timestampMs: ts, payload: payload)

            // Wrap with 5 prefix bytes and decode a non-zero startIndex Data slice.
            var prefixed = Data([0xDE, 0xAD, 0xBE, 0xEF, 0x00])
            prefixed.append(encoded)
            let slice = prefixed.dropFirst(5)

            let decoded = try BridgeBinaryFrame.decode(slice)
            XCTAssertEqual(decoded.type, type)
            XCTAssertEqual(decoded.timestampMs, ts)
            XCTAssertEqual(decoded.payload, payload)
        }
    }

    func testBinaryFrameErrors() {
        XCTAssertThrowsError(try BridgeBinaryFrame.decode(Data([0x01, 0x00, 0x00]))) { error in
            XCTAssertEqual(error as? BridgeProtocolError, .frameTooShort(actual: 3, expectedMinimum: 9))
        }

        let badType = Data([0x99, 0, 0, 0, 0, 0, 0, 0, 0])
        XCTAssertThrowsError(try BridgeBinaryFrame.decode(badType)) { error in
            XCTAssertEqual(error as? BridgeProtocolError, .unknownFrameType(0x99))
        }
    }

    // MARK: - JSON Control Handshake & Spec Compliance (PROTOCOL.md Section 3)

    func testHelloMessageJSONSerialization() throws {
        let hello = HelloMessage(
            pin: "482910",
            deviceName: "iPhone 15 Pro",
            platform: .ios,
            capabilities: .iosCompanion
        )
        let message = BridgeControlMessage.hello(hello)
        let jsonData = try message.encodeToJSONData()

        let jsonObject = try XCTUnwrap(JSONSerialization.jsonObject(with: jsonData) as? [String: Any])
        XCTAssertEqual(jsonObject["type"] as? String, "hello")
        XCTAssertEqual(jsonObject["pin"] as? String, "482910")
        XCTAssertEqual(jsonObject["device_name"] as? String, "iPhone 15 Pro")
        XCTAssertEqual(jsonObject["platform"] as? String, "ios")

        let caps = try XCTUnwrap(jsonObject["capabilities"] as? [String: Any])
        XCTAssertEqual(caps["screen_viewer"] as? Bool, true)
        XCTAssertEqual(caps["audio_playback_capture"] as? Bool, true)
        XCTAssertEqual(caps["youtube_uid_exclusion"] as? Bool, false)
        XCTAssertEqual(caps["lsposed_hooks"] as? Bool, false)
        XCTAssertEqual(caps["pip"] as? Bool, false)

        let decoded = try BridgeControlMessage.decode(from: jsonData)
        XCTAssertEqual(decoded, message)
    }

    func testAuthOkVerbatimSpecJSON() throws {
        let raw = """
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
        """

        let decoded = try BridgeControlMessage.decode(from: raw)
        guard case let .authOk(msg) = decoded else {
            return XCTFail("Expected .authOk, got \(decoded)")
        }
        XCTAssertEqual(msg.sessionId, "550e8400-e29b-41d4-a716-446655440000")
        XCTAssertEqual(msg.hostName, "WORKSTATION")
        XCTAssertEqual(msg.hostOS, "windows")
        XCTAssertEqual(msg.config.fps, 6)
        XCTAssertEqual(msg.config.maxWidth, 1280)
        XCTAssertEqual(msg.config.jpegQuality, 72)
        XCTAssertEqual(msg.config.audioSampleRate, 16000)
        XCTAssertEqual(msg.config.audioChannels, 1)
        XCTAssertFalse(msg.config.shutterActive)
        XCTAssertTrue(msg.config.micToPhoneEnabled)
        XCTAssertTrue(msg.config.phoneToPcEnabled)

        // Verify re-encoding round-trips cleanly.
        let reencoded = try decoded.encodeToJSONString()
        XCTAssertEqual(try BridgeControlMessage.decode(from: reencoded), decoded)
    }

    func testAuthErrPingPongConfigShutterAndClientStatus() throws {
        // auth_err
        let authErr = try BridgeControlMessage.decode(from: #"{"type":"auth_err","reason":"invalid_pin"}"#)
        XCTAssertEqual(authErr, .authErr(AuthErrMessage(reason: "invalid_pin")))

        // ping / pong
        let ping = try BridgeControlMessage.decode(from: #"{"type":"ping","ts_ms":1735000000123}"#)
        XCTAssertEqual(ping, .ping(tsMs: 1_735_000_000_123))
        let pongJSON = try BridgeControlMessage.pong(tsMs: 1_735_000_000_123).encodeToJSONString()
        XCTAssertEqual(try BridgeControlMessage.decode(from: pongJSON), .pong(tsMs: 1_735_000_000_123))

        // config (flat top-level fields per Section 3.5)
        let configRaw = """
        {
          "type": "config",
          "fps": 8,
          "max_width": 1280,
          "jpeg_quality": 75,
          "audio_sample_rate": 16000,
          "audio_channels": 1,
          "shutter_active": false,
          "mic_to_phone_enabled": true,
          "phone_to_pc_enabled": true
        }
        """
        let configMsg = try BridgeControlMessage.decode(from: configRaw)
        guard case let .config(cfg) = configMsg else {
            return XCTFail("Expected .config")
        }
        XCTAssertEqual(cfg.fps, 8)
        XCTAssertEqual(cfg.jpegQuality, 75)
        let configEncoded = try XCTUnwrap(
            JSONSerialization.jsonObject(with: try configMsg.encodeToJSONData()) as? [String: Any]
        )
        XCTAssertEqual(configEncoded["type"] as? String, "config")
        XCTAssertEqual(configEncoded["fps"] as? Int, 8)
        XCTAssertNil(configEncoded["config"])

        // shutter
        let shutter = try BridgeControlMessage.decode(from: #"{"type":"shutter","active":true}"#)
        XCTAssertEqual(shutter, .shutter(active: true))

        // client_status
        let statusRaw = """
        {
          "type": "client_status",
          "audio_capture_active": true,
          "youtube_excluded": false,
          "lsposed_connected": false,
          "pip_active": false,
          "target_app": "gemini"
        }
        """
        let statusMsg = try BridgeControlMessage.decode(from: statusRaw)
        XCTAssertEqual(
            statusMsg,
            .clientStatus(ClientStatusMessage(
                audioCaptureActive: true,
                youtubeExcluded: false,
                lsposedConnected: false,
                pipActive: false,
                targetApp: "gemini"
            ))
        )

        // Unknown control type throws
        XCTAssertThrowsError(try BridgeControlMessage.decode(from: #"{"type":"future_cmd"}"#)) { err in
            XCTAssertEqual(err as? BridgeProtocolError, .unknownControlMessageType("future_cmd"))
        }
    }

    // MARK: - Pairing QR URI Parsing (PROTOCOL.md Section 2)

    func testPairingURIMirrorBridgeScheme() throws {
        let raw = "mirrorbridge://connect?host=192.168.1.42&port=7878&pin=482910&web=http://192.168.1.42:7878/?pin=482910"
        let parsed = try PairingURI.parse(raw)

        XCTAssertEqual(parsed.host, "192.168.1.42")
        XCTAssertEqual(parsed.port, 7878)
        XCTAssertEqual(parsed.pin, "482910")
        XCTAssertEqual(parsed.webURL?.absoluteString, "http://192.168.1.42:7878/?pin=482910")
        XCTAssertEqual(parsed.websocketURL?.absoluteString, "ws://192.168.1.42:7878/ws")

        let roundTripped = try PairingURI.parse(parsed.toMirrorBridgeURIString())
        XCTAssertEqual(roundTripped.host, parsed.host)
        XCTAssertEqual(roundTripped.port, parsed.port)
        XCTAssertEqual(roundTripped.pin, parsed.pin)
    }

    func testPairingURIHttpAndFallbackFormats() throws {
        let httpRaw = "http://10.0.0.15:7878/?pin=901234"
        let httpParsed = try PairingURI.parse(httpRaw)
        XCTAssertEqual(httpParsed.host, "10.0.0.15")
        XCTAssertEqual(httpParsed.port, 7878)
        XCTAssertEqual(httpParsed.pin, "901234")
        XCTAssertEqual(httpParsed.websocketURL?.absoluteString, "ws://10.0.0.15:7878/ws")

        let fallbackRaw = "mirrorbridge://connect?web=http://172.16.0.9:9000/?pin=112233"
        let fallbackParsed = try PairingURI.parse(fallbackRaw)
        XCTAssertEqual(fallbackParsed.host, "172.16.0.9")
        XCTAssertEqual(fallbackParsed.port, 9000)
        XCTAssertEqual(fallbackParsed.pin, "112233")

        let ipv6Parsed = try PairingURI.parse("http://[fe80::1]:7878/?pin=654321")
        XCTAssertEqual(ipv6Parsed.host, "fe80::1")
        XCTAssertEqual(ipv6Parsed.port, 7878)
        XCTAssertEqual(ipv6Parsed.pin, "654321")
        XCTAssertEqual(ipv6Parsed.websocketURL?.absoluteString, "ws://[fe80::1]:7878/ws")

        XCTAssertThrowsError(try PairingURI.parse("not-a-valid-uri"))
        XCTAssertThrowsError(try PairingURI.parse("ftp://192.168.1.1/file"))
    }

    // MARK: - PCM Audio Conversion & Resampling

    func testPCM16LEAndFloat32RoundTripAndEndianness() {
        // Explicit Int16 LE test: 0x1234 -> [0x34, 0x12], -1 -> [0xFF, 0xFF], -32768 -> [0x00, 0x80]
        let ints: [Int16] = [0x1234, -1, Int16.min, Int16.max, 0]
        let raw = PcmAudioConverter.int16ToPCM16LE(ints)
        XCTAssertEqual([UInt8](raw), [0x34, 0x12, 0xFF, 0xFF, 0x00, 0x80, 0xFF, 0x7F, 0x00, 0x00])
        XCTAssertEqual(PcmAudioConverter.pcm16LEToInt16(raw), ints)

        // Float32 round-trip including clamping and NaN safety
        let floats: [Float] = [-1.0, -0.5, 0.0, 0.5, 1.0, 2.5, -2.5, Float.nan]
        let pcm = PcmAudioConverter.float32ToPCM16LE(floats)
        let decoded = PcmAudioConverter.pcm16LEToFloat32(pcm)

        XCTAssertEqual(decoded.count, floats.count)
        XCTAssertEqual(decoded[0], -1.0, accuracy: 0.001)
        XCTAssertEqual(decoded[1], -0.5, accuracy: 0.001)
        XCTAssertEqual(decoded[2], 0.0, accuracy: 0.001)
        XCTAssertEqual(decoded[3], 0.5, accuracy: 0.001)
        XCTAssertEqual(decoded[4], 1.0, accuracy: 0.001)
        XCTAssertEqual(decoded[5], 1.0, accuracy: 0.001)
        XCTAssertEqual(decoded[6], -1.0, accuracy: 0.001)
        XCTAssertEqual(decoded[7], 0.0, accuracy: 0.001)
    }

    func testBigEndianStereoReplayKitExtraction() {
        // Simulate ReplayKit big-endian 16-bit signed interleaved stereo:
        // Frame 0: L = +16384 (0x4000), R = +16384 (0x4000) -> mono ~ +0.5
        // Frame 1: L = +16384 (0x4000), R = -16384 (0xC000) -> mono ~ 0.0
        // Frame 2: L = -32768 (0x8000), R = -32768 (0x8000) -> mono = -1.0
        let beStereo = Data([
            0x40, 0x00, 0x40, 0x00,
            0x40, 0x00, 0xC0, 0x00,
            0x80, 0x00, 0x80, 0x00,
        ])

        let mono = PcmAudioConverter.extractMonoFloat32(
            interleavedData: beStereo,
            channelCount: 2,
            format: .int16(bigEndian: true)
        )
        XCTAssertEqual(mono.count, 3)
        XCTAssertEqual(mono[0], 0.5, accuracy: 0.001)
        XCTAssertEqual(mono[1], 0.0, accuracy: 0.001)
        XCTAssertEqual(mono[2], -1.0, accuracy: 0.001)
    }

    func testResample48kStereoAndStreaming44100To16kMono() {
        // 48 kHz stereo (100 ms = 4,800 stereo frames) -> 16 kHz mono (1,600 samples = 3,200 bytes)
        let frameCount48k = 4_800
        var stereo48k = [Float]()
        stereo48k.reserveCapacity(frameCount48k * 2)
        for i in 0..<frameCount48k {
            let s = sin(Float(2.0 * Double.pi * 440.0 * Double(i) / 48_000.0)) * 0.5
            stereo48k.append(s)
            stereo48k.append(s)
        }
        let pcm16k = PcmAudioConverter.convertInterleavedFloat32ToTargetPCM16LE(
            stereo48k,
            sampleRate: 48_000,
            channelCount: 2
        )
        XCTAssertEqual(pcm16k.count, 1_600 * 2)

        // Streaming 44.1 kHz mono (1 second = 44,100 samples fed in irregular 512-sample chunks)
        // -> should yield ~50 exact 20 ms (640-byte) packets at 16 kHz!
        let resampler = StreamingPcmResampler(
            targetSampleRate: 16_000,
            frameSamples: BridgeProtocolConstants.audioFrame20msSamples
        )
        var emittedPackets = [Data]()
        var generated = 0
        while generated < 44_100 {
            let chunkLen = min(512, 44_100 - generated)
            var chunk = [Float]()
            chunk.reserveCapacity(chunkLen)
            for j in 0..<chunkLen {
                let t = Double(generated + j) / 44_100.0
                chunk.append(Float(sin(2.0 * Double.pi * 500.0 * t)) * 0.6)
            }
            emittedPackets.append(contentsOf: resampler.append(monoSamples: chunk, inputSampleRate: 44_100))
            generated += chunkLen
        }

        XCTAssertGreaterThanOrEqual(emittedPackets.count, 49)
        XCTAssertLessThanOrEqual(emittedPackets.count, 50)
        for packet in emittedPackets {
            XCTAssertEqual(packet.count, BridgeProtocolConstants.audioFrame20msBytes)
        }
        let rms = PcmAudioConverter.computeRMSLevel(PcmAudioConverter.pcm16LEToFloat32(emittedPackets[10]))
        XCTAssertGreaterThan(rms, 0.35)
    }

    // MARK: - App Group Unix IPC Framing

    func testAppGroupIPCStreamDecoderHandlesSplitAndCoalescedChunks() throws {
        let f1 = BridgeBinaryFrame(type: .audioPhoneAI, timestampMs: 1001, payload: Data(repeating: 0x11, count: 640))
        let f2 = BridgeBinaryFrame(type: .audioPhoneAI, timestampMs: 1021, payload: Data(repeating: 0x22, count: 640))

        var combined = AppGroupIPCFrame.encode(f1)
        combined.append(AppGroupIPCFrame.encode(f2))

        let decoder = AppGroupIPCFrame.StreamDecoder()
        var decoded = [BridgeBinaryFrame]()

        // Feed byte-by-byte / small arbitrary slices to verify stream reassembly.
        var cursor = combined.startIndex
        let chunkSizes = [2, 5, 100, 600, 700]
        var sizeIdx = 0
        while cursor < combined.endIndex {
            let step = chunkSizes[sizeIdx % chunkSizes.count]
            let end = combined.index(cursor, offsetBy: step, limitedBy: combined.endIndex) ?? combined.endIndex
            decoded.append(contentsOf: try decoder.append(Data(combined[cursor..<end])))
            cursor = end
            sizeIdx += 1
        }

        XCTAssertEqual(decoded, [f1, f2])
    }
}
