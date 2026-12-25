import Foundation
import UIKit
import Darwin
import MirrorBridgeCore

/// High-level connection lifecycle state for `BridgeClient`.
public enum BridgeConnectionState: Equatable, Sendable {
    case disconnected
    case connecting
    case authenticating
    case connected(hostName: String, hostOS: String, sessionId: String)
    case error(String)

    public var isConnected: Bool {
        if case .connected = self { return true }
        return false
    }

    public var isBusy: Bool {
        switch self {
        case .connecting, .authenticating:
            return true
        default:
            return false
        }
    }

    public var connectedHostName: String? {
        if case let .connected(hostName, _, _) = self { return hostName }
        return nil
    }
}

/// Manages the authenticated WebSocket connection (`URLSessionWebSocketTask`) to the MirrorBridge
/// desktop server, decodes incoming `0x01` JPEG frames & `0x02` PC mic audio, sends `0x03` Phone AI
/// audio, tracks latency/FPS, and hosts the shared App Group Unix/Darwin IPC listener for the
/// ReplayKit Broadcast Upload Extension.
@MainActor
public final class BridgeClient: ObservableObject {
    // MARK: - Published UI State

    @Published public private(set) var state: BridgeConnectionState = .disconnected
    @Published public private(set) var streamConfig: StreamConfig = .default
    @Published public private(set) var currentFrame: UIImage?
    @Published public private(set) var isShutterActive: Bool = false
    @Published public private(set) var latencyMs: Int?
    @Published public private(set) var currentFPS: Double = 0.0
    @Published public private(set) var receivedVideoFrames: UInt64 = 0
    @Published public private(set) var sentAudioFrames: UInt64 = 0
    @Published public private(set) var isReplayKitActive: Bool = false
    @Published public private(set) var replayKitTransportLabel: String = "Idle"

    // MARK: - Persisted Pairing Inputs

    @Published public var host: String {
        didSet { persistInputs() }
    }
    @Published public var port: String {
        didSet { persistInputs() }
    }
    @Published public var pin: String {
        didSet { persistInputs() }
    }
    @Published public var targetApp: String {
        didSet {
            UserDefaults.standard.set(targetApp, forKey: DefaultsKeys.targetApp)
            if state.isConnected {
                sendClientStatus()
            }
        }
    }
    @Published public var broadcastTransportMode: BroadcastTransportMode {
        didSet {
            UserDefaults.standard.set(broadcastTransportMode.rawValue, forKey: DefaultsKeys.transportMode)
            syncSharedAppGroupConfig()
        }
    }

    /// Invoked on the main actor when a `0x02` (`AUDIO_PC_MIC`) 16 kHz mono PCM16LE frame arrives.
    public var onIncomingAudioPCMic: ((Data) -> Void)?

    // MARK: - Private Internals

    private enum DefaultsKeys {
        static let host = "mirrorbridge.ios.lastHost"
        static let port = "mirrorbridge.ios.lastPort"
        static let pin = "mirrorbridge.ios.lastPin"
        static let targetApp = "mirrorbridge.ios.targetApp"
        static let transportMode = "mirrorbridge.ios.broadcastTransportMode"
    }

    private let fastSender = ThreadSafeSocketSender()
    private let resourceBox = ClientResourceBox()
    private var webSocketTask: URLSessionWebSocketTask?
    private var delegateProxy: WebSocketDelegateProxy?
    private var receiveTask: Task<Void, Never>?
    private var heartbeatTask: Task<Void, Never>?
    private var reconnectTask: Task<Void, Never>?
    private var decodeTask: Task<Void, Never>?
    private var isDecodingVideoFrame = false
    private var userInitiatedDisconnect = false
    private var lastReceivedAt = Date()
    private var reconnectAttempt = 0
    private var fpsWindowStart = Date()
    private var fpsWindowFrames = 0

    public init() {
        let defaults = UserDefaults.standard
        self.host = defaults.string(forKey: DefaultsKeys.host) ?? ""
        self.port = defaults.string(forKey: DefaultsKeys.port) ?? String(BridgeProtocolConstants.defaultPort)
        self.pin = defaults.string(forKey: DefaultsKeys.pin) ?? ""
        self.targetApp = defaults.string(forKey: DefaultsKeys.targetApp) ?? "gemini"
        if let rawMode = defaults.string(forKey: DefaultsKeys.transportMode),
           let parsedMode = BroadcastTransportMode(rawValue: rawMode)
        {
            self.broadcastTransportMode = parsedMode
        } else {
            // Works even when this app is closed or not connected; the relay needs both.
            self.broadcastTransportMode = .directWebSocket
        }

        startAppGroupIPCAndDarwinObservers()
        resourceBox.foregroundObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, !self.userInitiatedDisconnect else { return }
                if self.reconnectTask != nil ||
                    (self.state.isConnected && Date().timeIntervalSince(self.lastReceivedAt) > 14) {
                    self.connect()
                }
            }
        }
    }

    // MARK: - Pairing & Connection Control

    /// Populates host/port/PIN from a scanned QR code or `mirrorbridge://` deep link.
    public func applyPairingURI(_ uri: PairingURI, autoConnect: Bool = true) {
        self.host = uri.host
        self.port = String(uri.port)
        if !uri.pin.isEmpty {
            self.pin = uri.pin
        }
        syncSharedAppGroupConfig()

        if autoConnect && !self.host.isEmpty && !self.pin.isEmpty {
            connect()
        }
    }

    public func connect() {
        let trimmedHost = host.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedPin = pin.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedHost.isEmpty else {
            state = .error("Enter the desktop PC IP address or select a discovered PC.")
            return
        }
        guard let parsedPort = UInt16(port.trimmingCharacters(in: .whitespacesAndNewlines)), parsedPort > 0 else {
            state = .error("Port must be a number between 1 and 65535.")
            return
        }
        guard !trimmedPin.isEmpty else {
            state = .error("Enter the 6-digit pairing PIN shown on your PC.")
            return
        }
        guard let wsURL = PairingURI.makeWebSocketURL(host: trimmedHost, port: parsedPort) else {
            state = .error("Invalid WebSocket address for host '\(trimmedHost)'.")
            return
        }

        syncSharedAppGroupConfig()
        reconnectTask?.cancel()
        reconnectTask = nil
        tearDownSocket(clearError: true)

        userInitiatedDisconnect = false
        reconnectAttempt = 0
        state = .connecting
        currentFrame = nil
        latencyMs = nil
        currentFPS = 0
        fpsWindowStart = Date()
        fpsWindowFrames = 0

        openWebSocket(url: wsURL, pin: trimmedPin)
    }

    public func disconnect() {
        userInitiatedDisconnect = true
        reconnectTask?.cancel()
        reconnectTask = nil
        tearDownSocket(clearError: false)
        state = .disconnected
        currentFrame = nil
        isShutterActive = false
        latencyMs = nil
        currentFPS = 0
    }

    /// Thread-safe fast path to transmit `0x03` (`AUDIO_PHONE_AI`) 16 kHz mono PCM16LE frames to the PC.
    /// Safe to invoke directly from the `AudioEngine` render tap or the App Group IPC thread.
    public nonisolated func sendPhoneAIAudio(
        _ pcm16LEData: Data,
        timestampMs: UInt64 = BridgeProtocolConstants.currentTimestampMs()
    ) {
        guard !pcm16LEData.isEmpty else { return }
        let encoded = BridgeBinaryFrame.encode(
            type: .audioPhoneAI,
            timestampMs: timestampMs,
            payload: pcm16LEData
        )
        if fastSender.sendBinary(encoded) {
            Task { @MainActor [weak self] in
                self?.sentAudioFrames &+= 1
            }
        }
    }

    /// Sends a `client_status` control message to update the desktop HUD.
    public func sendClientStatus(audioCaptureActive: Bool? = nil) {
        guard state.isConnected else { return }
        let status = ClientStatusMessage(
            audioCaptureActive: audioCaptureActive ?? isReplayKitActive,
            youtubeExcluded: false,
            lsposedConnected: false,
            pipActive: false,
            targetApp: targetApp
        )
        sendControlMessage(.clientStatus(status))
    }

    /// Writes the latest host/port/PIN into the shared App Group so ReplayKit Broadcast Extension
    /// can always connect directly or via IPC.
    public func syncSharedAppGroupConfig() {
        let trimmedHost = host.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedPin = pin.trimmingCharacters(in: .whitespacesAndNewlines)
        let parsedPort = UInt16(port.trimmingCharacters(in: .whitespacesAndNewlines)) ?? BridgeProtocolConstants.defaultPort
        guard !trimmedHost.isEmpty else { return }

        let config = SharedConnectionConfig(
            host: trimmedHost,
            port: parsedPort,
            pin: trimmedPin,
            deviceName: UIDevice.current.name,
            transportMode: broadcastTransportMode
        )
        config.save()
    }

    // MARK: - WebSocket Session Mechanics

    private func openWebSocket(url: URL, pin: String) {
        let proxy = WebSocketDelegateProxy(
            onOpen: { [weak self] openedTask in
                Task { @MainActor [weak self] in
                    guard let self, self.webSocketTask === openedTask else { return }
                    if case .connecting = self.state {
                        self.state = .authenticating
                    }
                    self.sendHelloHandshake(pin: pin)
                }
            },
            onClose: { [weak self] closedTask, closeCode, reason in
                Task { @MainActor [weak self] in
                    guard let self, self.webSocketTask === closedTask else { return }
                    self.handleSocketClose(closeCode: closeCode, reason: reason)
                }
            },
            onFailure: { [weak self] failedTask, error in
                Task { @MainActor [weak self] in
                    guard let self, self.webSocketTask === failedTask else { return }
                    self.handleTransportError(error)
                }
            }
        )

        let sessionConfig = URLSessionConfiguration.default
        sessionConfig.waitsForConnectivity = false
        sessionConfig.timeoutIntervalForRequest = 10

        let session = URLSession(configuration: sessionConfig, delegate: proxy, delegateQueue: nil)
        let task = session.webSocketTask(with: url)
        task.maximumMessageSize = 16 * 1024 * 1024 // 16 MB max JPEG frame

        self.delegateProxy = proxy
        self.resourceBox.setURLSession(session)
        self.webSocketTask = task
        self.fastSender.update(task: task, allowed: false)

        task.resume()
        startReceiveLoop(for: task)
    }

    private func sendHelloHandshake(pin: String) {
        let hello = HelloMessage(
            pin: pin,
            deviceName: UIDevice.current.name,
            platform: .ios,
            capabilities: .iosCompanion
        )
        sendControlMessage(.hello(hello))
    }

    private func sendControlMessage(_ message: BridgeControlMessage) {
        guard let task = webSocketTask else { return }
        do {
            let json = try message.encodeToJSONString()
            task.send(.string(json)) { [weak self] error in
                guard let error else { return }
                Task { @MainActor [weak self] in
                    guard let self, self.webSocketTask === task else { return }
                    self.handleTransportError(error)
                }
            }
        } catch {
            // Encoding errors are prevented by strongly typed models.
        }
    }

    private func startReceiveLoop(for task: URLSessionWebSocketTask) {
        receiveTask?.cancel()
        receiveTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    let message = try await task.receive()
                    guard let self, self.webSocketTask === task else { return }
                    self.handleWebSocketMessage(message)
                } catch {
                    guard let self, self.webSocketTask === task else { return }
                    if !Task.isCancelled {
                        self.handleTransportError(error)
                    }
                    return
                }
            }
        }
    }

    private func handleWebSocketMessage(_ message: URLSessionWebSocketTask.Message) {
        lastReceivedAt = Date()
        switch message {
        case let .string(text):
            handleControlText(text)
        case let .data(data):
            handleBinaryData(data)
        @unknown default:
            break
        }
    }

    private func handleControlText(_ text: String) {
        do {
            let control = try BridgeControlMessage.decode(from: text)
            switch control {
            case let .authOk(ok):
                reconnectAttempt = 0
                state = .connected(hostName: ok.hostName, hostOS: ok.hostOS, sessionId: ok.sessionId)
                applyStreamConfig(ok.config)
                fastSender.update(task: webSocketTask, allowed: ok.config.phoneToPcEnabled)
                startHeartbeatLoop()
                sendClientStatus()

            case let .authErr(err):
                userInitiatedDisconnect = true
                tearDownSocket(clearError: false)
                currentFrame = nil
                state = .error(err.reason == "invalid_pin"
                    ? "The PIN has changed. Scan the QR code on your computer again."
                    : "The computer refused the connection: \(err.reason)")

            case let .ping(tsMs):
                sendControlMessage(.pong(tsMs: tsMs))

            case let .pong(tsMs):
                let now = BridgeProtocolConstants.currentTimestampMs()
                if now >= tsMs {
                    latencyMs = Int(now - tsMs)
                }

            case let .config(cfg):
                applyStreamConfig(cfg)

            case let .shutter(active):
                isShutterActive = active
                streamConfig.shutterActive = active
                if active {
                    // Protocol requirement (Section 3.6): immediately clear displayed PC frame.
                    currentFrame = nil
                }

            case .hello, .clientStatus:
                break
            }
        } catch {
            // Ignore malformed or future control frames gracefully.
        }
    }

    private func applyStreamConfig(_ config: StreamConfig) {
        streamConfig = config
        isShutterActive = config.shutterActive
        if config.shutterActive {
            currentFrame = nil
        }
        fastSender.update(task: webSocketTask, allowed: state.isConnected && config.phoneToPcEnabled)
    }

    private func handleBinaryData(_ data: Data) {
        guard let frame = try? BridgeBinaryFrame.decode(data) else { return }

        switch frame.type {
        case .videoJPEG:
            guard !isShutterActive else { return }
            decodeVideoFrame(frame.payload)

        case .audioPCMic:
            if streamConfig.micToPhoneEnabled {
                onIncomingAudioPCMic?(frame.payload)
            }

        case .audioPhoneAI:
            break
        }
    }

    private func decodeVideoFrame(_ jpegData: Data) {
        // Drop stale frames if a decode is already in flight to stay low-latency.
        guard !isDecodingVideoFrame else { return }
        isDecodingVideoFrame = true

        decodeTask = Task.detached(priority: .userInitiated) { [weak self] in
            let decoded = UIImage(data: jpegData)
            await MainActor.run { [weak self] in
                guard let self else { return }
                self.isDecodingVideoFrame = false
                guard !self.isShutterActive, let decoded else { return }
                self.currentFrame = decoded
                self.receivedVideoFrames &+= 1
                self.updateFPSCounter()
            }
        }
    }

    private func updateFPSCounter() {
        fpsWindowFrames += 1
        let now = Date()
        let elapsed = now.timeIntervalSince(fpsWindowStart)
        if elapsed >= 1.0 {
            currentFPS = Double(fpsWindowFrames) / elapsed
            fpsWindowFrames = 0
            fpsWindowStart = now
        }
    }

    private func startHeartbeatLoop() {
        heartbeatTask?.cancel()
        heartbeatTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                guard let self, !Task.isCancelled, self.state.isConnected else { return }
                let now = BridgeProtocolConstants.currentTimestampMs()
                if Date().timeIntervalSince(self.lastReceivedAt) > 14 {
                    self.scheduleReconnect(reason: "Connection timed out")
                    return
                }
                self.sendControlMessage(.ping(tsMs: now))
                self.refreshReplayKitStatusFromAppGroup()
            }
        }
    }

    private func handleSocketClose(closeCode: URLSessionWebSocketTask.CloseCode, reason: String?) {
        if closeCode.rawValue == BridgeProtocolConstants.authErrorCloseCode {
            userInitiatedDisconnect = true
            tearDownSocket(clearError: false)
            currentFrame = nil
            state = .error("The PIN has changed. Scan the QR code on your computer again.")
            return
        }

        guard !userInitiatedDisconnect else { return }
        let msg = reason?.isEmpty == false ? reason! : "Disconnected from PC (code \(closeCode.rawValue))."
        scheduleReconnect(reason: msg)
    }

    private func handleTransportError(_ error: Error) {
        guard !userInitiatedDisconnect else { return }
        if case .error = state { return }
        scheduleReconnect(reason: error.localizedDescription)
    }

    private func scheduleReconnect(reason: String) {
        tearDownSocket(clearError: false)
        currentFrame = nil
        latencyMs = nil
        currentFPS = 0

        reconnectAttempt += 1
        let delaySeconds = min(8, 1 << min(reconnectAttempt - 1, 3))
        state = .error("\(reason) — retrying in \(delaySeconds)s...")

        let trimmedHost = host.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedPin = pin.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parsedPort = UInt16(port.trimmingCharacters(in: .whitespacesAndNewlines)),
              let wsURL = PairingURI.makeWebSocketURL(host: trimmedHost, port: parsedPort),
              !trimmedPin.isEmpty
        else {
            return
        }

        reconnectTask?.cancel()
        reconnectTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(delaySeconds) * 1_000_000_000)
            guard let self, !Task.isCancelled, !self.userInitiatedDisconnect else { return }
            self.reconnectTask = nil
            self.state = .connecting
            self.openWebSocket(url: wsURL, pin: trimmedPin)
        }
    }

    private func tearDownSocket(clearError: Bool) {
        receiveTask?.cancel()
        receiveTask = nil
        heartbeatTask?.cancel()
        heartbeatTask = nil
        decodeTask?.cancel()
        decodeTask = nil
        isDecodingVideoFrame = false

        fastSender.update(task: nil, allowed: false)
        webSocketTask?.cancel(with: .goingAway, reason: nil)
        webSocketTask = nil
        resourceBox.setURLSession(nil)
        delegateProxy = nil

        if clearError {
            state = .disconnected
        }
    }

    private func persistInputs() {
        let defaults = UserDefaults.standard
        defaults.set(host, forKey: DefaultsKeys.host)
        defaults.set(port, forKey: DefaultsKeys.port)
        defaults.set(pin, forKey: DefaultsKeys.pin)
    }

    // MARK: - App Group Unix Socket IPC + Darwin Notifications

    private func startAppGroupIPCAndDarwinObservers() {
        if let socketPath = MirrorBridgeAppGroup.ipcSocketPath() {
            let server = AppGroupAudioIPCServer(
                socketPath: socketPath,
                onClientStateChanged: { [weak self] connected in
                    Task { @MainActor [weak self] in
                        guard let self else { return }
                        if connected {
                            self.isReplayKitActive = true
                            self.replayKitTransportLabel = "App IPC Relay"
                            self.sendClientStatus(audioCaptureActive: true)
                        } else {
                            self.refreshReplayKitStatusFromAppGroup()
                        }
                    }
                },
                onFrameReceived: { [weak self] frame in
                    guard let self, frame.type == .audioPhoneAI else { return }
                    self.sendPhoneAIAudio(frame.payload, timestampMs: frame.timestampMs)
                }
            )
            server.start()
            self.resourceBox.setIPCServer(server)
        }

        let observer = DarwinBroadcastObserver(
            onStarted: { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    self.isReplayKitActive = true
                    self.refreshReplayKitStatusFromAppGroup()
                    self.sendClientStatus(audioCaptureActive: true)
                }
            },
            onStopped: { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    self.isReplayKitActive = false
                    self.replayKitTransportLabel = "Idle"
                    self.sendClientStatus(audioCaptureActive: false)
                }
            }
        )
        observer.start()
        self.resourceBox.setDarwinObserver(observer)
        refreshReplayKitStatusFromAppGroup()
    }

    public func refreshReplayKitStatusFromAppGroup() {
        guard let status = SharedBroadcastStatus.load() else { return }
        let now = BridgeProtocolConstants.currentTimestampMs()
        let isFresh = now >= status.updatedAtMs ? (now - status.updatedAtMs) < 15_000 : true
        if status.isActive && isFresh {
            isReplayKitActive = true
            switch status.transport {
            case "ipc":
                replayKitTransportLabel = "App IPC Relay"
            case "direct_ws":
                replayKitTransportLabel = "Direct Extension WS"
            default:
                replayKitTransportLabel = "ReplayKit Live"
            }
        } else if !status.isActive {
            isReplayKitActive = false
            replayKitTransportLabel = "Idle"
        }
    }
}

// MARK: - Thread-Safe Fast Binary Sender

private final class ClientResourceBox: @unchecked Sendable {
    private let lock = NSLock()
    private var urlSession: URLSession?
    private var ipcServer: AppGroupAudioIPCServer?
    private var darwinObserver: DarwinBroadcastObserver?
    var foregroundObserver: NSObjectProtocol?

    func setURLSession(_ session: URLSession?) {
        lock.lock()
        let old = urlSession
        urlSession = session
        lock.unlock()
        old?.invalidateAndCancel()
    }

    func setIPCServer(_ server: AppGroupAudioIPCServer?) {
        lock.lock()
        let old = ipcServer
        ipcServer = server
        lock.unlock()
        old?.stop()
    }

    func setDarwinObserver(_ observer: DarwinBroadcastObserver?) {
        lock.lock()
        let old = darwinObserver
        darwinObserver = observer
        lock.unlock()
        old?.stop()
    }

    deinit {
        if let foregroundObserver {
            NotificationCenter.default.removeObserver(foregroundObserver)
        }
        setIPCServer(nil)
        setDarwinObserver(nil)
        setURLSession(nil)
    }
}

private final class ThreadSafeSocketSender: @unchecked Sendable {
    private let lock = NSLock()
    private var task: URLSessionWebSocketTask?
    private var allowed = false

    func update(task: URLSessionWebSocketTask?, allowed: Bool) {
        lock.lock()
        self.task = task
        self.allowed = allowed
        lock.unlock()
    }

    func sendBinary(_ data: Data) -> Bool {
        lock.lock()
        let activeTask = allowed ? task : nil
        lock.unlock()

        guard let activeTask else { return false }
        activeTask.send(.data(data)) { _ in }
        return true
    }
}

// MARK: - URLSessionWebSocketDelegate Proxy

private final class WebSocketDelegateProxy: NSObject, URLSessionWebSocketDelegate, @unchecked Sendable {
    private let onOpen: @Sendable (URLSessionWebSocketTask) -> Void
    private let onClose: @Sendable (URLSessionWebSocketTask, URLSessionWebSocketTask.CloseCode, String?) -> Void
    private let onFailure: @Sendable (URLSessionTask, Error) -> Void

    init(
        onOpen: @escaping @Sendable (URLSessionWebSocketTask) -> Void,
        onClose: @escaping @Sendable (URLSessionWebSocketTask, URLSessionWebSocketTask.CloseCode, String?) -> Void,
        onFailure: @escaping @Sendable (URLSessionTask, Error) -> Void
    ) {
        self.onOpen = onOpen
        self.onClose = onClose
        self.onFailure = onFailure
    }

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didOpenWithProtocol protocol: String?
    ) {
        onOpen(webSocketTask)
    }

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didCloseWith closeCode: URLSessionWebSocketTask.CloseCode,
        reason: Data?
    ) {
        let reasonText = reason.flatMap { String(data: $0, encoding: .utf8) }
        onClose(webSocketTask, closeCode, reasonText)
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: Error?
    ) {
        if let error {
            onFailure(task, error)
        }
    }
}

// MARK: - Shared App Group Unix Domain Socket Server

/// Accepts length-prefixed `AppGroupIPCFrame` audio chunks from `MirrorBridgeBroadcast`
/// over a local POSIX `AF_UNIX` stream socket stored inside the shared App Group container.
private final class AppGroupAudioIPCServer: @unchecked Sendable {
    private let socketPath: String
    private let onClientStateChanged: @Sendable (Bool) -> Void
    private let onFrameReceived: @Sendable (BridgeBinaryFrame) -> Void
    private let queue = DispatchQueue(label: "com.mirrorbridge.ios.ipc.server", qos: .userInteractive)

    private let lock = NSLock()
    private var serverFD: Int32 = -1
    private var activeClientFD: Int32 = -1
    private var isStopped = false

    init(
        socketPath: String,
        onClientStateChanged: @escaping @Sendable (Bool) -> Void,
        onFrameReceived: @escaping @Sendable (BridgeBinaryFrame) -> Void
    ) {
        self.socketPath = socketPath
        self.onClientStateChanged = onClientStateChanged
        self.onFrameReceived = onFrameReceived
    }

    func start() {
        queue.async { [weak self] in
            self?.runAcceptLoop()
        }
    }

    func stop() {
        lock.lock()
        isStopped = true
        let sfd = serverFD
        let cfd = activeClientFD
        serverFD = -1
        activeClientFD = -1
        lock.unlock()

        if cfd >= 0 {
            Darwin.shutdown(cfd, SHUT_RDWR)
            Darwin.close(cfd)
        }
        if sfd >= 0 {
            Darwin.shutdown(sfd, SHUT_RDWR)
            Darwin.close(sfd)
        }
        Darwin.unlink(socketPath)
    }

    private func runAcceptLoop() {
        var addr = sockaddr_un()
        let maxPathLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard socketPath.utf8.count < maxPathLen else {
            return
        }

        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return }

        var one: Int32 = 1
        Darwin.setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, socklen_t(MemoryLayout<Int32>.size))
        Darwin.unlink(socketPath)

        addr.sun_family = sa_family_t(AF_UNIX)
        addr.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        _ = withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: maxPathLen) { dest in
                socketPath.withCString { src in
                    strncpy(dest, src, maxPathLen - 1)
                }
            }
        }

        let bindStatus: Int32 = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.bind(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard bindStatus == 0, Darwin.listen(fd, 4) == 0 else {
            Darwin.close(fd)
            return
        }

        lock.lock()
        if isStopped {
            lock.unlock()
            Darwin.close(fd)
            return
        }
        serverFD = fd
        lock.unlock()

        var readBuffer = [UInt8](repeating: 0, count: 8192)

        while !checkStopped() {
            let clientFD = Darwin.accept(fd, nil, nil)
            if clientFD < 0 {
                if checkStopped() { break }
                continue
            }

            var noSigPipe: Int32 = 1
            Darwin.setsockopt(clientFD, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))

            lock.lock()
            activeClientFD = clientFD
            lock.unlock()
            onClientStateChanged(true)

            let decoder = AppGroupIPCFrame.StreamDecoder()
            while !checkStopped() {
                let bytesRead = readBuffer.withUnsafeMutableBytes { buf -> Int in
                    guard let base = buf.baseAddress else { return -1 }
                    return Darwin.read(clientFD, base, buf.count)
                }
                if bytesRead <= 0 {
                    break
                }
                let chunk = Data(readBuffer[0..<bytesRead])
                do {
                    let frames = try decoder.append(chunk)
                    for frame in frames {
                        onFrameReceived(frame)
                    }
                } catch {
                    break
                }
            }

            Darwin.close(clientFD)
            lock.lock()
            if activeClientFD == clientFD {
                activeClientFD = -1
            }
            lock.unlock()
            onClientStateChanged(false)
        }
    }

    private func checkStopped() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return isStopped
    }
}

// MARK: - Darwin Notification Observer (Broadcast Extension <-> App)

private final class DarwinBroadcastObserver: @unchecked Sendable {
    private let onStarted: @Sendable () -> Void
    private let onStopped: @Sendable () -> Void
    private var isRegistered = false

    init(
        onStarted: @escaping @Sendable () -> Void,
        onStopped: @escaping @Sendable () -> Void
    ) {
        self.onStarted = onStarted
        self.onStopped = onStopped
    }

    deinit {
        stop()
    }

    func start() {
        guard !isRegistered else { return }
        let center = CFNotificationCenterGetDarwinNotifyCenter()
        let observerPtr = Unmanaged.passUnretained(self).toOpaque()

        let callback: CFNotificationCallback = { _, observer, name, _, _ in
            guard let observer, let rawName = name?.rawValue as String? else { return }
            let instance = Unmanaged<DarwinBroadcastObserver>.fromOpaque(observer).takeUnretainedValue()
            if rawName == MirrorBridgeAppGroup.darwinBroadcastStartedNotification {
                instance.onStarted()
            } else if rawName == MirrorBridgeAppGroup.darwinBroadcastStoppedNotification {
                instance.onStopped()
            }
        }

        CFNotificationCenterAddObserver(
            center,
            observerPtr,
            callback,
            MirrorBridgeAppGroup.darwinBroadcastStartedNotification as CFString,
            nil,
            .deliverImmediately
        )
        CFNotificationCenterAddObserver(
            center,
            observerPtr,
            callback,
            MirrorBridgeAppGroup.darwinBroadcastStoppedNotification as CFString,
            nil,
            .deliverImmediately
        )
        isRegistered = true
    }

    func stop() {
        guard isRegistered else { return }
        let center = CFNotificationCenterGetDarwinNotifyCenter()
        let observerPtr = Unmanaged.passUnretained(self).toOpaque()
        CFNotificationCenterRemoveEveryObserver(center, observerPtr)
        isRegistered = false
    }
}
