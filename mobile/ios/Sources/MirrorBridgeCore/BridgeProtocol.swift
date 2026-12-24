import Foundation

// MARK: - Protocol Constants

/// Constants defined by MirrorBridge Wire Protocol Specification (v1).
public enum BridgeProtocolConstants {
    public static let defaultPort: UInt16 = 7878
    public static let bonjourServiceType = "_mirrorbridge._tcp"
    public static let bonjourFullServiceType = "_mirrorbridge._tcp.local."

    /// Fixed little-endian binary header: `[msg_type: 1 byte][timestamp_ms: 8 bytes LE]`.
    public static let binaryHeaderSize = 9

    /// Target PCM format for `0x02` (`AUDIO_PC_MIC`) and `0x03` (`AUDIO_PHONE_AI`).
    public static let audioSampleRate = 16_000
    public static let audioChannels = 1
    public static let audioBytesPerSample = 2
    public static let audioFrame20msSamples = 320
    public static let audioFrame20msBytes = 640
    public static let audioFrame40msSamples = 640
    public static let audioFrame40msBytes = 1280

    /// WebSocket close code sent by the desktop server immediately after `auth_err`.
    public static let authErrorCloseCode = 4001

    /// Current Unix epoch timestamp in milliseconds.
    public static func currentTimestampMs() -> UInt64 {
        let ms = Date().timeIntervalSince1970 * 1000.0
        return ms > 0 ? UInt64(ms) : 0
    }
}

// MARK: - Errors

public enum BridgeProtocolError: Error, LocalizedError, Equatable, Sendable {
    case frameTooShort(actual: Int, expectedMinimum: Int)
    case unknownFrameType(UInt8)
    case unknownControlMessageType(String)
    case invalidJSONEncoding
    case invalidPairingURI(String)

    public var errorDescription: String? {
        switch self {
        case let .frameTooShort(actual, expectedMinimum):
            return "Binary frame too short: got \(actual) bytes, expected at least \(expectedMinimum)."
        case let .unknownFrameType(raw):
            return String(format: "Unknown binary frame type: 0x%02X.", raw)
        case let .unknownControlMessageType(type):
            return "Unknown control message type: '\(type)'."
        case .invalidJSONEncoding:
            return "Failed to encode or decode UTF-8 JSON control message."
        case let .invalidPairingURI(raw):
            return "Invalid MirrorBridge pairing URI: '\(raw)'."
        }
    }
}

// MARK: - Binary Media Frames (Section 4)

/// Binary WebSocket frame type discriminator (`msg_type`, offset 0).
public enum BridgeFrameType: UInt8, Sendable, Equatable, Hashable, CaseIterable {
    /// PC -> Phone: Baseline JPEG bytes of the captured PC monitor/region.
    case videoJPEG = 0x01
    /// PC -> Phone: Signed 16-bit LE PCM, 16,000 Hz, mono.
    case audioPCMic = 0x02
    /// Phone -> PC: Signed 16-bit LE PCM, 16,000 Hz, mono.
    case audioPhoneAI = 0x03
}

/// 9-byte fixed little-endian binary frame:
/// `[0: msg_type (u8)][1..8: timestamp_ms (u64 LE)][9..N: payload]`.
public struct BridgeBinaryFrame: Sendable, Equatable {
    public let type: BridgeFrameType
    public let timestampMs: UInt64
    public let payload: Data

    public init(
        type: BridgeFrameType,
        timestampMs: UInt64 = BridgeProtocolConstants.currentTimestampMs(),
        payload: Data
    ) {
        self.type = type
        self.timestampMs = timestampMs
        self.payload = payload
    }

    /// Encodes the frame into wire bytes with a 9-byte little-endian header.
    public func encode() -> Data {
        Self.encode(type: type, timestampMs: timestampMs, payload: payload)
    }

    /// Encodes a binary frame without allocating an intermediate struct.
    public static func encode(
        type: BridgeFrameType,
        timestampMs: UInt64 = BridgeProtocolConstants.currentTimestampMs(),
        payload: Data
    ) -> Data {
        var data = Data(capacity: BridgeProtocolConstants.binaryHeaderSize + payload.count)
        data.append(type.rawValue)
        for shift in stride(from: 0, to: 64, by: 8) {
            data.append(UInt8((timestampMs >> UInt64(shift)) & 0xFF))
        }
        data.append(payload)
        return data
    }

    /// Decodes a wire binary frame, safely handling non-zero `Data` slice indices and alignment.
    public static func decode(_ data: Data) throws -> BridgeBinaryFrame {
        guard data.count >= BridgeProtocolConstants.binaryHeaderSize else {
            throw BridgeProtocolError.frameTooShort(
                actual: data.count,
                expectedMinimum: BridgeProtocolConstants.binaryHeaderSize
            )
        }

        let (rawType, timestampMs): (UInt8, UInt64) = data.withUnsafeBytes { raw in
            let typeByte = raw[0]
            var ts: UInt64 = 0
            for i in 0..<8 {
                ts |= UInt64(raw[1 + i]) << UInt64(i * 8)
            }
            return (typeByte, ts)
        }

        guard let frameType = BridgeFrameType(rawValue: rawType) else {
            throw BridgeProtocolError.unknownFrameType(rawType)
        }

        let payloadStart = data.index(data.startIndex, offsetBy: BridgeProtocolConstants.binaryHeaderSize)
        let payload = Data(data[payloadStart..<data.endIndex])
        return BridgeBinaryFrame(type: frameType, timestampMs: timestampMs, payload: payload)
    }
}

// MARK: - JSON Control Models (Section 3)

public enum BridgePlatform: String, Codable, Sendable, Equatable {
    case android
    case ios
    case web
    case unknown

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        self = BridgePlatform(rawValue: raw) ?? .unknown
    }
}

public struct ClientCapabilities: Codable, Sendable, Equatable {
    public let screenViewer: Bool
    public let audioPlaybackCapture: Bool
    public let youtubeUidExclusion: Bool
    public let lsposedHooks: Bool
    public let pip: Bool

    public init(
        screenViewer: Bool,
        audioPlaybackCapture: Bool,
        youtubeUidExclusion: Bool,
        lsposedHooks: Bool,
        pip: Bool
    ) {
        self.screenViewer = screenViewer
        self.audioPlaybackCapture = audioPlaybackCapture
        self.youtubeUidExclusion = youtubeUidExclusion
        self.lsposedHooks = lsposedHooks
        self.pip = pip
    }

    public static let iosCompanion = ClientCapabilities(
        screenViewer: true,
        audioPlaybackCapture: true,
        youtubeUidExclusion: false,
        lsposedHooks: false,
        pip: false
    )

    public static let iosBroadcastExtension = ClientCapabilities(
        screenViewer: false,
        audioPlaybackCapture: true,
        youtubeUidExclusion: false,
        lsposedHooks: false,
        pip: false
    )

    private enum CodingKeys: String, CodingKey {
        case screenViewer = "screen_viewer"
        case audioPlaybackCapture = "audio_playback_capture"
        case youtubeUidExclusion = "youtube_uid_exclusion"
        case lsposedHooks = "lsposed_hooks"
        case pip
    }
}

public struct StreamConfig: Codable, Sendable, Equatable {
    public var fps: Int
    public var maxWidth: Int
    public var jpegQuality: Int
    public var audioSampleRate: Int
    public var audioChannels: Int
    public var shutterActive: Bool
    public var micToPhoneEnabled: Bool
    public var phoneToPcEnabled: Bool

    public init(
        fps: Int = 6,
        maxWidth: Int = 1280,
        jpegQuality: Int = 72,
        audioSampleRate: Int = BridgeProtocolConstants.audioSampleRate,
        audioChannels: Int = BridgeProtocolConstants.audioChannels,
        shutterActive: Bool = false,
        micToPhoneEnabled: Bool = true,
        phoneToPcEnabled: Bool = true
    ) {
        self.fps = fps
        self.maxWidth = maxWidth
        self.jpegQuality = jpegQuality
        self.audioSampleRate = audioSampleRate
        self.audioChannels = audioChannels
        self.shutterActive = shutterActive
        self.micToPhoneEnabled = micToPhoneEnabled
        self.phoneToPcEnabled = phoneToPcEnabled
    }

    public static let `default` = StreamConfig()

    private enum CodingKeys: String, CodingKey {
        case fps
        case maxWidth = "max_width"
        case jpegQuality = "jpeg_quality"
        case audioSampleRate = "audio_sample_rate"
        case audioChannels = "audio_channels"
        case shutterActive = "shutter_active"
        case micToPhoneEnabled = "mic_to_phone_enabled"
        case phoneToPcEnabled = "phone_to_pc_enabled"
    }
}

public struct HelloMessage: Codable, Sendable, Equatable {
    public let pin: String
    public let deviceName: String
    public let platform: BridgePlatform
    public let capabilities: ClientCapabilities

    public init(
        pin: String,
        deviceName: String,
        platform: BridgePlatform = .ios,
        capabilities: ClientCapabilities = .iosCompanion
    ) {
        self.pin = pin
        self.deviceName = deviceName
        self.platform = platform
        self.capabilities = capabilities
    }

    private enum CodingKeys: String, CodingKey {
        case pin
        case deviceName = "device_name"
        case platform
        case capabilities
    }
}

public struct AuthOkMessage: Codable, Sendable, Equatable {
    public let sessionId: String
    public let hostName: String
    public let hostOS: String
    public let config: StreamConfig

    public init(
        sessionId: String,
        hostName: String,
        hostOS: String,
        config: StreamConfig
    ) {
        self.sessionId = sessionId
        self.hostName = hostName
        self.hostOS = hostOS
        self.config = config
    }

    private enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
        case hostName = "host_name"
        case hostOS = "host_os"
        case config
    }
}

public struct AuthErrMessage: Codable, Sendable, Equatable {
    public let reason: String

    public init(reason: String) {
        self.reason = reason
    }
}

public struct ClientStatusMessage: Codable, Sendable, Equatable {
    public let audioCaptureActive: Bool
    public let youtubeExcluded: Bool
    public let lsposedConnected: Bool
    public let pipActive: Bool
    public let targetApp: String

    public init(
        audioCaptureActive: Bool,
        youtubeExcluded: Bool = false,
        lsposedConnected: Bool = false,
        pipActive: Bool = false,
        targetApp: String = "gemini"
    ) {
        self.audioCaptureActive = audioCaptureActive
        self.youtubeExcluded = youtubeExcluded
        self.lsposedConnected = lsposedConnected
        self.pipActive = pipActive
        self.targetApp = targetApp
    }

    private enum CodingKeys: String, CodingKey {
        case audioCaptureActive = "audio_capture_active"
        case youtubeExcluded = "youtube_excluded"
        case lsposedConnected = "lsposed_connected"
        case pipActive = "pip_active"
        case targetApp = "target_app"
    }
}

public struct HealthResponse: Codable, Sendable, Equatable {
    public let service: String
    public let version: String
    public let hostOS: String
    public let hostName: String
    public let port: UInt16

    public init(
        service: String,
        version: String,
        hostOS: String,
        hostName: String,
        port: UInt16
    ) {
        self.service = service
        self.version = version
        self.hostOS = hostOS
        self.hostName = hostName
        self.port = port
    }

    private enum CodingKeys: String, CodingKey {
        case service
        case version
        case hostOS = "host_os"
        case hostName = "host_name"
        case port
    }
}

// MARK: - Tagged Control Message Envelope

/// All JSON WebSocket control frames defined in Section 3 of PROTOCOL.md.
public enum BridgeControlMessage: Codable, Sendable, Equatable {
    case hello(HelloMessage)
    case authOk(AuthOkMessage)
    case authErr(AuthErrMessage)
    case ping(tsMs: UInt64)
    case pong(tsMs: UInt64)
    case config(StreamConfig)
    case shutter(active: Bool)
    case clientStatus(ClientStatusMessage)

    private enum CodingKeys: String, CodingKey {
        case type
        // hello
        case pin
        case deviceName = "device_name"
        case platform
        case capabilities
        // auth_ok
        case sessionId = "session_id"
        case hostName = "host_name"
        case hostOS = "host_os"
        case config
        // auth_err
        case reason
        // ping / pong
        case tsMs = "ts_ms"
        // config (flat top-level fields per PROTOCOL.md 3.5)
        case fps
        case maxWidth = "max_width"
        case jpegQuality = "jpeg_quality"
        case audioSampleRate = "audio_sample_rate"
        case audioChannels = "audio_channels"
        case shutterActive = "shutter_active"
        case micToPhoneEnabled = "mic_to_phone_enabled"
        case phoneToPcEnabled = "phone_to_pc_enabled"
        // shutter
        case active
        // client_status
        case audioCaptureActive = "audio_capture_active"
        case youtubeExcluded = "youtube_excluded"
        case lsposedConnected = "lsposed_connected"
        case pipActive = "pip_active"
        case targetApp = "target_app"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let messageType = try container.decode(String.self, forKey: .type)

        switch messageType {
        case "hello":
            let msg = HelloMessage(
                pin: try container.decode(String.self, forKey: .pin),
                deviceName: try container.decode(String.self, forKey: .deviceName),
                platform: try container.decode(BridgePlatform.self, forKey: .platform),
                capabilities: try container.decode(ClientCapabilities.self, forKey: .capabilities)
            )
            self = .hello(msg)

        case "auth_ok":
            let msg = AuthOkMessage(
                sessionId: try container.decode(String.self, forKey: .sessionId),
                hostName: try container.decode(String.self, forKey: .hostName),
                hostOS: try container.decode(String.self, forKey: .hostOS),
                config: try container.decode(StreamConfig.self, forKey: .config)
            )
            self = .authOk(msg)

        case "auth_err":
            let reason = try container.decode(String.self, forKey: .reason)
            self = .authErr(AuthErrMessage(reason: reason))

        case "ping":
            let tsMs = try container.decode(UInt64.self, forKey: .tsMs)
            self = .ping(tsMs: tsMs)

        case "pong":
            let tsMs = try container.decode(UInt64.self, forKey: .tsMs)
            self = .pong(tsMs: tsMs)

        case "config":
            let cfg = StreamConfig(
                fps: try container.decode(Int.self, forKey: .fps),
                maxWidth: try container.decode(Int.self, forKey: .maxWidth),
                jpegQuality: try container.decode(Int.self, forKey: .jpegQuality),
                audioSampleRate: try container.decode(Int.self, forKey: .audioSampleRate),
                audioChannels: try container.decode(Int.self, forKey: .audioChannels),
                shutterActive: try container.decode(Bool.self, forKey: .shutterActive),
                micToPhoneEnabled: try container.decode(Bool.self, forKey: .micToPhoneEnabled),
                phoneToPcEnabled: try container.decode(Bool.self, forKey: .phoneToPcEnabled)
            )
            self = .config(cfg)

        case "shutter":
            let active = try container.decode(Bool.self, forKey: .active)
            self = .shutter(active: active)

        case "client_status":
            let status = ClientStatusMessage(
                audioCaptureActive: try container.decode(Bool.self, forKey: .audioCaptureActive),
                youtubeExcluded: try container.decode(Bool.self, forKey: .youtubeExcluded),
                lsposedConnected: try container.decode(Bool.self, forKey: .lsposedConnected),
                pipActive: try container.decode(Bool.self, forKey: .pipActive),
                targetApp: try container.decodeIfPresent(String.self, forKey: .targetApp) ?? ""
            )
            self = .clientStatus(status)

        default:
            throw BridgeProtocolError.unknownControlMessageType(messageType)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)

        switch self {
        case let .hello(msg):
            try container.encode("hello", forKey: .type)
            try container.encode(msg.pin, forKey: .pin)
            try container.encode(msg.deviceName, forKey: .deviceName)
            try container.encode(msg.platform, forKey: .platform)
            try container.encode(msg.capabilities, forKey: .capabilities)

        case let .authOk(msg):
            try container.encode("auth_ok", forKey: .type)
            try container.encode(msg.sessionId, forKey: .sessionId)
            try container.encode(msg.hostName, forKey: .hostName)
            try container.encode(msg.hostOS, forKey: .hostOS)
            try container.encode(msg.config, forKey: .config)

        case let .authErr(msg):
            try container.encode("auth_err", forKey: .type)
            try container.encode(msg.reason, forKey: .reason)

        case let .ping(tsMs):
            try container.encode("ping", forKey: .type)
            try container.encode(tsMs, forKey: .tsMs)

        case let .pong(tsMs):
            try container.encode("pong", forKey: .type)
            try container.encode(tsMs, forKey: .tsMs)

        case let .config(cfg):
            try container.encode("config", forKey: .type)
            try container.encode(cfg.fps, forKey: .fps)
            try container.encode(cfg.maxWidth, forKey: .maxWidth)
            try container.encode(cfg.jpegQuality, forKey: .jpegQuality)
            try container.encode(cfg.audioSampleRate, forKey: .audioSampleRate)
            try container.encode(cfg.audioChannels, forKey: .audioChannels)
            try container.encode(cfg.shutterActive, forKey: .shutterActive)
            try container.encode(cfg.micToPhoneEnabled, forKey: .micToPhoneEnabled)
            try container.encode(cfg.phoneToPcEnabled, forKey: .phoneToPcEnabled)

        case let .shutter(active):
            try container.encode("shutter", forKey: .type)
            try container.encode(active, forKey: .active)

        case let .clientStatus(status):
            try container.encode("client_status", forKey: .type)
            try container.encode(status.audioCaptureActive, forKey: .audioCaptureActive)
            try container.encode(status.youtubeExcluded, forKey: .youtubeExcluded)
            try container.encode(status.lsposedConnected, forKey: .lsposedConnected)
            try container.encode(status.pipActive, forKey: .pipActive)
            try container.encode(status.targetApp, forKey: .targetApp)
        }
    }

    public func encodeToJSONData() throws -> Data {
        let encoder = JSONEncoder()
        return try encoder.encode(self)
    }

    public func encodeToJSONString() throws -> String {
        let data = try encodeToJSONData()
        guard let string = String(data: data, encoding: .utf8) else {
            throw BridgeProtocolError.invalidJSONEncoding
        }
        return string
    }

    public static func decode(from data: Data) throws -> BridgeControlMessage {
        let decoder = JSONDecoder()
        return try decoder.decode(BridgeControlMessage.self, from: data)
    }

    public static func decode(from jsonString: String) throws -> BridgeControlMessage {
        guard let data = jsonString.data(using: .utf8) else {
            throw BridgeProtocolError.invalidJSONEncoding
        }
        return try decode(from: data)
    }
}

// MARK: - Pairing QR Code URI Parser (Section 2)

/// Parses both MirrorBridge pairing formats:
/// - `mirrorbridge://connect?host=<lan_ip>&port=<port>&pin=<6_digit_pin>&web=http://<lan_ip>:<port>/?pin=<6_digit_pin>`
/// - `http://<lan_ip>:<port>/?pin=<6_digit_pin>` (and `https://`, `ws://`, `wss://`)
public struct PairingURI: Sendable, Equatable {
    public let host: String
    public let port: UInt16
    public let pin: String
    public let webURL: URL?

    public init(
        host: String,
        port: UInt16 = BridgeProtocolConstants.defaultPort,
        pin: String,
        webURL: URL? = nil
    ) {
        self.host = host
        self.port = port
        self.pin = pin
        self.webURL = webURL
    }

    /// Formats the authenticated WebSocket URL (`ws://<host>:<port>/ws`).
    public var websocketURL: URL? {
        Self.makeWebSocketURL(host: host, port: port)
    }

    /// Formats the desktop HTTP health endpoint (`http://<host>:<port>/health`).
    public var healthURL: URL? {
        let clean = Self.stripBrackets(from: host.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !clean.isEmpty else { return nil }
        if clean.contains(":") {
            return URL(string: "http://[\(clean)]:\(port)/health")
        }
        var components = URLComponents()
        components.scheme = "http"
        components.host = clean
        components.port = Int(port)
        components.path = "/health"
        return components.url
    }

    /// Constructs `ws://<host>:<port>/ws`, supporting IPv4, hostnames, and IPv6 literals.
    public static func makeWebSocketURL(host: String, port: UInt16) -> URL? {
        let clean = stripBrackets(from: host.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !clean.isEmpty else { return nil }
        if clean.contains(":") {
            return URL(string: "ws://[\(clean)]:\(port)/ws")
        }
        var components = URLComponents()
        components.scheme = "ws"
        components.host = clean
        components.port = Int(port)
        components.path = "/ws"
        return components.url
    }

    public static func parse(_ raw: String) throws -> PairingURI {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let components = URLComponents(string: trimmed) else {
            throw BridgeProtocolError.invalidPairingURI(raw)
        }

        let scheme = components.scheme?.lowercased() ?? ""
        let queryItems = Dictionary(
            (components.queryItems ?? []).compactMap { item -> (String, String)? in
                guard let value = item.value else { return nil }
                return (item.name.lowercased(), value)
            },
            uniquingKeysWith: { first, _ in first }
        )

        switch scheme {
        case "mirrorbridge":
            let webURL = queryItems["web"].flatMap { URL(string: $0) }
            var resolvedHost = queryItems["host"]?.trimmingCharacters(in: .whitespacesAndNewlines)
            if (resolvedHost ?? "").isEmpty,
               let authorityHost = components.host,
               authorityHost.lowercased() != "connect"
            {
                resolvedHost = authorityHost
            }

            // Fallback to embedded `web` URL if `host` query parameter was omitted.
            if (resolvedHost ?? "").isEmpty, let fallbackWeb = queryItems["web"] {
                return try parse(fallbackWeb)
            }

            guard let finalHost = resolvedHost, !finalHost.isEmpty else {
                throw BridgeProtocolError.invalidPairingURI(raw)
            }

            let portValue: UInt16
            if let portStr = queryItems["port"], !portStr.isEmpty {
                guard let parsed = UInt16(portStr), parsed > 0 else {
                    throw BridgeProtocolError.invalidPairingURI(raw)
                }
                portValue = parsed
            } else if let compPort = components.port, compPort > 0, compPort <= Int(UInt16.max) {
                portValue = UInt16(compPort)
            } else {
                portValue = BridgeProtocolConstants.defaultPort
            }

            let pinValue = (queryItems["pin"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            return PairingURI(
                host: stripBrackets(from: finalHost),
                port: portValue,
                pin: pinValue,
                webURL: webURL
            )

        case "http", "https", "ws", "wss":
            guard let hostPart = components.host, !hostPart.isEmpty else {
                throw BridgeProtocolError.invalidPairingURI(raw)
            }

            let portValue: UInt16
            if let compPort = components.port {
                guard compPort > 0, compPort <= Int(UInt16.max) else {
                    throw BridgeProtocolError.invalidPairingURI(raw)
                }
                portValue = UInt16(compPort)
            } else if scheme == "https" || scheme == "wss" {
                portValue = 443
            } else {
                portValue = BridgeProtocolConstants.defaultPort
            }

            let pinValue = (queryItems["pin"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let webURL: URL? = (scheme == "http" || scheme == "https") ? URL(string: trimmed) : nil
            return PairingURI(
                host: stripBrackets(from: hostPart),
                port: portValue,
                pin: pinValue,
                webURL: webURL
            )

        default:
            throw BridgeProtocolError.invalidPairingURI(raw)
        }
    }

    public func toMirrorBridgeURIString() -> String {
        var components = URLComponents()
        components.scheme = "mirrorbridge"
        components.host = "connect"
        var items = [
            URLQueryItem(name: "host", value: host),
            URLQueryItem(name: "port", value: String(port)),
            URLQueryItem(name: "pin", value: pin),
        ]
        if let webURL {
            items.append(URLQueryItem(name: "web", value: webURL.absoluteString))
        }
        components.queryItems = items
        return components.string ?? "mirrorbridge://connect?host=\(host)&port=\(port)&pin=\(pin)"
    }

    private static func stripBrackets(from host: String) -> String {
        if host.hasPrefix("[") && host.hasSuffix("]") && host.count >= 2 {
            return String(host.dropFirst().dropLast())
        }
        return host
    }
}
