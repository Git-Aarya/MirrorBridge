import React, { useCallback, useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronUp, Terminal } from "lucide-react";
import { bridgeApi } from "./bridgeApi";
import { ArchytasLight } from "./components/ArchytasLight";
import { AudioConsole } from "./components/AudioConsole";
import { PairingPanel } from "./components/PairingPanel";
import { PlatformMatrixModal } from "./components/PlatformMatrixModal";
import { PointerModeModal } from "./components/PointerModeModal";
import { ScreenPreviewPanel } from "./components/ScreenPreviewPanel";
import { TopStatusBar } from "./components/TopStatusBar";
import type {
  AdbStatus,
  AudioDevicesResponse,
  BluetoothSinkStatus,
  BridgeConfig,
  DirectLiveStartRequest,
  LogEntry,
  MonitorInfo,
  WindowInfo,
  PairingInfo,
  PreviewFrameResponse,
  SettingsPane,
  TelemetrySnapshot,
} from "./types";

export const App: React.FC = () => {
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot | null>(null);
  const [pairing, setPairing] = useState<PairingInfo | null>(null);
  const [preview, setPreview] = useState<PreviewFrameResponse | null>(null);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [audioDevices, setAudioDevices] = useState<AudioDevicesResponse>({
    inputs: [],
    outputs: [],
  });
  const [adb, setAdb] = useState<AdbStatus | null>(null);
  const [bluetooth, setBluetooth] = useState<BluetoothSinkStatus | null>(null);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [logsOpen, setLogsOpen] = useState(false);
  const [matrixOpen, setMatrixOpen] = useState(false);
  const [pointerOpen, setPointerOpen] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const telemetryRef = useRef<TelemetrySnapshot | null>(null);
  const lastFrameTsRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  telemetryRef.current = telemetry;

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 3200);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const refreshMonitors = useCallback(async () => {
    try {
      setMonitors(await bridgeApi.getMonitors());
      setWindows(await bridgeApi.getWindows().catch(() => []));
    } catch {
      /* ignore on headless */
    }
  }, []);

  const refreshAudioDevices = useCallback(async () => {
    try {
      setAudioDevices(await bridgeApi.getAudioDevices());
    } catch {
      /* ignore */
    }
  }, []);

  const refreshAdb = useCallback(async () => {
    try {
      setAdb(await bridgeApi.getAdbInfo());
    } catch {
      /* ignore */
    }
  }, []);

  const refreshBluetooth = useCallback(async () => {
    try {
      setBluetooth(await bridgeApi.getBluetoothStatus());
    } catch {
      /* ignore */
    }
  }, []);

  const patchConfig = useCallback(async (patch: Partial<BridgeConfig>) => {
    const curr = telemetryRef.current;
    if (!curr) return;
    const next: BridgeConfig = { ...curr.config, ...patch };
    const updated = await bridgeApi.updateConfig(next);
    setTelemetry(updated);
  }, []);

  // Initial load
  useEffect(() => {
    bridgeApi.getTelemetry().then(setTelemetry);
    bridgeApi.getPairingInfo().then(setPairing);
    refreshMonitors();
    refreshAudioDevices();
    refreshAdb();
    refreshBluetooth();
    bridgeApi.getLogs().then(setLogs);
  }, [refreshMonitors, refreshAudioDevices, refreshAdb, refreshBluetooth]);

  // Live telemetry & VU meter polling (200 ms)
  useEffect(() => {
    const id = window.setInterval(() => {
      bridgeApi.getTelemetry().then(setTelemetry).catch(() => {});
    }, 200);
    return () => window.clearInterval(id);
  }, []);

  // Live preview frame polling (280 ms) — skips base64 decode & re-render when timestamp unchanged
  useEffect(() => {
    let active = true;
    const id = window.setInterval(() => {
      bridgeApi
        .getLatestFrame(lastFrameTsRef.current)
        .then((f) => {
          if (!active) return;
          if (!f) {
            lastFrameTsRef.current = null;
            setPreview(null);
            return;
          }
          if (f.unchanged) return;
          lastFrameTsRef.current = f.timestamp_ms;
          setPreview(f);
        })
        .catch(() => {});
    }, 280);
    return () => {
      active = false;
      window.clearInterval(id);
    };
  }, []);

  // A headset connected or disconnected: refresh the device lists
  const audioDeviceRev = telemetry?.audio_device_rev ?? 0;
  useEffect(() => {
    if (audioDeviceRev > 0) refreshAudioDevices();
  }, [audioDeviceRev, refreshAudioDevices]);

  const openSettings = useCallback(
    (pane: SettingsPane) => {
      bridgeApi.openSystemSettings(pane).catch((err) => showToast(String(err)));
    },
    [showToast],
  );

  // Rolling diagnostic logs (1.5 s)
  useEffect(() => {
    const id = window.setInterval(() => {
      bridgeApi.getLogs().then(setLogs).catch(() => {});
    }, 1500);
    return () => window.clearInterval(id);
  }, []);

  const toggleCaptions = useCallback(async () => {
    const curr = telemetryRef.current;
    if (!curr) return;
    try {
      const nextVisible = !curr.caption_overlay_visible;
      await bridgeApi.setCaptionOverlayVisible(nextVisible);
      setTelemetry(await bridgeApi.getTelemetry());
      showToast(
        nextVisible
          ? "Floating AI Captions Overlay enabled — drag anywhere on screen"
          : "Floating AI Captions Overlay hidden",
      );
    } catch (err) {
      showToast(String(err));
    }
  }, [showToast]);

  const togglePointerMode = useCallback(async () => {
    const curr = telemetryRef.current;
    if (!curr) return;
    try {
      const nextEnabled = !curr.pointer_mode_enabled;
      await bridgeApi.setPointerEnabled(nextEnabled);
      setTelemetry(await bridgeApi.getTelemetry());
      refreshBluetooth();
      showToast(
        nextEnabled
          ? `Pointer Mode enabled (${curr.pointer_grid_label})`
          : "Pointer Mode disabled — audio restored",
      );
    } catch (err) {
      showToast(String(err));
    }
  }, [showToast, refreshBluetooth]);

  // Global hotkeys (registered once): Ctrl+Shift+P = Shutter, Ctrl+Shift+C = Captions, Ctrl+Shift+G = Pointer
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "p") {
        e.preventDefault();
        const curr = telemetryRef.current;
        if (curr) {
          patchConfig({ shutter_active: !curr.config.shutter_active });
        }
      } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "c") {
        e.preventDefault();
        toggleCaptions();
      } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "g") {
        e.preventDefault();
        togglePointerMode();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [patchConfig, toggleCaptions, togglePointerMode]);

  if (!telemetry) {
    return (
      <div
        className="app-shell"
        style={{ alignItems: "center", justifyContent: "center", color: "var(--text-secondary)" }}
      >
        Initializing MirrorBridge native engine...
      </div>
    );
  }

  return (
    <div className="app-shell">
      <ArchytasLight />
      <TopStatusBar
        telemetry={telemetry}
        onToggleShutter={() =>
          patchConfig({ shutter_active: !telemetry.config.shutter_active })
        }
        onToggleStreaming={async () => {
          const next = await bridgeApi.setStreamingActive(!telemetry.streaming_active);
          setTelemetry(next);
        }}
        onToggleCaptions={toggleCaptions}
        onOpenPointer={() => setPointerOpen(true)}
        onOpenMatrix={() => setMatrixOpen(true)}
      />

      <main className="workspace-grid">
        <div className="left-column">
          <ScreenPreviewPanel
            config={telemetry.config}
            monitors={monitors}
            windows={windows}
            preview={preview}
            framesSent={telemetry.frames_sent}
            framesSkipped={telemetry.frames_skipped}
            streamingActive={telemetry.streaming_active}
            onPatchConfig={patchConfig}
            onRefreshMonitors={refreshMonitors}
            screenPermission={telemetry.screen_permission}
            onOpenSettings={openSettings}
            onRestartApp={() => {
              bridgeApi.restartApp().catch((err) => showToast(String(err)));
            }}
          />

          <AudioConsole
            config={telemetry.config}
            devices={audioDevices}
            activeInputDevice={telemetry.active_input_device}
            activeOutputDevice={telemetry.active_output_device}
            activePassthroughDevice={telemetry.active_passthrough_device}
            directLiveActive={telemetry.direct_live.active}
            micRms={telemetry.mic_rms}
            speakerRms={telemetry.speaker_rms}
            ambientFloor={telemetry.ambient_noise_floor}
            effectiveGate={telemetry.effective_noise_gate}
            gateOpen={telemetry.gate_open}
            calibratingGate={telemetry.calibrating_gate}
            btGuardActive={telemetry.bt_echo_guard_active}
            btSinkMuted={Boolean(bluetooth?.muted)}
            micPermission={telemetry.mic_permission}
            onOpenSettings={openSettings}
            captionsVisible={telemetry.caption_overlay_visible}
            jitterMs={telemetry.jitter_buffer_ms}
            txPackets={telemetry.audio_tx_packets}
            rxPackets={telemetry.audio_rx_packets}
            client={telemetry.connected_client}
            onPatchConfig={patchConfig}
            onPttChange={(pressed) => bridgeApi.setPttPressed(pressed)}
            onCalibrateGate={async () => {
              await bridgeApi.calibrateNoiseGate();
              showToast("Calibrating noise floor for 2 seconds — stay quiet briefly...");
            }}
            onToggleBtMute={async () => {
              const nextMuted = !Boolean(bluetooth?.muted);
              const updated = await bridgeApi.setBluetoothSinkMuted(nextMuted);
              setBluetooth(updated);
              showToast(nextMuted ? "Bluetooth audio sink muted" : "Bluetooth audio sink unmuted");
            }}
            onToggleCaptions={toggleCaptions}
            onTestCaption={async () => {
              await bridgeApi.pushCaptionText(
                "ai",
                "Live captions active — drag this floating bubble anywhere on your PC screen.",
              );
            }}
            onRefreshDevices={refreshAudioDevices}
          />
        </div>

        <div className="right-column">
          <PairingPanel
            pairing={pairing}
            client={telemetry.connected_client}
            adb={adb}
            bluetooth={bluetooth}
            directLive={telemetry.direct_live}
            isMac={telemetry.host_os === "macos"}
            onOpenSettings={openSettings}
            onRotatePin={async () => {
              const next = await bridgeApi.regeneratePin();
              setPairing(next);
              showToast(`New pairing PIN: ${next.pin}`);
            }}
            onCopy={async (text, label) => {
              try {
                await navigator.clipboard.writeText(text);
                showToast(`Copied ${label}`);
              } catch {
                showToast(`Copy failed — select manually`);
              }
            }}
            onRefreshAdb={refreshAdb}
            onEnableUsbTunnel={async (serial) => {
              try {
                const msg = await bridgeApi.adbEnableUsbTunnel(serial);
                showToast(msg);
                refreshAdb();
              } catch (err) {
                showToast(String(err));
              }
            }}
            onSpawnVirtualDisplay={async (serial, targetApp) => {
              try {
                const msg = await bridgeApi.adbSpawnVirtualDisplay(serial, targetApp);
                showToast(msg);
                refreshAdb();
              } catch (err) {
                showToast(String(err));
              }
            }}
            onStopVirtualDisplay={async (serial) => {
              try {
                const msg = await bridgeApi.adbStopVirtualDisplay(serial);
                showToast(msg);
                refreshAdb();
              } catch (err) {
                showToast(String(err));
              }
            }}
            onRefreshBluetooth={refreshBluetooth}
            onConnectBluetooth={async (id, name) => {
              try {
                const msg = await bridgeApi.connectBluetoothSink(id, name);
                showToast(msg);
                refreshBluetooth();
              } catch (err) {
                showToast(String(err));
              }
            }}
            onSetBluetoothVolume={async (volume) => {
              try {
                setBluetooth(await bridgeApi.setBluetoothSinkVolume(volume));
              } catch (err) {
                showToast(String(err));
              }
            }}
            onSetBluetoothMuted={async (muted) => {
              try {
                const updated = await bridgeApi.setBluetoothSinkMuted(muted);
                setBluetooth(updated);
                showToast(muted ? "Bluetooth audio sink muted" : "Bluetooth audio sink unmuted");
              } catch (err) {
                showToast(String(err));
              }
            }}
            onDisconnectBluetooth={async () => {
              await bridgeApi.disconnectBluetoothSink();
              showToast("Bluetooth audio sink disconnected");
              refreshBluetooth();
            }}
            onStartDirectLive={async (req: DirectLiveStartRequest) => {
              try {
                const msg = await bridgeApi.startDirectLive(req);
                showToast(msg);
              } catch (err) {
                showToast(String(err));
              }
            }}
            onStopDirectLive={async () => {
              await bridgeApi.stopDirectLive();
              showToast("Direct Live session stopped");
            }}
          />
        </div>
      </main>

      <footer className="log-drawer">
        <div className="log-drawer-bar" onClick={() => setLogsOpen(!logsOpen)}>
          <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0, overflow: "hidden" }}>
            <Terminal size={12} color="var(--accent-text)" style={{ flexShrink: 0 }} />
            <span style={{ flexShrink: 0 }}>DIAGNOSTICS ({logs.length})</span>
            {logs.length > 0 && (
              <span
                style={{
                  color: "var(--text-secondary)",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                }}
              >
                — {logs[logs.length - 1].message}
              </span>
            )}
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
            <span>Ctrl+Shift+G: Pointer</span>
            <span>•</span>
            <span>Ctrl+Shift+C: Captions</span>
            <span>•</span>
            <span>Ctrl+Shift+P: Shutter</span>
            {logsOpen ? <ChevronDown size={13} /> : <ChevronUp size={13} />}
          </div>
        </div>
        {logsOpen && (
          <div className="log-drawer-body">
            {logs
              .slice()
              .reverse()
              .map((entry, idx) => (
                <div key={`${entry.ts_ms}-${idx}`} className="log-line">
                  <span style={{ color: "var(--text-muted)" }}>
                    {new Date(entry.ts_ms).toLocaleTimeString()}
                  </span>
                  <span className={`lvl-${entry.level}`}>
                    [{entry.level.toUpperCase()}/{entry.category}]
                  </span>
                  <span>{entry.message}</span>
                </div>
              ))}
          </div>
        )}
      </footer>

      {matrixOpen && <PlatformMatrixModal onClose={() => setMatrixOpen(false)} />}
      {pointerOpen && (
        <PointerModeModal
          outputDevices={audioDevices.outputs}
          onClose={() => setPointerOpen(false)}
          onStateChanged={() => {
            bridgeApi.getTelemetry().then(setTelemetry).catch(() => {});
            refreshBluetooth();
          }}
          onCopy={async (text, label) => {
            try {
              await navigator.clipboard.writeText(text);
              showToast(`Copied ${label}`);
            } catch {
              showToast("Copy failed — select manually");
            }
          }}
          onToast={showToast}
        />
      )}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
};

export default App;
