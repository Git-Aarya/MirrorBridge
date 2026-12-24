import SwiftUI
import AVFoundation
import UIKit
import ReplayKit
import MirrorBridgeCore

struct ContentView: View {
    @ObservedObject var discovery: DiscoveryService
    @ObservedObject var client: BridgeClient
    @ObservedObject var audioEngine: AudioEngine

    @State private var showScreenViewer = false
    @State private var showQRScanner = false
    @State private var showSetupGuide = false
    @State private var resolvingHostID: String?
    @FocusState private var focusedField: Field?

    private enum Field {
        case host, port, pin
    }

    var body: some View {
        NavigationStack {
            ZStack {
                StudioTheme.obsidian.ignoresSafeArea()

                ScrollView {
                    VStack(spacing: 18) {
                        headerBanner
                        if client.state.isConnected {
                            activeSessionCard
                        }
                        discoveredHostsCard
                        connectionCard
                        audioAndReplayKitCard
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .padding(.bottom, 32)
                }
                .scrollDismissesKeyboard(.interactively)
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    HStack(spacing: 8) {
                        Image(systemName: "display.2")
                            .font(.system(size: 16, weight: .bold))
                            .foregroundColor(StudioTheme.cyan)
                        Text("MirrorBridge")
                            .font(.headline.weight(.bold))
                            .foregroundColor(StudioTheme.textPrimary)
                    }
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button {
                        showSetupGuide = true
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "info.circle")
                            Text("iOS Setup")
                        }
                        .font(.caption.weight(.semibold))
                        .foregroundColor(StudioTheme.cyan)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(StudioTheme.cyan.opacity(0.14), in: Capsule())
                    }
                }
            }
            .fullScreenCover(isPresented: $showScreenViewer) {
                ScreenViewerView(client: client, audioEngine: audioEngine)
            }
            .sheet(isPresented: $showQRScanner) {
                QRScannerSheet { scannedURI in
                    client.applyPairingURI(scannedURI, autoConnect: true)
                    showQRScanner = false
                }
            }
            .sheet(isPresented: $showSetupGuide) {
                IOSSetupGuideSheet(audioEngine: audioEngine)
            }
            .onChange(of: client.state) { newState in
                if newState.isConnected {
                    focusedField = nil
                    showScreenViewer = true
                }
            }
        }
    }

    // MARK: - Header Status Banner

    private var headerBanner: some View {
        HStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [StudioTheme.cyan.opacity(0.28), StudioTheme.cyanDeep.opacity(0.14)],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .frame(width: 44, height: 44)
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(StudioTheme.cyan.opacity(0.4), lineWidth: 1)
                    )
                Image(systemName: "rectangle.connected.to.line.below")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundColor(StudioTheme.cyan)
            }

            VStack(alignment: .leading, spacing: 3) {
                Text("PC-to-Phone AI Companion")
                    .font(.subheadline.weight(.semibold))
                    .foregroundColor(StudioTheme.textPrimary)
                Text(statusSubtitle)
                    .font(.caption)
                    .foregroundColor(StudioTheme.textSecondary)
                    .lineLimit(2)
            }

            Spacer()

            statusPill
        }
        .padding(14)
        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(StudioTheme.stroke, lineWidth: 1)
        )
    }

    private var statusSubtitle: String {
        switch client.state {
        case .disconnected:
            return "Ready to pair with Windows or macOS desktop"
        case .connecting:
            return "Opening LAN WebSocket to \(client.host)..."
        case .authenticating:
            return "Verifying 6-digit pairing PIN..."
        case let .connected(hostName, hostOS, _):
            return "Live on \(hostName) (\(hostOS.capitalized))"
        case let .error(msg):
            return msg
        }
    }

    private var statusPill: some View {
        let (label, color): (String, Color) = {
            switch client.state {
            case .connected: return ("LIVE", StudioTheme.emerald)
            case .connecting, .authenticating: return ("PAIRING", StudioTheme.cyan)
            case .error: return ("RETRY", StudioTheme.amber)
            case .disconnected: return ("IDLE", StudioTheme.textSecondary)
            }
        }()

        return HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
            Text(label)
                .font(.caption2.weight(.bold))
                .foregroundColor(color)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(color.opacity(0.14), in: Capsule())
    }

    // MARK: - Active Session Banner

    private var activeSessionCard: some View {
        VStack(spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text(client.state.connectedHostName ?? client.host)
                        .font(.headline.weight(.bold))
                        .foregroundColor(StudioTheme.textPrimary)
                    HStack(spacing: 12) {
                        Label(String(format: "%.1f FPS", client.currentFPS), systemImage: "film")
                        if let rtt = client.latencyMs {
                            Label("\(rtt) ms", systemImage: "bolt.horizontal")
                        }
                        if client.isShutterActive {
                            Label("Shutter", systemImage: "eye.slash.fill")
                                .foregroundColor(StudioTheme.amber)
                        }
                    }
                    .font(.caption.monospacedDigit())
                    .foregroundColor(StudioTheme.cyan)
                }
                Spacer()
            }

            HStack(spacing: 10) {
                Button {
                    showScreenViewer = true
                } label: {
                    Label("Open Fullscreen Viewer", systemImage: "viewfinder")
                        .font(.subheadline.weight(.semibold))
                        .foregroundColor(.black)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                }

                Button {
                    client.disconnect()
                } label: {
                    Text("Disconnect")
                        .font(.subheadline.weight(.semibold))
                        .foregroundColor(StudioTheme.crimson)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                        .background(StudioTheme.crimson.opacity(0.14), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .stroke(StudioTheme.crimson.opacity(0.4), lineWidth: 1)
                        )
                }
            }
        }
        .padding(14)
        .background(StudioTheme.surfaceElevated, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(StudioTheme.emerald.opacity(0.4), lineWidth: 1)
        )
    }

    // MARK: - Bonjour Auto-Discovered Desktops

    private var discoveredHostsCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Nearby Desktops (Bonjour)", systemImage: "bonjour")
                    .font(.subheadline.weight(.semibold))
                    .foregroundColor(StudioTheme.textPrimary)

                Spacer()

                if discovery.isScanning {
                    ProgressView()
                        .scaleEffect(0.75)
                        .tint(StudioTheme.cyan)
                }

                Button {
                    discovery.restart()
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.caption.weight(.bold))
                        .foregroundColor(StudioTheme.cyan)
                        .padding(6)
                        .background(StudioTheme.cyan.opacity(0.12), in: Circle())
                }
            }

            if let msg = discovery.statusMessage {
                Text(msg)
                    .font(.caption)
                    .foregroundColor(StudioTheme.amber)
            }

            if discovery.hosts.isEmpty {
                HStack(spacing: 10) {
                    Image(systemName: "wifi.exclamationmark")
                        .foregroundColor(StudioTheme.textSecondary)
                    Text("Listening for `_mirrorbridge._tcp` on your Wi-Fi network. Make sure MirrorBridge Desktop is running on the same LAN.")
                        .font(.caption)
                        .foregroundColor(StudioTheme.textSecondary)
                }
                .padding(.vertical, 6)
            } else {
                VStack(spacing: 8) {
                    ForEach(discovery.hosts) { item in
                        Button {
                            selectDiscoveredHost(item)
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: item.hostOS.lowercased() == "macos" ? "laptopcomputer" : "desktopcomputer")
                                    .font(.system(size: 18, weight: .semibold))
                                    .foregroundColor(StudioTheme.cyan)
                                    .frame(width: 34, height: 34)
                                    .background(StudioTheme.cyan.opacity(0.12), in: RoundedRectangle(cornerRadius: 9, style: .continuous))

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(item.displayName)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundColor(StudioTheme.textPrimary)
                                    Text("\(item.osDisplayLabel) • \(item.resolvedHost ?? "Resolving..."):\(item.port)")
                                        .font(.caption.monospacedDigit())
                                        .foregroundColor(StudioTheme.textSecondary)
                                }

                                Spacer()

                                if resolvingHostID == item.id {
                                    ProgressView()
                                        .tint(StudioTheme.cyan)
                                } else {
                                    Image(systemName: "chevron.right")
                                        .font(.caption.weight(.bold))
                                        .foregroundColor(StudioTheme.textSecondary)
                                }
                            }
                            .padding(10)
                            .background(StudioTheme.obsidian.opacity(0.75), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .stroke(StudioTheme.stroke, lineWidth: 1)
                            )
                        }
                    }
                }
            }
        }
        .padding(14)
        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(StudioTheme.stroke, lineWidth: 1)
        )
    }

    private func selectDiscoveredHost(_ item: DiscoveredHost) {
        resolvingHostID = item.id
        Task {
            let resolved = await discovery.resolveAddress(for: item)
            resolvingHostID = nil
            client.host = resolved.host
            client.port = String(resolved.port)
            client.syncSharedAppGroupConfig()
            if client.pin.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                focusedField = .pin
            } else {
                client.connect()
            }
        }
    }

    // MARK: - Manual Host / Port / PIN + QR Scanner Card

    private var connectionCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Direct Pairing", systemImage: "qrcode.viewfinder")
                    .font(.subheadline.weight(.semibold))
                    .foregroundColor(StudioTheme.textPrimary)

                Spacer()

                Button {
                    showQRScanner = true
                } label: {
                    Label("Scan QR", systemImage: "camera.viewfinder")
                        .font(.caption.weight(.bold))
                        .foregroundColor(.black)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(StudioTheme.cyan, in: Capsule())
                }
            }

            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 5) {
                    Text("PC HOST / IP")
                        .font(.caption2.weight(.bold))
                        .foregroundColor(StudioTheme.textSecondary)
                    TextField("192.168.1.42", text: $client.host)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .focused($focusedField, equals: .host)
                        .font(.subheadline.monospaced())
                        .padding(11)
                        .background(StudioTheme.obsidian, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .stroke(focusedField == .host ? StudioTheme.cyan : StudioTheme.stroke, lineWidth: 1)
                        )
                }

                VStack(alignment: .leading, spacing: 5) {
                    Text("PORT")
                        .font(.caption2.weight(.bold))
                        .foregroundColor(StudioTheme.textSecondary)
                    TextField("7878", text: $client.port)
                        .keyboardType(.numberPad)
                        .focused($focusedField, equals: .port)
                        .font(.subheadline.monospacedDigit())
                        .padding(11)
                        .frame(width: 84)
                        .background(StudioTheme.obsidian, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .stroke(focusedField == .port ? StudioTheme.cyan : StudioTheme.stroke, lineWidth: 1)
                        )
                }
            }

            VStack(alignment: .leading, spacing: 5) {
                Text("6-DIGIT PAIRING PIN")
                    .font(.caption2.weight(.bold))
                    .foregroundColor(StudioTheme.textSecondary)
                TextField("482910", text: $client.pin)
                    .keyboardType(.numberPad)
                    .focused($focusedField, equals: .pin)
                    .font(.title3.monospacedDigit().weight(.bold))
                    .padding(11)
                    .background(StudioTheme.obsidian, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .stroke(focusedField == .pin ? StudioTheme.cyan : StudioTheme.stroke, lineWidth: 1)
                    )
            }

            if case let .error(errorText) = client.state {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundColor(StudioTheme.amber)
                    Text(errorText)
                        .font(.caption)
                        .foregroundColor(StudioTheme.amber)
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(StudioTheme.amber.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }

            Button {
                focusedField = nil
                if client.state.isConnected {
                    showScreenViewer = true
                } else {
                    client.connect()
                }
            } label: {
                HStack(spacing: 8) {
                    if client.state.isBusy {
                        ProgressView()
                            .tint(.black)
                    } else {
                        Image(systemName: client.state.isConnected ? "viewfinder" : "bolt.fill")
                    }
                    Text(client.state.isConnected
                        ? "Open Live Screen Viewer"
                        : (client.state.isBusy ? "Connecting..." : "Connect to Desktop"))
                        .font(.subheadline.weight(.bold))
                }
                .foregroundColor(.black)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 13)
                .background(
                    LinearGradient(
                        colors: [StudioTheme.cyan, StudioTheme.cyanDeep],
                        startPoint: .leading,
                        endPoint: .trailing
                    ),
                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                )
            }
            .disabled(client.state.isBusy)
        }
        .padding(14)
        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(StudioTheme.stroke, lineWidth: 1)
        )
    }

    // MARK: - Audio Bridge & ReplayKit Broadcast Card

    private var audioAndReplayKitCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Audio Bridge & ReplayKit", systemImage: "waveform.circle")
                    .font(.subheadline.weight(.semibold))
                    .foregroundColor(StudioTheme.textPrimary)

                Spacer()

                HStack(spacing: 5) {
                    Image(systemName: audioEngine.isBluetoothRouteActive ? "airpodspro" : "speaker.wave.2")
                        .font(.caption2)
                    Text(audioEngine.currentOutputRouteName)
                        .font(.caption2.weight(.medium))
                        .lineLimit(1)
                }
                .foregroundColor(audioEngine.isBluetoothRouteActive ? StudioTheme.emerald : StudioTheme.textSecondary)
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background(StudioTheme.obsidian, in: Capsule())
            }

            // Target AI App Selector (reported to desktop HUD via `client_status`)
            VStack(alignment: .leading, spacing: 6) {
                Text("TARGET AI APP (PC HUD)")
                    .font(.caption2.weight(.bold))
                    .foregroundColor(StudioTheme.textSecondary)
                Picker("Target AI App", selection: $client.targetApp) {
                    Text("Gemini Live").tag("gemini")
                    Text("ChatGPT Voice").tag("chatgpt")
                    Text("Other AI").tag("other")
                }
                .pickerStyle(.segmented)
            }

            // PC Mic -> iPhone Speaker/BT Playback Toggle
            Toggle(isOn: Binding(
                get: { !audioEngine.isPlaybackMuted },
                set: { audioEngine.isPlaybackMuted = !$0 }
            )) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Play PC Microphone Audio")
                        .font(.subheadline.weight(.medium))
                        .foregroundColor(StudioTheme.textPrimary)
                    Text("Receives 0x02 PCM16 (16 kHz mono) with voiceChat AEC")
                        .font(.caption2)
                        .foregroundColor(StudioTheme.textSecondary)
                }
            }
            .tint(StudioTheme.cyan)

            // Optional iPhone Mic -> PC Fallback Toggle
            Toggle(isOn: $audioEngine.isMicCaptureEnabled) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("iPhone Mic Fallback -> PC")
                        .font(.subheadline.weight(.medium))
                        .foregroundColor(StudioTheme.textPrimary)
                    Text("Streams iPhone microphone as 0x03 when ReplayKit is off")
                        .font(.caption2)
                        .foregroundColor(StudioTheme.textSecondary)
                }
            }
            .tint(StudioTheme.cyan)

            Divider()
                .background(StudioTheme.stroke)

            // ReplayKit Broadcast Upload Extension Trigger
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text("ReplayKit AI Voice Capture")
                            .font(.subheadline.weight(.semibold))
                            .foregroundColor(StudioTheme.textPrimary)
                        if client.isReplayKitActive {
                            Text("LIVE")
                                .font(.caption2.weight(.bold))
                                .foregroundColor(.white)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(StudioTheme.crimson, in: Capsule())
                        }
                    }
                    Text(client.isReplayKitActive
                        ? "Active via \(client.replayKitTransportLabel) • streaming 0x03 PCM16"
                        : "Captures Gemini / ChatGPT app audio (.audioApp) to your PC")
                        .font(.caption2)
                        .foregroundColor(StudioTheme.textSecondary)
                }

                Spacer()

                ZStack {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(client.isReplayKitActive ? StudioTheme.crimson.opacity(0.2) : StudioTheme.cyan.opacity(0.16))
                        .frame(width: 48, height: 48)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .stroke(client.isReplayKitActive ? StudioTheme.crimson : StudioTheme.cyan, lineWidth: 1.2)
                        )
                    SystemBroadcastPickerRepresentable(
                        preferredExtension: MirrorBridgeAppGroup.broadcastExtensionBundleID,
                        showsMicrophoneButton: true
                    )
                    .frame(width: 48, height: 48)
                }
            }

            // Broadcast Transport Mode Picker
            HStack {
                Text("Broadcast Route")
                    .font(.caption.weight(.medium))
                    .foregroundColor(StudioTheme.textSecondary)
                Spacer()
                Menu {
                    ForEach(BroadcastTransportMode.allCases, id: \.self) { mode in
                        Button {
                            client.broadcastTransportMode = mode
                        } label: {
                            if client.broadcastTransportMode == mode {
                                Label(mode.displayTitle, systemImage: "checkmark")
                            } else {
                                Text(mode.displayTitle)
                            }
                        }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(client.broadcastTransportMode == .directWebSocket ? "Direct WS" : "IPC + Direct Fallback")
                            .font(.caption.weight(.semibold))
                        Image(systemName: "chevron.up.chevron.down")
                            .font(.caption2)
                    }
                    .foregroundColor(StudioTheme.cyan)
                }
            }

            if let audioErr = audioEngine.lastError {
                Text(audioErr)
                    .font(.caption)
                    .foregroundColor(StudioTheme.amber)
            }
        }
        .padding(14)
        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(StudioTheme.stroke, lineWidth: 1)
        )
    }
}

// MARK: - Native Camera QR Code Scanner Sheet (AVCaptureSession)

struct QRScannerSheet: View {
    let onScanned: (PairingURI) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var torchEnabled = false
    @State private var scanErrorMessage: String?

    var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()

                QRCameraPreviewRepresentable(
                    torchEnabled: $torchEnabled,
                    onCodeScanned: { raw in
                        do {
                            let parsed = try PairingURI.parse(raw)
                            let generator = UINotificationFeedbackGenerator()
                            generator.notificationOccurred(.success)
                            onScanned(parsed)
                        } catch {
                            scanErrorMessage = "Not a MirrorBridge QR code. Scan the QR shown in MirrorBridge Desktop."
                        }
                    },
                    onCameraError: { message in
                        scanErrorMessage = message
                    }
                )
                .ignoresSafeArea()

                // Cyan Studio Viewfinder Reticle
                VStack(spacing: 24) {
                    Spacer()

                    RoundedRectangle(cornerRadius: 22, style: .continuous)
                        .stroke(StudioTheme.cyan, lineWidth: 2.5)
                        .frame(width: 240, height: 240)
                        .shadow(color: StudioTheme.cyan.opacity(0.6), radius: 12)

                    Text(scanErrorMessage ?? "Point camera at the QR code on MirrorBridge Desktop")
                        .font(.subheadline.weight(.medium))
                        .multilineTextAlignment(.center)
                        .foregroundColor(scanErrorMessage == nil ? .white : StudioTheme.amber)
                        .padding(.horizontal, 20)
                        .padding(.vertical, 10)
                        .background(.ultraThinMaterial, in: Capsule())
                        .padding(.horizontal, 24)

                    Spacer()
                }
            }
            .navigationTitle("Scan PC QR Code")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button("Cancel") { dismiss() }
                        .foregroundColor(StudioTheme.cyan)
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button {
                        torchEnabled.toggle()
                    } label: {
                        Image(systemName: torchEnabled ? "flashlight.on.fill" : "flashlight.off.fill")
                            .foregroundColor(torchEnabled ? StudioTheme.amber : StudioTheme.cyan)
                    }
                }
            }
        }
    }
}

private struct QRCameraPreviewRepresentable: UIViewControllerRepresentable {
    @Binding var torchEnabled: Bool
    let onCodeScanned: (String) -> Void
    let onCameraError: (String) -> Void

    func makeUIViewController(context: Context) -> QRScannerViewController {
        let controller = QRScannerViewController()
        controller.onCodeScanned = onCodeScanned
        controller.onCameraError = onCameraError
        return controller
    }

    func updateUIViewController(_ uiViewController: QRScannerViewController, context: Context) {
        uiViewController.setTorch(enabled: torchEnabled)
    }
}

private final class QRCaptureBox: @unchecked Sendable {
    let session = AVCaptureSession()
    let queue = DispatchQueue(label: "com.mirrorbridge.ios.qr.session")
    var isConfigured = false
}

private final class QRScannerViewController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onCodeScanned: ((String) -> Void)?
    var onCameraError: ((String) -> Void)?

    private let captureBox = QRCaptureBox()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var lastReportedCode: String?
    private var lastReportedTime = Date.distantPast

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        checkPermissionAndConfigure()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
        updatePreviewOrientation()
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        let box = captureBox
        box.queue.async {
            guard box.isConfigured, !box.session.isRunning else { return }
            box.session.startRunning()
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        setTorch(enabled: false)
        let box = captureBox
        box.queue.async {
            guard box.session.isRunning else { return }
            box.session.stopRunning()
        }
    }

    func setTorch(enabled: Bool) {
        let box = captureBox
        box.queue.async {
            guard let device = AVCaptureDevice.default(for: .video), device.hasTorch else { return }
            do {
                try device.lockForConfiguration()
                device.torchMode = enabled ? .on : .off
                device.unlockForConfiguration()
            } catch {
                // Ignore torch hardware errors.
            }
        }
    }

    private func checkPermissionAndConfigure() {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            configureSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                Task { @MainActor [weak self] in
                    if granted {
                        self?.configureSession()
                    } else {
                        self?.onCameraError?("Camera permission denied. Enable Camera access in iOS Settings to scan QR codes.")
                    }
                }
            }
        case .denied, .restricted:
            onCameraError?("Camera access is restricted. Enable Camera in iOS Settings > MirrorBridge.")
        @unknown default:
            onCameraError?("Camera unavailable on this device.")
        }
    }

    private func configureSession() {
        let box = captureBox
        let preview = AVCaptureVideoPreviewLayer(session: box.session)
        preview.videoGravity = .resizeAspectFill
        preview.frame = view.bounds
        view.layer.insertSublayer(preview, at: 0)
        self.previewLayer = preview

        box.queue.async { [weak self] in
            box.session.beginConfiguration()

            guard let device = AVCaptureDevice.default(for: .video),
                  let input = try? AVCaptureDeviceInput(device: device),
                  box.session.canAddInput(input)
            else {
                box.session.commitConfiguration()
                Task { @MainActor [weak self] in
                    self?.onCameraError?("No camera detected. Enter the PC IP and PIN manually.")
                }
                return
            }
            box.session.addInput(input)

            let metadataOutput = AVCaptureMetadataOutput()
            guard box.session.canAddOutput(metadataOutput) else {
                box.session.commitConfiguration()
                Task { @MainActor [weak self] in
                    self?.onCameraError?("Unable to initialize QR metadata scanner.")
                }
                return
            }
            box.session.addOutput(metadataOutput)
            metadataOutput.setMetadataObjectsDelegate(self, queue: DispatchQueue.main)
            if metadataOutput.availableMetadataObjectTypes.contains(.qr) {
                metadataOutput.metadataObjectTypes = [.qr]
            }

            box.session.commitConfiguration()
            box.isConfigured = true
            box.session.startRunning()

            Task { @MainActor [weak self] in
                self?.updatePreviewOrientation()
            }
        }
    }

    private func updatePreviewOrientation() {
        guard let connection = previewLayer?.connection, connection.isVideoOrientationSupported else { return }
        switch view.window?.windowScene?.interfaceOrientation {
        case .landscapeLeft:
            connection.videoOrientation = .landscapeLeft
        case .landscapeRight:
            connection.videoOrientation = .landscapeRight
        case .portraitUpsideDown:
            connection.videoOrientation = .portraitUpsideDown
        default:
            connection.videoOrientation = .portrait
        }
    }

    nonisolated func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard let readable = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let value = readable.stringValue,
              !value.isEmpty
        else {
            return
        }

        Task { @MainActor [weak self] in
            guard let self else { return }
            let now = Date()
            if value == self.lastReportedCode && now.timeIntervalSince(self.lastReportedTime) < 2.0 {
                return
            }
            self.lastReportedCode = value
            self.lastReportedTime = now
            self.onCodeScanned?(value)
        }
    }
}

// MARK: - Honest iOS Setup & Capabilities Sheet

struct IOSSetupGuideSheet: View {
    @ObservedObject var audioEngine: AudioEngine
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ZStack {
                StudioTheme.obsidian.ignoresSafeArea()

                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        guideSection(
                            title: "1. Gemini Live & ChatGPT Screen Share Flow",
                            icon: "sparkles.tv",
                            accent: StudioTheme.cyan
                        ) {
                            stepRow(number: "1", text: "Start MirrorBridge Desktop on Windows or macOS on the same Wi-Fi network.")
                            stepRow(number: "2", text: "Pair this iPhone/iPad via Bonjour or Scan QR. The fullscreen PC Screen Viewer opens with auto-lock disabled.")
                            stepRow(number: "3", text: "Start Gemini Live or ChatGPT Voice + Screen Share, then switch back to MirrorBridge (or use iPad Split View) so the AI sees your live PC screen. Tap once to hide all HUD controls.")
                            stepRow(number: "4", text: "Use the PC Privacy Shutter hotkey whenever sensitive windows appear — iOS clears the last frame immediately.")
                        }

                        guideSection(
                            title: "2. Best Audio Routing: PC Bluetooth Audio Bridge",
                            icon: "wave.3.right.circle.fill",
                            accent: StudioTheme.emerald
                        ) {
                            Text("Current iOS Audio Route: \(audioEngine.currentOutputRouteName)")
                                .font(.caption.weight(.semibold))
                                .foregroundColor(audioEngine.isBluetoothRouteActive ? StudioTheme.emerald : StudioTheme.cyan)

                            Text("For the lowest latency and cleanest two-way audio with Gemini Live / ChatGPT Voice on iOS:")
                                .font(.caption)
                                .foregroundColor(StudioTheme.textSecondary)

                            bulletRow(icon: "checkmark.circle.fill", color: StudioTheme.emerald, text: "Windows PC: Pair your iPhone via Bluetooth and run Microsoft Store's \"Bluetooth Audio Receiver\" (A2DP sink) so iPhone AI voice plays directly into your PC headset.")
                            bulletRow(icon: "checkmark.circle.fill", color: StudioTheme.emerald, text: "macOS: Route iPhone audio via Continuity / AirPlay receiver or Bluetooth audio bridge, or use ReplayKit Audio Broadcast below.")
                            bulletRow(icon: "checkmark.circle.fill", color: StudioTheme.emerald, text: "ReplayKit Broadcast Extension: Tap the ReplayKit button inside MirrorBridge to capture app audio (.audioApp) and stream 16 kHz mono PCM16 (0x03) straight to MirrorBridge Desktop over Wi-Fi.")
                        }

                        guideSection(
                            title: "3. Honest iOS Sandbox Limits",
                            icon: "lock.shield",
                            accent: StudioTheme.amber
                        ) {
                            Text("Apple's iOS security model enforces strict cross-app boundaries. Here is what iOS permits and what it restricts:")
                                .font(.caption)
                                .foregroundColor(StudioTheme.textSecondary)

                            bulletRow(icon: "checkmark.circle.fill", color: StudioTheme.emerald, text: "Supported: Fullscreen LAN PC screen viewer, instant Privacy Shutter, Bonjour discovery, QR pairing, PC mic playback (AVAudioEngine), and ReplayKit .audioApp voice capture.")
                            bulletRow(icon: "exclamationmark.triangle.fill", color: StudioTheme.amber, text: "No Virtual Camera Injection: Unlike rooted Android (LSPosed Camera2), iOS does not allow feeding a virtual camera into Gemini/ChatGPT. Use Screen Share of the MirrorBridge viewer instead.")
                            bulletRow(icon: "exclamationmark.triangle.fill", color: StudioTheme.amber, text: "No Per-App Audio Exclusion / Local Mute: iOS ReplayKit cannot exclude YouTube/music by UID or silence speaker output for a single app while capturing it.")
                            bulletRow(icon: "exclamationmark.triangle.fill", color: StudioTheme.amber, text: "DRM & VoIP Restrictions: Apple blocks ReplayKit .audioApp capture for DRM video and certain exclusive VoIP/CallKit sessions. When an AI app uses CallKit/VoIP mode, use the PC Bluetooth Audio Bridge.")
                        }
                    }
                    .padding(16)
                }
            }
            .navigationTitle("iOS Setup & Capabilities")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button("Done") { dismiss() }
                        .font(.subheadline.weight(.semibold))
                        .foregroundColor(StudioTheme.cyan)
                }
            }
        }
    }

    private func guideSection<Content: View>(
        title: String,
        icon: String,
        accent: Color,
        @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: icon)
                    .foregroundColor(accent)
                Text(title)
                    .font(.subheadline.weight(.bold))
                    .foregroundColor(StudioTheme.textPrimary)
            }
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(accent.opacity(0.28), lineWidth: 1)
        )
    }

    private func stepRow(number: String, text: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text(number)
                .font(.caption2.weight(.bold))
                .foregroundColor(.black)
                .frame(width: 20, height: 20)
                .background(StudioTheme.cyan, in: Circle())
            Text(text)
                .font(.caption)
                .foregroundColor(StudioTheme.textPrimary.opacity(0.92))
        }
    }

    private func bulletRow(icon: String, color: Color, text: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: icon)
                .font(.caption)
                .foregroundColor(color)
                .padding(.top, 2)
            Text(text)
                .font(.caption)
                .foregroundColor(StudioTheme.textPrimary.opacity(0.9))
        }
    }
}
