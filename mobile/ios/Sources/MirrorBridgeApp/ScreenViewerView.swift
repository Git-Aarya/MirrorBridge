import SwiftUI
import UIKit
import ReplayKit
import MirrorBridgeCore

// MARK: - Archytas Design Tokens

enum StudioTheme {
    static let obsidian = Color(red: 0/255.0, green: 0/255.0, blue: 0/255.0)
    static let surface = Color(red: 15/255.0, green: 16/255.0, blue: 19/255.0)
    static let surfaceElevated = Color(red: 23/255.0, green: 25/255.0, blue: 29/255.0)
    static let stroke = Color(red: 35/255.0, green: 37/255.0, blue: 43/255.0)
    static let cobalt = Color(red: 0/255.0, green: 71/255.0, blue: 255/255.0)
    static let accentText = Color(red: 91/255.0, green: 140/255.0, blue: 255/255.0)
    static let emerald = Color(red: 52/255.0, green: 199/255.0, blue: 89/255.0)
    static let amber = Color(red: 245/255.0, green: 158/255.0, blue: 11/255.0)
    static let crimson = Color(red: 255/255.0, green: 107/255.0, blue: 107/255.0)
    static let textPrimary = Color(red: 245/255.0, green: 245/255.0, blue: 247/255.0)
    static let textSecondary = Color(red: 161/255.0, green: 161/255.0, blue: 166/255.0)
}

// MARK: - ReplayKit System Broadcast Picker Wrapper

/// Native SwiftUI wrapper around `RPSystemBroadcastPickerView` pinned directly to the
/// `MirrorBridgeBroadcast` ReplayKit Broadcast Upload Extension.
struct SystemBroadcastPickerRepresentable: UIViewRepresentable {
    let preferredExtension: String
    var showsMicrophoneButton: Bool = true
    var tintColor: UIColor = UIColor(StudioTheme.accentText)

    func makeUIView(context: Context) -> RPSystemBroadcastPickerView {
        let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
        picker.preferredExtension = preferredExtension
        picker.showsMicrophoneButton = showsMicrophoneButton
        picker.backgroundColor = .clear
        applyTint(to: picker)
        return picker
    }

    func updateUIView(_ uiView: RPSystemBroadcastPickerView, context: Context) {
        uiView.preferredExtension = preferredExtension
        uiView.showsMicrophoneButton = showsMicrophoneButton
        applyTint(to: uiView)
    }

    private func applyTint(to picker: RPSystemBroadcastPickerView) {
        for subview in picker.subviews {
            if let button = subview as? UIButton {
                button.imageView?.tintColor = tintColor
                button.tintColor = tintColor
            }
        }
    }
}

// MARK: - Fullscreen Immersive Screen Viewer

struct ScreenViewerView: View {
    @ObservedObject var client: BridgeClient
    @ObservedObject var audioEngine: AudioEngine
    @Environment(\.dismiss) private var dismiss

    @State private var aspectFill = false
    @State private var isHUDHidden = false
    @State private var zoomScale: CGFloat = 1.0
    @State private var lastZoomScale: CGFloat = 1.0

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()

            // Main PC screen canvas or opaque privacy shield.
            Group {
                if client.isShutterActive {
                    PrivacyShutterShieldView()
                        .transition(.opacity)
                } else if let frame = client.currentFrame {
                    GeometryReader { proxy in
                        Image(uiImage: frame)
                            .resizable()
                            .aspectRatio(contentMode: aspectFill ? .fill : .fit)
                            .frame(width: proxy.size.width, height: proxy.size.height)
                            .scaleEffect(zoomScale)
                            .clipped()
                    }
                    .ignoresSafeArea()
                } else {
                    WaitingForFrameView(state: client.state)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .simultaneousGesture(
                MagnificationGesture()
                    .onChanged { value in
                        guard !client.isShutterActive, client.currentFrame != nil else { return }
                        zoomScale = min(max(lastZoomScale * value, 1.0), 4.0)
                    }
                    .onEnded { _ in
                        lastZoomScale = zoomScale
                    }
            )
            .onTapGesture(count: 2) {
                guard !client.isShutterActive else { return }
                withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                    if zoomScale > 1.05 {
                        zoomScale = 1.0
                        lastZoomScale = 1.0
                    } else {
                        aspectFill.toggle()
                    }
                }
            }
            .onTapGesture(count: 1) {
                withAnimation(.easeInOut(duration: 0.2)) {
                    isHUDHidden.toggle()
                }
            }

            // Floating HUD Overlay
            if !isHUDHidden {
                VStack {
                    topTelemetryBar
                        .padding(.horizontal, 16)
                        .padding(.top, 8)

                    Spacer()

                    bottomControlDock
                        .padding(.horizontal, 16)
                        .padding(.bottom, 16)
                }
                .transition(.opacity)
            }
        }
        // Leave only the picture on screen a few seconds after the controls appear.
        .task(id: "\(isHUDHidden)\(client.currentFrame != nil)\(aspectFill)\(audioEngine.isPlaybackMuted)") {
            guard !isHUDHidden, client.currentFrame != nil else { return }
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.3)) { isHUDHidden = true }
        }
        .statusBarHidden(isHUDHidden)
        .persistentSystemOverlays(.hidden)
        .onAppear {
            UIApplication.shared.isIdleTimerDisabled = true
            client.syncSharedAppGroupConfig()
        }
        .onDisappear {
            UIApplication.shared.isIdleTimerDisabled = client.state.isConnected
        }
    }

    // MARK: - Top Telemetry Pill

    private var topTelemetryBar: some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                Circle()
                    .fill(statusDotColor)
                    .frame(width: 8, height: 8)
                    .shadow(color: statusDotColor.opacity(0.8), radius: 4)

                Text(client.state.connectedHostName ?? (client.host.isEmpty ? "MirrorBridge" : client.host))
                    .font(.caption.weight(.semibold))
                    .foregroundColor(StudioTheme.textPrimary)
                    .lineLimit(1)

                Divider()
                    .frame(height: 12)
                    .background(Color.white.opacity(0.2))

                Text(String(format: "%.1f FPS", client.currentFPS))
                    .font(.caption2.monospacedDigit().weight(.medium))
                    .foregroundColor(StudioTheme.accentText)

                if let rtt = client.latencyMs {
                    Text("\(rtt) ms")
                        .font(.caption2.monospacedDigit().weight(.medium))
                        .foregroundColor(rtt < 40 ? StudioTheme.emerald : StudioTheme.amber)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(.ultraThinMaterial, in: Capsule())
            .overlay(Capsule().stroke(StudioTheme.stroke, lineWidth: 1))

            Spacer()

            if client.isReplayKitActive {
                HStack(spacing: 6) {
                    Circle()
                        .fill(StudioTheme.crimson)
                        .frame(width: 7, height: 7)
                    Text("AI AUDIO")
                        .font(.caption2.weight(.bold))
                        .foregroundColor(.white)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(StudioTheme.crimson.opacity(0.25), in: Capsule())
                .overlay(Capsule().stroke(StudioTheme.crimson.opacity(0.7), lineWidth: 1))
            }
        }
    }

    // MARK: - Floating Bottom Control Dock

    private var bottomControlDock: some View {
        HStack(spacing: 14) {
            // Fit / Fill Aspect Ratio Toggle
            Button {
                withAnimation(.easeInOut(duration: 0.2)) {
                    aspectFill.toggle()
                    zoomScale = 1.0
                    lastZoomScale = 1.0
                }
            } label: {
                VStack(spacing: 3) {
                    Image(systemName: aspectFill
                        ? "arrow.down.right.and.arrow.up.left"
                        : "arrow.up.left.and.arrow.down.right")
                        .font(.system(size: 16, weight: .semibold))
                    Text(aspectFill ? "Fill" : "Fit")
                        .font(.caption2.weight(.medium))
                }
                .foregroundColor(StudioTheme.textPrimary)
                .frame(width: 52, height: 48)
            }

            // PC Mic Audio Mute Toggle
            Button {
                audioEngine.isPlaybackMuted.toggle()
            } label: {
                VStack(spacing: 3) {
                    Image(systemName: audioEngine.isPlaybackMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                        .font(.system(size: 16, weight: .semibold))
                    Text(audioEngine.isPlaybackMuted ? "Muted" : "PC Mic")
                        .font(.caption2.weight(.medium))
                }
                .foregroundColor(audioEngine.isPlaybackMuted ? StudioTheme.amber : StudioTheme.accentText)
                .frame(width: 56, height: 48)
            }

            // Native ReplayKit Broadcast Picker for AI Audio Capture
            VStack(spacing: 2) {
                ZStack {
                    Circle()
                        .fill(client.isReplayKitActive ? StudioTheme.crimson.opacity(0.22) : StudioTheme.accentText.opacity(0.16))
                        .frame(width: 34, height: 34)
                        .overlay(
                            Circle()
                                .stroke(client.isReplayKitActive ? StudioTheme.crimson : StudioTheme.accentText, lineWidth: 1.2)
                        )
                    SystemBroadcastPickerRepresentable(
                        preferredExtension: MirrorBridgeAppGroup.broadcastExtensionBundleID,
                        showsMicrophoneButton: true
                    )
                    .frame(width: 34, height: 34)
                }
                Text(client.isReplayKitActive ? "Live" : "Audio")
                    .font(.caption2.weight(.medium))
                    .foregroundColor(client.isReplayKitActive ? StudioTheme.crimson : StudioTheme.textPrimary)
            }
            .frame(width: 54, height: 48)

            // Hide HUD for clean AI screen sharing
            Button {
                withAnimation(.easeInOut(duration: 0.2)) {
                    isHUDHidden = true
                }
            } label: {
                VStack(spacing: 3) {
                    Image(systemName: "eye.slash")
                        .font(.system(size: 16, weight: .semibold))
                    Text("Clean")
                        .font(.caption2.weight(.medium))
                }
                .foregroundColor(StudioTheme.textPrimary)
                .frame(width: 52, height: 48)
            }

            // Close Viewer (returns to Hub while optionally keeping or closing session)
            Button {
                dismiss()
            } label: {
                VStack(spacing: 3) {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 18, weight: .semibold))
                    Text("Close")
                        .font(.caption2.weight(.medium))
                }
                .foregroundColor(StudioTheme.textSecondary)
                .frame(width: 52, height: 48)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .stroke(StudioTheme.stroke, lineWidth: 1)
        )
    }

    private var statusDotColor: Color {
        if client.isShutterActive { return StudioTheme.amber }
        if client.state.isConnected { return StudioTheme.emerald }
        if client.state.isBusy { return StudioTheme.accentText }
        return StudioTheme.crimson
    }
}

// MARK: - Privacy Shutter Shield & Waiting States

private struct PrivacyShutterShieldView: View {
    var body: some View {
        ZStack {
            StudioTheme.obsidian.ignoresSafeArea()

            VStack(spacing: 18) {
                ZStack {
                    Circle()
                        .fill(StudioTheme.amber.opacity(0.14))
                        .frame(width: 88, height: 88)
                    Circle()
                        .stroke(StudioTheme.amber.opacity(0.65), lineWidth: 1.5)
                        .frame(width: 88, height: 88)
                    Image(systemName: "eye.slash.fill")
                        .font(.system(size: 36, weight: .semibold))
                        .foregroundColor(StudioTheme.amber)
                }

                Text("PRIVACY SHUTTER ACTIVE")
                    .font(.headline.weight(.bold))
                    .tracking(1.4)
                    .foregroundColor(StudioTheme.amber)

                Text("Last desktop frame cleared.\nYour PC screen is hidden from Gemini / ChatGPT Screen Share.")
                    .font(.subheadline)
                    .multilineTextAlignment(.center)
                    .foregroundColor(StudioTheme.textSecondary)
                    .padding(.horizontal, 36)
            }
        }
    }
}

private struct WaitingForFrameView: View {
    let state: BridgeConnectionState

    var body: some View {
        VStack(spacing: 16) {
            ProgressView()
                .tint(StudioTheme.accentText)
                .scaleEffect(1.2)

            switch state {
            case .connected(let hostName, _, _):
                Text("Connected to \(hostName)")
                    .font(.headline)
                    .foregroundColor(StudioTheme.textPrimary)
                Text("Waiting for desktop screen frames...")
                    .font(.subheadline)
                    .foregroundColor(StudioTheme.textSecondary)
            case .connecting, .authenticating:
                Text("Authenticating with PC...")
                    .font(.headline)
                    .foregroundColor(StudioTheme.textPrimary)
            case .error(let msg):
                Text(msg)
                    .font(.subheadline)
                    .foregroundColor(StudioTheme.amber)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 32)
            case .disconnected:
                Text("Disconnected")
                    .font(.headline)
                    .foregroundColor(StudioTheme.textSecondary)
            }
        }
    }
}
