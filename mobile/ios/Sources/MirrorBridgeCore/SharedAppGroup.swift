import Foundation

// MARK: - Shared App Group Constants

/// Shared identifiers and IPC paths used by both `MirrorBridge` (iOS app) and
/// `MirrorBridgeBroadcast` (ReplayKit Broadcast Upload Extension).
public enum MirrorBridgeAppGroup {
    /// Read from each target's Info.plist, because the identifiers are set per developer in
    /// `Config/Local.xcconfig` (Apple requires them to be unique across all accounts).
    public static let suiteName =
        Bundle.main.object(forInfoDictionaryKey: "MBAppGroup") as? String ?? "group.com.mirrorbridge.ios"
    /// Only meaningful in the main app, whose bundle ID is the prefix of the extension's.
    public static let broadcastExtensionBundleID =
        (Bundle.main.bundleIdentifier ?? "com.mirrorbridge.ios") + ".broadcast"

    /// Kept intentionally short so `<AppGroupContainer>/mb.sock` stays strictly under
    /// Darwin's 104-byte `sockaddr_un.sun_path` limit on physical iOS devices.
    public static let ipcSocketFileName = "mb.sock"

    public static let connectionConfigDefaultsKey = "mirrorbridge.shared.connectionConfig.v1"
    public static let broadcastStatusDefaultsKey = "mirrorbridge.shared.broadcastStatus.v1"

    public static let darwinBroadcastStartedNotification = "com.mirrorbridge.ios.broadcast.started"
    public static let darwinBroadcastStoppedNotification = "com.mirrorbridge.ios.broadcast.stopped"

    public static func sharedUserDefaults() -> UserDefaults? {
        UserDefaults(suiteName: suiteName)
    }

    public static func containerURL() -> URL? {
        #if canImport(Darwin)
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: suiteName)
        #else
        return nil
        #endif
    }

    public static func ipcSocketPath() -> String? {
        containerURL()?.appendingPathComponent(ipcSocketFileName).path
    }
}

// MARK: - Broadcast Transport Mode & Shared Config

public enum BroadcastTransportMode: String, Codable, Sendable, CaseIterable, Equatable {
    /// Streams directly from ReplayKit extension to the desktop host over WebSocket using
    /// saved App Group connection settings (`host`, `port`, `pin`).
    case directWebSocket
    /// Relays audio chunks through the main app's App Group Unix socket first (reusing the
    /// single authenticated WebSocket), automatically falling back to Direct WebSocket if the
    /// main app is suspended or unreachable.
    case appIPCWithDirectFallback

    public var displayTitle: String {
        switch self {
        case .directWebSocket:
            return "Direct Extension WebSocket"
        case .appIPCWithDirectFallback:
            return "App IPC Relay + Direct Fallback"
        }
    }
}

/// Connection credentials written by `MirrorBridgeApp` and read by `MirrorBridgeBroadcast`.
public struct SharedConnectionConfig: Codable, Sendable, Equatable {
    public let host: String
    public let port: UInt16
    public let pin: String
    public let deviceName: String
    public let transportMode: BroadcastTransportMode
    public let updatedAtMs: UInt64

    public init(
        host: String,
        port: UInt16,
        pin: String,
        deviceName: String,
        transportMode: BroadcastTransportMode = .directWebSocket,
        updatedAtMs: UInt64 = BridgeProtocolConstants.currentTimestampMs()
    ) {
        self.host = host
        self.port = port
        self.pin = pin
        self.deviceName = deviceName
        self.transportMode = transportMode
        self.updatedAtMs = updatedAtMs
    }

    public var websocketURL: URL? {
        PairingURI.makeWebSocketURL(host: host, port: port)
    }

    public func save(to defaults: UserDefaults? = MirrorBridgeAppGroup.sharedUserDefaults()) {
        guard let defaults else { return }
        if let encoded = try? JSONEncoder().encode(self) {
            defaults.set(encoded, forKey: MirrorBridgeAppGroup.connectionConfigDefaultsKey)
        }
    }

    public static func load(from defaults: UserDefaults? = MirrorBridgeAppGroup.sharedUserDefaults()) -> SharedConnectionConfig? {
        guard let defaults,
              let data = defaults.data(forKey: MirrorBridgeAppGroup.connectionConfigDefaultsKey)
        else {
            return nil
        }
        return try? JSONDecoder().decode(SharedConnectionConfig.self, from: data)
    }

    public static func clear(from defaults: UserDefaults? = MirrorBridgeAppGroup.sharedUserDefaults()) {
        defaults?.removeObject(forKey: MirrorBridgeAppGroup.connectionConfigDefaultsKey)
    }
}

/// Lightweight telemetry written by `MirrorBridgeBroadcast` so the main app UI reflects live state.
public struct SharedBroadcastStatus: Codable, Sendable, Equatable {
    public let isActive: Bool
    public let transport: String
    public let framesSent: UInt64
    public let lastError: String?
    public let updatedAtMs: UInt64

    public init(
        isActive: Bool,
        transport: String,
        framesSent: UInt64 = 0,
        lastError: String? = nil,
        updatedAtMs: UInt64 = BridgeProtocolConstants.currentTimestampMs()
    ) {
        self.isActive = isActive
        self.transport = transport
        self.framesSent = framesSent
        self.lastError = lastError
        self.updatedAtMs = updatedAtMs
    }

    public func save(to defaults: UserDefaults? = MirrorBridgeAppGroup.sharedUserDefaults()) {
        guard let defaults else { return }
        if let encoded = try? JSONEncoder().encode(self) {
            defaults.set(encoded, forKey: MirrorBridgeAppGroup.broadcastStatusDefaultsKey)
        }
    }

    public static func load(from defaults: UserDefaults? = MirrorBridgeAppGroup.sharedUserDefaults()) -> SharedBroadcastStatus? {
        guard let defaults,
              let data = defaults.data(forKey: MirrorBridgeAppGroup.broadcastStatusDefaultsKey)
        else {
            return nil
        }
        return try? JSONDecoder().decode(SharedBroadcastStatus.self, from: data)
    }
}

// MARK: - App Group Unix Socket Framing

/// Length-prefixed binary packet used over the local App Group Unix domain socket:
/// `[0..3: body_len (u32 LE)][4..N: BridgeBinaryFrame bytes]`.
public enum AppGroupIPCFrame {
    public static let lengthPrefixSize = 4
    public static let maxFrameBytes = 256 * 1024

    public static func encode(_ frame: BridgeBinaryFrame) -> Data {
        let body = frame.encode()
        let len = UInt32(body.count)
        var packet = Data(capacity: lengthPrefixSize + body.count)
        packet.append(UInt8(len & 0xFF))
        packet.append(UInt8((len >> 8) & 0xFF))
        packet.append(UInt8((len >> 16) & 0xFF))
        packet.append(UInt8((len >> 24) & 0xFF))
        packet.append(body)
        return packet
    }

    /// Stateful byte-stream decoder for App Group Unix socket `read()` chunks.
    public final class StreamDecoder {
        private var buffer = Data()

        public init() {}

        public func reset() {
            buffer.removeAll(keepingCapacity: true)
        }

        public func append(_ chunk: Data) throws -> [BridgeBinaryFrame] {
            buffer.append(chunk)
            var frames = [BridgeBinaryFrame]()

            while buffer.count >= AppGroupIPCFrame.lengthPrefixSize {
                let bodyLen: Int = buffer.withUnsafeBytes { raw in
                    let b0 = UInt32(raw[0])
                    let b1 = UInt32(raw[1])
                    let b2 = UInt32(raw[2])
                    let b3 = UInt32(raw[3])
                    return Int(b0 | (b1 << 8) | (b2 << 16) | (b3 << 24))
                }

                guard bodyLen >= BridgeProtocolConstants.binaryHeaderSize,
                      bodyLen <= AppGroupIPCFrame.maxFrameBytes
                else {
                    buffer.removeAll(keepingCapacity: true)
                    throw BridgeProtocolError.frameTooShort(
                        actual: bodyLen,
                        expectedMinimum: BridgeProtocolConstants.binaryHeaderSize
                    )
                }

                let totalPacketSize = AppGroupIPCFrame.lengthPrefixSize + bodyLen
                guard buffer.count >= totalPacketSize else {
                    break
                }

                let bodyStart = buffer.index(buffer.startIndex, offsetBy: AppGroupIPCFrame.lengthPrefixSize)
                let bodyEnd = buffer.index(bodyStart, offsetBy: bodyLen)
                let bodyData = Data(buffer[bodyStart..<bodyEnd])
                buffer.removeSubrange(buffer.startIndex..<bodyEnd)

                let decoded = try BridgeBinaryFrame.decode(bodyData)
                frames.append(decoded)
            }

            return frames
        }
    }
}
