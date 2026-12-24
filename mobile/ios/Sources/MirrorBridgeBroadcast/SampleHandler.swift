import ReplayKit
import CoreMedia
import AudioToolbox
import Foundation
import Darwin
import MirrorBridgeCore

/// ReplayKit Broadcast Upload Extension that captures system/AI app playback audio
/// (`RPSampleBufferType.audioApp` — e.g. Gemini Live / ChatGPT Voice output), converts it to
/// MirrorBridge's canonical 16 kHz mono signed 16-bit LE PCM format via `PcmAudioConverter`,
/// and streams `0x03` (`AUDIO_PHONE_AI`) binary frames directly to the MirrorBridge desktop host
/// (or via App Group Unix IPC relay with automatic direct WebSocket fallback).
final class SampleHandler: RPBroadcastSampleHandler, @unchecked Sendable {
    private let audioQueue = DispatchQueue(label: "com.mirrorbridge.ios.broadcast.audio", qos: .userInteractive)
    private let resampler = StreamingPcmResampler(
        targetSampleRate: Double(BridgeProtocolConstants.audioSampleRate),
        frameSamples: BridgeProtocolConstants.audioFrame20msSamples
    )
    private var transport: BroadcastAudioTransport?
    private var isPaused = false
    private var framesSent: UInt64 = 0
    private var lastStatusWriteMs: UInt64 = 0

    // MARK: - RPBroadcastSampleHandler Lifecycle

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        guard let config = SharedConnectionConfig.load(),
              !config.host.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !config.pin.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            let error = NSError(
                domain: "com.mirrorbridge.ios.broadcast",
                code: 1001,
                userInfo: [
                    NSLocalizedDescriptionKey: "Open MirrorBridge and pair with your PC before starting Audio Broadcast."
                ]
            )
            SharedBroadcastStatus(
                isActive: false,
                transport: "idle",
                framesSent: 0,
                lastError: error.localizedDescription
            ).save()
            finishBroadcastWithError(error)
            return
        }

        let initialTransportTag: String = audioQueue.sync {
            isPaused = false
            framesSent = 0
            lastStatusWriteMs = 0
            resampler.reset()

            let newTransport = BroadcastAudioTransport(config: config) { [weak self] authError in
                self?.finishBroadcastWithError(
                    NSError(
                        domain: "com.mirrorbridge.ios.broadcast",
                        code: 4001,
                        userInfo: [NSLocalizedDescriptionKey: "MirrorBridge authentication failed: \(authError)"]
                    )
                )
            }
            newTransport.start()
            self.transport = newTransport
            return newTransport.activeTransportTag
        }

        postDarwinNotification(MirrorBridgeAppGroup.darwinBroadcastStartedNotification)
        SharedBroadcastStatus(
            isActive: true,
            transport: initialTransportTag,
            framesSent: 0
        ).save()
    }

    override func broadcastPaused() {
        audioQueue.async { [weak self] in
            self?.isPaused = true
        }
    }

    override func broadcastResumed() {
        audioQueue.async { [weak self] in
            self?.isPaused = false
        }
    }

    override func broadcastFinished() {
        audioQueue.sync {
            if let tail = resampler.flush(padToFrame: false), !tail.isEmpty {
                transport?.sendAudioChunk(tail, timestampMs: BridgeProtocolConstants.currentTimestampMs())
                framesSent &+= 1
            }
            let total = framesSent
            transport?.stop()
            transport = nil
            resampler.reset()

            SharedBroadcastStatus(
                isActive: false,
                transport: "idle",
                framesSent: total
            ).save()
        }

        postDarwinNotification(MirrorBridgeAppGroup.darwinBroadcastStoppedNotification)
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
        switch sampleBufferType {
        case .audioApp:
            extractAndDispatchAudio(from: sampleBuffer)
        case .audioMic:
            // Intentionally ignored so desktop microphone audio is not echoed back to PC.
            break
        case .video:
            // Screen video is discarded here to stay well below ReplayKit's ~50 MB memory cap.
            break
        @unknown default:
            break
        }
    }

    // MARK: - CMSampleBuffer Linear PCM Extraction

    private func extractAndDispatchAudio(from sampleBuffer: CMSampleBuffer) {
        guard CMSampleBufferDataIsReady(sampleBuffer),
              let formatDescription = CMSampleBufferGetFormatDescription(sampleBuffer),
              let asbdPtr = CMAudioFormatDescriptionGetStreamBasicDescription(formatDescription)
        else {
            return
        }

        let asbd = asbdPtr.pointee
        guard asbd.mFormatID == kAudioFormatLinearPCM,
              asbd.mSampleRate > 0,
              asbd.mChannelsPerFrame > 0
        else {
            return
        }

        let isFloat = (asbd.mFormatFlags & kAudioFormatFlagIsFloat) != 0
        let isBigEndian = (asbd.mFormatFlags & kAudioFormatFlagIsBigEndian) != 0
        let isNonInterleaved = (asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0

        let sampleFormat: PcmAudioConverter.SampleFormat
        if isFloat && asbd.mBitsPerChannel == 32 {
            sampleFormat = .float32(bigEndian: isBigEndian)
        } else if !isFloat && asbd.mBitsPerChannel == 16 {
            sampleFormat = .int16(bigEndian: isBigEndian)
        } else if !isFloat && asbd.mBitsPerChannel == 32 {
            sampleFormat = .int32(bigEndian: isBigEndian)
        } else {
            return
        }

        var bufferListSizeNeeded = 0
        var status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: &bufferListSizeNeeded,
            bufferListOut: nil,
            bufferListSize: 0,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: 0,
            blockBufferOut: nil
        )
        guard status == noErr, bufferListSizeNeeded > 0 else { return }

        let rawMemory = UnsafeMutableRawPointer.allocate(
            byteCount: bufferListSizeNeeded,
            alignment: MemoryLayout<AudioBufferList>.alignment
        )
        defer { rawMemory.deallocate() }
        let audioBufferListPtr = rawMemory.bindMemory(to: AudioBufferList.self, capacity: 1)

        var blockBuffer: CMBlockBuffer?
        status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: audioBufferListPtr,
            bufferListSize: bufferListSizeNeeded,
            blockBufferAllocator: kCFAllocatorDefault,
            blockBufferMemoryAllocator: kCFAllocatorDefault,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: &blockBuffer
        )
        guard status == noErr else { return }
        defer { _ = blockBuffer }

        let buffers = UnsafeMutableAudioBufferListPointer(audioBufferListPtr)
        let monoSamples: [Float]

        if isNonInterleaved || buffers.count > 1 {
            var planarData = [Data]()
            planarData.reserveCapacity(buffers.count)
            for audioBuffer in buffers {
                guard let mData = audioBuffer.mData, audioBuffer.mDataByteSize > 0 else { continue }
                planarData.append(Data(bytes: mData, count: Int(audioBuffer.mDataByteSize)))
            }
            monoSamples = PcmAudioConverter.extractMonoFloat32(
                planarBuffers: planarData,
                format: sampleFormat
            )
        } else if let first = buffers.first, let mData = first.mData, first.mDataByteSize > 0 {
            let interleaved = Data(bytes: mData, count: Int(first.mDataByteSize))
            monoSamples = PcmAudioConverter.extractMonoFloat32(
                interleavedData: interleaved,
                channelCount: Int(asbd.mChannelsPerFrame),
                format: sampleFormat
            )
        } else {
            return
        }

        guard !monoSamples.isEmpty else { return }
        let sampleRate = asbd.mSampleRate

        audioQueue.async { [weak self] in
            guard let self, !self.isPaused, let transport = self.transport else { return }
            let pcmFrames = self.resampler.append(monoSamples: monoSamples, inputSampleRate: sampleRate)
            guard !pcmFrames.isEmpty else { return }

            let nowMs = BridgeProtocolConstants.currentTimestampMs()
            for chunk in pcmFrames {
                transport.sendAudioChunk(chunk, timestampMs: nowMs)
                self.framesSent &+= 1
            }

            if nowMs >= self.lastStatusWriteMs + 2_000 {
                self.lastStatusWriteMs = nowMs
                SharedBroadcastStatus(
                    isActive: true,
                    transport: transport.activeTransportTag,
                    framesSent: self.framesSent,
                    updatedAtMs: nowMs
                ).save()
            }
        }
    }

    private func postDarwinNotification(_ name: String) {
        let center = CFNotificationCenterGetDarwinNotifyCenter()
        CFNotificationCenterPostNotification(
            center,
            CFNotificationName(rawValue: name as CFString),
            nil,
            nil,
            true
        )
    }
}

// MARK: - Dual-Path Transport (App Group Unix IPC + Direct WebSocket)

/// Routes `0x03` PCM16LE audio chunks to MirrorBridge Desktop either directly over an authenticated
/// WebSocket (`URLSessionWebSocketTask`) or via the main app's App Group Unix domain socket with
/// automatic seamless failover to Direct WebSocket if the main app is suspended.
private final class BroadcastAudioTransport: @unchecked Sendable {
    private let config: SharedConnectionConfig
    private let onAuthFailure: @Sendable (String) -> Void
    private let lock = NSLock()

    private var ipcClient: AppGroupIPCClient?
    private var directClient: DirectBroadcastWebSocketClient?
    private var isStopped = false

    init(
        config: SharedConnectionConfig,
        onAuthFailure: @escaping @Sendable (String) -> Void
    ) {
        self.config = config
        self.onAuthFailure = onAuthFailure
    }

    var activeTransportTag: String {
        lock.lock()
        defer { lock.unlock() }
        if ipcClient?.isConnected == true {
            return "ipc"
        }
        return "direct_ws"
    }

    func start() {
        lock.lock()
        isStopped = false
        lock.unlock()

        switch config.transportMode {
        case .appIPCWithDirectFallback:
            if let socketPath = MirrorBridgeAppGroup.ipcSocketPath() {
                let ipc = AppGroupIPCClient(socketPath: socketPath)
                if ipc.connect() {
                    lock.lock()
                    self.ipcClient = ipc
                    lock.unlock()
                    return
                }
            }
            startDirectWebSocket()

        case .directWebSocket:
            startDirectWebSocket()
        }
    }

    func sendAudioChunk(_ pcm16LEData: Data, timestampMs: UInt64) {
        lock.lock()
        guard !isStopped else {
            lock.unlock()
            return
        }
        let ipc = ipcClient
        let ws = directClient
        lock.unlock()

        if let ipc {
            let frame = BridgeBinaryFrame(
                type: .audioPhoneAI,
                timestampMs: timestampMs,
                payload: pcm16LEData
            )
            if ipc.send(frame) {
                return
            }
            // Main app IPC socket closed (e.g., iOS suspended host app) — fail over directly to desktop WS.
            ipc.close()
            lock.lock()
            if self.ipcClient === ipc {
                self.ipcClient = nil
            }
            lock.unlock()
            startDirectWebSocket()
        }

        if let ws {
            ws.sendAudioChunk(pcm16LEData, timestampMs: timestampMs)
        } else {
            lock.lock()
            let fallback = directClient
            lock.unlock()
            fallback?.sendAudioChunk(pcm16LEData, timestampMs: timestampMs)
        }
    }

    func stop() {
        lock.lock()
        isStopped = true
        let ipc = ipcClient
        let ws = directClient
        ipcClient = nil
        directClient = nil
        lock.unlock()

        ipc?.close()
        ws?.stop()
    }

    private func startDirectWebSocket() {
        lock.lock()
        guard !isStopped, directClient == nil else {
            lock.unlock()
            return
        }
        let client = DirectBroadcastWebSocketClient(
            config: config,
            onAuthFailure: onAuthFailure
        )
        directClient = client
        lock.unlock()
        client.start()
    }
}

// MARK: - App Group Unix Domain Socket Client

private final class AppGroupIPCClient: @unchecked Sendable {
    private let socketPath: String
    private let lock = NSLock()
    private var fd: Int32 = -1

    init(socketPath: String) {
        self.socketPath = socketPath
    }

    var isConnected: Bool {
        lock.lock()
        defer { lock.unlock() }
        return fd >= 0
    }

    func connect() -> Bool {
        var addr = sockaddr_un()
        let maxPathLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard socketPath.utf8.count < maxPathLen else { return false }

        let sock = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard sock >= 0 else { return false }

        var one: Int32 = 1
        Darwin.setsockopt(sock, SOL_SOCKET, SO_NOSIGPIPE, &one, socklen_t(MemoryLayout<Int32>.size))
        // A suspended app keeps the socket open but stops reading. Time out so audio can fail over.
        var timeout = timeval(tv_sec: 0, tv_usec: 200_000)
        Darwin.setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))

        addr.sun_family = sa_family_t(AF_UNIX)
        addr.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        _ = withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: maxPathLen) { dest in
                socketPath.withCString { src in
                    strncpy(dest, src, maxPathLen - 1)
                }
            }
        }

        let result: Int32 = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.connect(sock, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }

        guard result == 0 else {
            Darwin.close(sock)
            return false
        }

        lock.lock()
        self.fd = sock
        lock.unlock()
        return true
    }

    func send(_ frame: BridgeBinaryFrame) -> Bool {
        lock.lock()
        let activeFD = fd
        lock.unlock()
        guard activeFD >= 0 else { return false }

        let packet = AppGroupIPCFrame.encode(frame)
        return packet.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return false }
            var totalWritten = 0
            while totalWritten < raw.count {
                let written = Darwin.write(activeFD, base.advanced(by: totalWritten), raw.count - totalWritten)
                if written <= 0 {
                    return false
                }
                totalWritten += written
            }
            return true
        }
    }

    func close() {
        lock.lock()
        let current = fd
        fd = -1
        lock.unlock()
        if current >= 0 {
            Darwin.shutdown(current, SHUT_RDWR)
            Darwin.close(current)
        }
    }
}

// MARK: - Direct Broadcast WebSocket Client (URLSessionWebSocketTask)

private final class DirectBroadcastWebSocketClient: NSObject, URLSessionWebSocketDelegate, @unchecked Sendable {
    private let config: SharedConnectionConfig
    private let onAuthFailure: @Sendable (String) -> Void
    private let stateQueue = DispatchQueue(label: "com.mirrorbridge.ios.broadcast.ws", qos: .userInteractive)

    private var urlSession: URLSession?
    private var webSocketTask: URLSessionWebSocketTask?
    private var isAuthenticated = false
    private var phoneToPcEnabled = true
    private var isStopped = false
    private var reconnectAttempt = 0

    init(
        config: SharedConnectionConfig,
        onAuthFailure: @escaping @Sendable (String) -> Void
    ) {
        self.config = config
        self.onAuthFailure = onAuthFailure
    }

    func start() {
        stateQueue.async { [weak self] in
            self?.openConnection()
        }
    }

    func stop() {
        stateQueue.async { [weak self] in
            guard let self else { return }
            self.isStopped = true
            self.isAuthenticated = false
            self.webSocketTask?.cancel(with: .goingAway, reason: nil)
            self.webSocketTask = nil
            self.urlSession?.invalidateAndCancel()
            self.urlSession = nil
        }
    }

    func sendAudioChunk(_ pcm16LEData: Data, timestampMs: UInt64) {
        stateQueue.async { [weak self] in
            guard let self,
                  !self.isStopped,
                  self.isAuthenticated,
                  self.phoneToPcEnabled,
                  let task = self.webSocketTask
            else {
                return
            }

            let wireBytes = BridgeBinaryFrame.encode(
                type: .audioPhoneAI,
                timestampMs: timestampMs,
                payload: pcm16LEData
            )
            task.send(.data(wireBytes)) { _ in }
        }
    }

    // MARK: - Private Connection Lifecycle (always on stateQueue)

    private func openConnection() {
        guard !isStopped, let url = config.websocketURL else { return }

        webSocketTask?.cancel(with: .goingAway, reason: nil)
        urlSession?.invalidateAndCancel()

        let sessionConfig = URLSessionConfiguration.default
        sessionConfig.waitsForConnectivity = false
        sessionConfig.timeoutIntervalForRequest = 8

        let session = URLSession(configuration: sessionConfig, delegate: self, delegateQueue: nil)
        let task = session.webSocketTask(with: url)
        task.maximumMessageSize = 4 * 1024 * 1024

        self.urlSession = session
        self.webSocketTask = task
        self.isAuthenticated = false

        task.resume()
        receiveNext(on: task)
    }

    private func sendHelloHandshake(on task: URLSessionWebSocketTask) {
        let hello = HelloMessage(
            pin: config.pin,
            deviceName: "\(config.deviceName) (ReplayKit)",
            platform: .ios,
            capabilities: .iosBroadcastExtension
        )
        sendControl(.hello(hello), on: task)
    }

    private func sendControl(_ message: BridgeControlMessage, on task: URLSessionWebSocketTask) {
        guard let json = try? message.encodeToJSONString() else { return }
        task.send(.string(json)) { _ in }
    }

    private func receiveNext(on task: URLSessionWebSocketTask) {
        task.receive { [weak self] result in
            guard let self else { return }
            self.stateQueue.async {
                guard !self.isStopped, self.webSocketTask === task else { return }
                switch result {
                case let .success(message):
                    if case let .string(text) = message {
                        self.handleControlText(text, on: task)
                    }
                    self.receiveNext(on: task)
                case .failure:
                    self.scheduleReconnect()
                }
            }
        }
    }

    private func handleControlText(_ text: String, on task: URLSessionWebSocketTask) {
        guard let msg = try? BridgeControlMessage.decode(from: text) else { return }
        switch msg {
        case let .authOk(ok):
            isAuthenticated = true
            reconnectAttempt = 0
            phoneToPcEnabled = ok.config.phoneToPcEnabled
            let status = ClientStatusMessage(
                audioCaptureActive: true,
                youtubeExcluded: false,
                lsposedConnected: false,
                pipActive: false,
                targetApp: "ios_replaykit"
            )
            sendControl(.clientStatus(status), on: task)

        case let .authErr(err):
            isStopped = true
            isAuthenticated = false
            onAuthFailure(err.reason)

        case let .ping(tsMs):
            sendControl(.pong(tsMs: tsMs), on: task)

        case let .config(cfg):
            phoneToPcEnabled = cfg.phoneToPcEnabled

        case .pong, .shutter, .hello, .clientStatus:
            break
        }
    }

    private func scheduleReconnect() {
        guard !isStopped else { return }
        isAuthenticated = false
        webSocketTask?.cancel(with: .goingAway, reason: nil)
        webSocketTask = nil
        urlSession?.invalidateAndCancel()
        urlSession = nil

        reconnectAttempt += 1
        let delay = Double(min(6, 1 << min(reconnectAttempt - 1, 2)))
        stateQueue.asyncAfter(deadline: .now() + delay) { [weak self] in
            self?.openConnection()
        }
    }

    // MARK: - URLSessionWebSocketDelegate

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didOpenWithProtocol protocol: String?
    ) {
        stateQueue.async { [weak self] in
            guard let self, self.webSocketTask === webSocketTask, !self.isStopped else { return }
            self.sendHelloHandshake(on: webSocketTask)
        }
    }

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didCloseWith closeCode: URLSessionWebSocketTask.CloseCode,
        reason: Data?
    ) {
        stateQueue.async { [weak self] in
            guard let self, self.webSocketTask === webSocketTask, !self.isStopped else { return }
            if closeCode.rawValue == BridgeProtocolConstants.authErrorCloseCode {
                self.isStopped = true
                self.onAuthFailure("Invalid PIN (close 4001)")
                return
            }
            self.scheduleReconnect()
        }
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: Error?
    ) {
        guard error != nil else { return }
        stateQueue.async { [weak self] in
            guard let self, self.webSocketTask === task, !self.isStopped else { return }
            self.scheduleReconnect()
        }
    }
}
