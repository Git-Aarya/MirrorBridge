import SwiftUI
import UIKit
import MirrorBridgeCore

@main
struct MirrorBridgeApp: App {
    @StateObject private var discovery = DiscoveryService()
    @StateObject private var client = BridgeClient()
    @StateObject private var audioEngine = AudioEngine()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            ContentView(
                discovery: discovery,
                client: client,
                audioEngine: audioEngine
            )
            .preferredColorScheme(.dark)
            .onAppear {
                wireAudioBridge()
                discovery.start()
            }
            .onOpenURL { url in
                handleIncomingURL(url)
            }
            .onChange(of: client.state) { newState in
                if newState.isConnected {
                    audioEngine.start()
                    UIApplication.shared.isIdleTimerDisabled = true
                } else if case .disconnected = newState {
                    audioEngine.stop()
                    UIApplication.shared.isIdleTimerDisabled = false
                }
            }
            .onChange(of: scenePhase) { newPhase in
                switch newPhase {
                case .active:
                    audioEngine.refreshCurrentAudioRoute()
                    client.refreshReplayKitStatusFromAppGroup()
                    UIApplication.shared.isIdleTimerDisabled = client.state.isConnected
                    if !discovery.isScanning {
                        discovery.start()
                    }
                case .background:
                    // Keep AVAudioEngine alive when connected so background audio mode preserves
                    // PC mic playback + WebSocket bridge while user opens Gemini Live / ChatGPT.
                    UIApplication.shared.isIdleTimerDisabled = false
                case .inactive:
                    break
                @unknown default:
                    break
                }
            }
        }
    }

    private func wireAudioBridge() {
        client.onIncomingAudioPCMic = { [weak audioEngine] pcmData in
            audioEngine?.enqueueIncomingPCMicAudio(pcmData)
        }
        audioEngine.onCapturedAudioPCM = { [weak client] pcmData in
            client?.sendPhoneAIAudio(pcmData)
        }
    }

    private func handleIncomingURL(_ url: URL) {
        guard let pairing = try? PairingURI.parse(url.absoluteString) else { return }
        client.applyPairingURI(pairing, autoConnect: true)
    }
}
