import Foundation
import AVFoundation
import MirrorBridgeCore

/// Manages native iOS audio playback (`0x02` PC Mic -> iPhone speaker/Bluetooth) and optional
/// microphone capture (`0x03` Phone -> PC fallback when ReplayKit is not active) using `AVAudioEngine`.
@MainActor
public final class AudioEngine: ObservableObject {
    @Published public private(set) var isRunning: Bool = false
    @Published public var isPlaybackMuted: Bool = false {
        didSet {
            processingState.setPlaybackMuted(isPlaybackMuted)
            playerNode.volume = isPlaybackMuted ? 0.0 : 1.0
        }
    }
    @Published public var isMicCaptureEnabled: Bool = false {
        didSet {
            processingState.setMicCaptureEnabled(isMicCaptureEnabled)
            if isRunning {
                Task { @MainActor [weak self] in
                    await self?.reconfigureInputTapIfNeeded()
                }
            }
        }
    }
    @Published public private(set) var currentOutputRouteName: String = "Speaker"
    @Published public private(set) var isBluetoothRouteActive: Bool = false
    @Published public private(set) var incomingAudioLevel: Float = 0.0
    @Published public private(set) var outgoingAudioLevel: Float = 0.0
    @Published public private(set) var lastError: String?

    /// Invoked on a background audio thread with 20 ms (`640`-byte) 16 kHz mono PCM16LE frames.
    public var onCapturedAudioPCM: (@Sendable (Data) -> Void)? {
        didSet {
            processingState.setCaptureHandler(onCapturedAudioPCM)
        }
    }

    private let engine = AVAudioEngine()
    private let playerNode = AVAudioPlayerNode()
    private let playbackFormat: AVAudioFormat
    private let processingState = AudioProcessingState()

    private var interrupted = false
    private var isPlayerAttached = false
    private var isInputTapInstalled = false
    private let observerBox = NotificationObserverBox()

    public init() {
        self.playbackFormat = AVAudioFormat(
            commonFormat: .pcmFormatFloat32,
            sampleRate: Double(BridgeProtocolConstants.audioSampleRate),
            channels: AVAudioChannelCount(BridgeProtocolConstants.audioChannels),
            interleaved: false
        )!
        registerSessionObservers()
        refreshCurrentAudioRoute()
    }

    // MARK: - Lifecycle

    /// Starts mixed playback with optional microphone capture.
    public func start() {
        guard !isRunning else { return }

        do {
            try configureAudioSession()

            if !isPlayerAttached {
                engine.attach(playerNode)
                engine.connect(playerNode, to: engine.mainMixerNode, format: playbackFormat)
                isPlayerAttached = true
            }

            playerNode.volume = isPlaybackMuted ? 0.0 : 1.0
            processingState.reset()

            if isMicCaptureEnabled {
                installInputTapIfPermitted()
            }

            engine.prepare()
            try engine.start()
            if !playerNode.isPlaying {
                playerNode.play()
            }

            isRunning = true
            lastError = nil
            refreshCurrentAudioRoute()
        } catch {
            lastError = "Audio engine start failed: \(error.localizedDescription)"
            isRunning = false
        }
    }

    public func stop() {
        removeInputTap()
        playerNode.stop()
        if engine.isRunning {
            engine.stop()
        }
        processingState.reset()
        isRunning = false
        interrupted = false
        incomingAudioLevel = 0.0
        outgoingAudioLevel = 0.0

        do {
            try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        } catch {
            // Deactivating while another audio app is playing can throw benignly; safe to ignore.
        }
    }

    /// Requests iOS microphone permission when the user enables optional iPhone mic capture.
    public func requestMicrophonePermission() async -> Bool {
        let session = AVAudioSession.sharedInstance()
        switch session.recordPermission {
        case .granted:
            return true
        case .denied:
            return false
        case .undetermined:
            return await withCheckedContinuation { continuation in
                session.requestRecordPermission { granted in
                    continuation.resume(returning: granted)
                }
            }
        @unknown default:
            return false
        }
    }

    // MARK: - Incoming PC Mic Playback (0x02 AUDIO_PC_MIC)

    /// Schedules an incoming 16 kHz mono PCM16LE chunk from the PC microphone for immediate playback.
    public func enqueueIncomingPCMicAudio(_ pcm16LEData: Data) {
        guard isRunning, !isPlaybackMuted, !pcm16LEData.isEmpty else { return }

        guard !interrupted else { return }
        if !engine.isRunning {
            try? engine.start()
            guard engine.isRunning else { return }
        }

        // Keep jitter buffer tight (~160 ms ceiling) so voice bridge never accumulates stale lag.
        guard processingState.tryReservePlaybackSlot(maxPending: 8) else {
            return
        }

        let samples = PcmAudioConverter.pcm16LEToFloat32(pcm16LEData)
        guard !samples.isEmpty else {
            processingState.releasePlaybackSlot()
            return
        }

        let level = PcmAudioConverter.computeRMSLevel(samples)
        incomingAudioLevel = incomingAudioLevel * 0.6 + level * 0.4

        let frameCount = AVAudioFrameCount(samples.count)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: playbackFormat, frameCapacity: frameCount),
              let channelData = buffer.floatChannelData
        else {
            processingState.releasePlaybackSlot()
            return
        }

        buffer.frameLength = frameCount
        samples.withUnsafeBufferPointer { src in
            guard let baseAddress = src.baseAddress else { return }
            channelData[0].update(from: baseAddress, count: samples.count)
        }

        let state = processingState
        playerNode.scheduleBuffer(buffer) {
            state.releasePlaybackSlot()
        }

        if !playerNode.isPlaying, engine.isRunning {
            playerNode.play()
        }
    }

    // MARK: - Private Audio Session & Tap Setup

    private func configureAudioSession() throws {
        let session = AVAudioSession.sharedInstance()
        if isMicCaptureEnabled {
            try session.setCategory(
                .playAndRecord, mode: .voiceChat,
                options: [.allowBluetooth, .defaultToSpeaker, .mixWithOthers]
            )
        } else {
            try session.setCategory(.playback, mode: .default, options: [.mixWithOthers])
        }
        try? session.setPreferredSampleRate(Double(BridgeProtocolConstants.audioSampleRate))
        try? session.setPreferredIOBufferDuration(0.020)
        try session.setActive(true)
    }

    private func reconfigureInputTapIfNeeded() async {
        if isMicCaptureEnabled {
            let granted = await requestMicrophonePermission()
            guard isRunning, isMicCaptureEnabled else { return }
            guard granted else {
                isMicCaptureEnabled = false
                lastError = "Microphone permission is required for iPhone Mic -> PC mode."
                return
            }
        } else {
            removeInputTap()
            outgoingAudioLevel = 0.0
        }
        resumeAudio()
    }

    private func resumeAudio() {
        guard isRunning, !interrupted else { return }
        do {
            try configureAudioSession()
            if isMicCaptureEnabled { installInputTapIfPermitted() }
            if !engine.isRunning { try engine.start() }
            if !playerNode.isPlaying { playerNode.play() }
            refreshCurrentAudioRoute()
        } catch {
            lastError = "Audio resume error: \(error.localizedDescription)"
        }
    }

    private func installInputTapIfPermitted() {
        guard !isInputTapInstalled else { return }
        guard AVAudioSession.sharedInstance().recordPermission == .granted else { return }

        let inputNode = engine.inputNode
        let hardwareFormat = inputNode.outputFormat(forBus: 0)
        guard hardwareFormat.sampleRate > 0, hardwareFormat.channelCount > 0 else {
            return
        }

        let state = processingState
        inputNode.installTap(onBus: 0, bufferSize: 1024, format: nil) { [weak self] buffer, _ in
            guard state.isMicCaptureEnabled else { return }
            guard let mono = Self.extractMonoFloat32(from: buffer), !mono.isEmpty else { return }

            let rms = PcmAudioConverter.computeRMSLevel(mono)
            let packets = state.resampleToPCM16Frames(
                monoSamples: mono,
                sampleRate: buffer.format.sampleRate
            )

            if let handler = state.captureHandler {
                for packet in packets {
                    handler(packet)
                }
            }

            Task { @MainActor [weak self] in
                guard let self else { return }
                self.outgoingAudioLevel = self.outgoingAudioLevel * 0.65 + rms * 0.35
            }
        }
        isInputTapInstalled = true
    }

    private func removeInputTap() {
        guard isInputTapInstalled else { return }
        engine.inputNode.removeTap(onBus: 0)
        isInputTapInstalled = false
    }

    private nonisolated static func extractMonoFloat32(from buffer: AVAudioPCMBuffer) -> [Float]? {
        let frameLength = Int(buffer.frameLength)
        let channelCount = Int(buffer.format.channelCount)
        guard frameLength > 0, channelCount > 0 else { return nil }

        if buffer.format.commonFormat == .pcmFormatFloat32, let floatChannels = buffer.floatChannelData {
            if buffer.format.isInterleaved {
                let totalSamples = frameLength * channelCount
                let interleaved = Array(UnsafeBufferPointer(start: floatChannels[0], count: totalSamples))
                return PcmAudioConverter.downmixInterleavedFloat32(interleaved, channelCount: channelCount)
            } else {
                var planar = [[Float]]()
                planar.reserveCapacity(channelCount)
                for ch in 0..<channelCount {
                    planar.append(Array(UnsafeBufferPointer(start: floatChannels[ch], count: frameLength)))
                }
                return PcmAudioConverter.downmixPlanarFloat32(planar)
            }
        }

        if buffer.format.commonFormat == .pcmFormatInt16, let int16Channels = buffer.int16ChannelData {
            if buffer.format.isInterleaved {
                let byteCount = frameLength * channelCount * MemoryLayout<Int16>.size
                let data = Data(bytes: int16Channels[0], count: byteCount)
                return PcmAudioConverter.extractMonoFloat32(
                    interleavedData: data,
                    channelCount: channelCount,
                    format: .int16(bigEndian: false)
                )
            } else {
                var buffers = [Data]()
                buffers.reserveCapacity(channelCount)
                let byteCount = frameLength * MemoryLayout<Int16>.size
                for ch in 0..<channelCount {
                    buffers.append(Data(bytes: int16Channels[ch], count: byteCount))
                }
                return PcmAudioConverter.extractMonoFloat32(
                    planarBuffers: buffers,
                    format: .int16(bigEndian: false)
                )
            }
        }

        return nil
    }

    // MARK: - Session Interruption & Route Observers

    private func registerSessionObservers() {
        let center = NotificationCenter.default

        let interruption = center.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance(),
            queue: .main
        ) { [weak self] notification in
            let typeValue = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            Task { @MainActor [weak self] in
                self?.handleInterruption(typeValue: typeValue)
            }
        }

        let routeChange = center.addObserver(
            forName: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance(),
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.refreshCurrentAudioRoute()
            }
        }

        let configuration = center.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, !self.engine.isRunning || !self.playerNode.isPlaying else { return }
                self.resumeAudio()
            }
        }
        let reset = center.addObserver(
            forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning else { return }
                self.interrupted = false
                self.removeInputTap()
                self.playerNode.stop()
                self.engine.stop()
                self.processingState.reset()
                self.resumeAudio()
            }
        }
        observerBox.store([interruption, routeChange, configuration, reset])
    }

    private func handleInterruption(typeValue: UInt?) {
        guard let typeValue,
              let type = AVAudioSession.InterruptionType(rawValue: typeValue)
        else { return }

        switch type {
        case .began:
            guard isRunning else { return }
            interrupted = true
            playerNode.pause()
        case .ended:
            interrupted = false
            resumeAudio()
        @unknown default:
            break
        }
    }

    public func refreshCurrentAudioRoute() {
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        guard let primary = outputs.first else {
            currentOutputRouteName = "Speaker"
            isBluetoothRouteActive = false
            return
        }

        currentOutputRouteName = primary.portName
        let btPorts: Set<AVAudioSession.Port> = [.bluetoothHFP, .bluetoothA2DP, .bluetoothLE]
        isBluetoothRouteActive = outputs.contains { btPorts.contains($0.portType) }
    }
}

// MARK: - Thread-Safe Audio Render State

private final class AudioProcessingState: @unchecked Sendable {
    private let lock = NSLock()
    private let resampler = StreamingPcmResampler(
        targetSampleRate: Double(BridgeProtocolConstants.audioSampleRate),
        frameSamples: BridgeProtocolConstants.audioFrame20msSamples
    )
    private var pendingPlaybackBuffers = 0
    private var _isPlaybackMuted = false
    private var _isMicCaptureEnabled = false
    private var _captureHandler: (@Sendable (Data) -> Void)?

    var isMicCaptureEnabled: Bool {
        lock.lock()
        defer { lock.unlock() }
        return _isMicCaptureEnabled
    }

    var captureHandler: (@Sendable (Data) -> Void)? {
        lock.lock()
        defer { lock.unlock() }
        return _captureHandler
    }

    func setPlaybackMuted(_ muted: Bool) {
        lock.lock()
        _isPlaybackMuted = muted
        lock.unlock()
    }

    func setMicCaptureEnabled(_ enabled: Bool) {
        lock.lock()
        _isMicCaptureEnabled = enabled
        if !enabled {
            resampler.reset()
        }
        lock.unlock()
    }

    func setCaptureHandler(_ handler: (@Sendable (Data) -> Void)?) {
        lock.lock()
        _captureHandler = handler
        lock.unlock()
    }

    func tryReservePlaybackSlot(maxPending: Int) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard !_isPlaybackMuted, pendingPlaybackBuffers < maxPending else {
            return false
        }
        pendingPlaybackBuffers += 1
        return true
    }

    func releasePlaybackSlot() {
        lock.lock()
        pendingPlaybackBuffers = max(0, pendingPlaybackBuffers - 1)
        lock.unlock()
    }

    func resampleToPCM16Frames(monoSamples: [Float], sampleRate: Double) -> [Data] {
        lock.lock()
        defer { lock.unlock() }
        return resampler.append(monoSamples: monoSamples, inputSampleRate: sampleRate)
    }

    func reset() {
        lock.lock()
        pendingPlaybackBuffers = 0
        resampler.reset()
        lock.unlock()
    }
}

private final class NotificationObserverBox: @unchecked Sendable {
    private let lock = NSLock()
    private var tokens: [NSObjectProtocol] = []

    func store(_ newTokens: [NSObjectProtocol]) {
        lock.lock()
        tokens.append(contentsOf: newTokens)
        lock.unlock()
    }

    deinit {
        lock.lock()
        let current = tokens
        tokens.removeAll()
        lock.unlock()
        for token in current {
            NotificationCenter.default.removeObserver(token)
        }
    }
}
