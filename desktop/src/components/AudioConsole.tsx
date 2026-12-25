import React from "react";
import {
  Bluetooth,
  Captions,
  Headphones,
  Mic,
  MicOff,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  Volume2,
  VolumeX,
} from "lucide-react";
import type {
  AudioDevicesResponse,
  BridgeConfig,
  ConnectedClientInfo,
  SettingsPane,
  TelemetrySnapshot,
} from "../types";

interface Props {
  config: BridgeConfig;
  devices: AudioDevicesResponse;
  activeInputDevice: string;
  activeOutputDevice: string;
  activePassthroughDevice: string | null;
  directLiveActive: boolean;
  micRms: number;
  speakerRms: number;
  ambientFloor: number;
  effectiveGate: number;
  gateOpen: boolean;
  calibratingGate: boolean;
  btGuardActive: boolean;
  btSinkMuted: boolean;
  micPermission: TelemetrySnapshot["mic_permission"];
  onOpenSettings: (pane: SettingsPane) => void;
  captionsVisible: boolean;
  jitterMs: number;
  txPackets: number;
  rxPackets: number;
  client: ConnectedClientInfo | null;
  onPatchConfig: (patch: Partial<BridgeConfig>) => void;
  onPttChange: (pressed: boolean) => void;
  onCalibrateGate: () => void;
  onToggleBtMute: () => void;
  onToggleCaptions: () => void;
  onTestCaption: () => void;
  onRefreshDevices: () => void;
}

export const AudioConsole: React.FC<Props> = ({
  config,
  devices,
  activeInputDevice,
  activeOutputDevice,
  activePassthroughDevice,
  directLiveActive,
  micRms,
  speakerRms,
  ambientFloor,
  effectiveGate,
  gateOpen,
  calibratingGate,
  btGuardActive,
  btSinkMuted,
  micPermission,
  onOpenSettings,
  captionsVisible,
  jitterMs,
  txPackets,
  rxPackets,
  client,
  onPatchConfig,
  onPttChange,
  onCalibrateGate,
  onToggleBtMute,
  onToggleCaptions,
  onTestCaption,
  onRefreshDevices,
}) => {
  const micPct = Math.min(100, Math.round(Math.pow(micRms, 0.55) * 100));
  const spkPct = Math.min(100, Math.round(Math.pow(speakerRms, 0.55) * 100));
  const gatePct = Math.min(100, Math.round(Math.pow(effectiveGate, 0.55) * 100));

  const ytIsolated = Boolean(
    client?.status.youtube_excluded || client?.status.lsposed_connected,
  );

  const gateFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, config.mic_noise_gate / 0.22))})`;
  const micGainFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, (config.mic_gain - 0.2) / 2.0))})`;
  const outGainFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, config.output_gain / 2.0))})`;

  return (
    <section className="panel" data-glow="" style={{ flexShrink: 0 }}>
      <div className="panel-header">
        <div className="panel-title">
          <Headphones size={14} color="var(--success)" />
          Bidirectional Headset Audio Console (16 kHz Low-Latency PCM)
        </div>
        <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
          {btGuardActive && (
            <>
              <button
                className={`btn-sm ${btSinkMuted ? "btn-danger-solid" : "btn-ok"}`}
                onClick={onToggleBtMute}
                title="Mute or unmute only the Bluetooth audio coming from your phone"
              >
                {btSinkMuted ? <VolumeX size={11} /> : <Bluetooth size={11} />}
                {btSinkMuted ? "BT Muted" : "Mute BT"}
              </button>
              <span
                className="cap-pill on"
                title="Bluetooth Audio Guard is active: enforces noise gate >= 120 to prevent Bluetooth voice breakdown"
              >
                BT Guard ≥120
              </span>
            </>
          )}
          <span className={`cap-pill ${ytIsolated ? "on" : ""}`}>
            <ShieldCheck size={10} style={{ display: "inline", marginRight: 4 }} />
            {client?.status.lsposed_connected
              ? "LSPosed Hardware Audio Hook"
              : client?.status.youtube_excluded
                ? "YouTube UID Excluded"
                : "Audio Bridge Ready"}
          </span>
          <button className="btn-sm" onClick={onRefreshDevices} title="Rescan audio devices">
            <RefreshCw size={12} />
          </button>
        </div>
      </div>

      <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <div className="audio-grid">
          {/* Channel 1: PC Mic -> Phone AI */}
          <div className="audio-channel">
            <div className="channel-head" style={{ flexWrap: "wrap" }}>
              <div className="channel-title" style={{ color: "var(--accent-text)", whiteSpace: "nowrap" }}>
                {config.mic_muted ? <MicOff size={14} color="var(--error)" /> : <Mic size={14} />}
                PC Mic → AI
              </div>
              <div style={{ display: "flex", gap: 4 }}>
                <button
                  className={`btn-sm ${config.auto_noise_gate ? "btn-active" : ""}`}
                  onClick={() =>
                    onPatchConfig({ auto_noise_gate: !config.auto_noise_gate })
                  }
                  title="Automatically tracks room noise floor & enforces smooth 280 ms hysteresis hold"
                >
                  Auto
                </button>
                <button
                  className={`btn-sm ${calibratingGate ? "btn-accent" : ""}`}
                  onClick={onCalibrateGate}
                  disabled={calibratingGate}
                  title="Measure 2 seconds of quiet room noise and auto-tune Noise Gate"
                >
                  <SlidersHorizontal size={11} />
                  {calibratingGate ? "..." : "Cal"}
                </button>
                <button
                  className={`btn-sm ${config.mic_muted ? "btn-danger-solid" : ""}`}
                  onClick={() => onPatchConfig({ mic_muted: !config.mic_muted })}
                >
                  {config.mic_muted ? "Muted" : "Mute"}
                </button>
                <button
                  className={`btn-sm ${config.ptt_mode ? "btn-active" : ""}`}
                  onClick={() => onPatchConfig({ ptt_mode: !config.ptt_mode })}
                  title="Switch between Always-On Voice Activity and Push-to-Talk"
                >
                  {config.ptt_mode ? "PTT" : "Open"}
                </button>
              </div>
            </div>

            <select
              value={config.audio_input_device ?? ""}
              onChange={(e) =>
                onPatchConfig({
                  audio_input_device: e.target.value === "" ? null : e.target.value,
                })
              }
            >
              <option value="">System Default Microphone (Auto-Switch)</option>
              {devices.inputs.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} ({Math.round(d.sample_rate / 1000)}kHz)
                  {d.is_default ? " ★" : ""}
                </option>
              ))}
            </select>

            {activeInputDevice && (
              <div
                style={{
                  fontSize: 10.5,
                  fontFamily: "var(--mono)",
                  color: "var(--text-secondary)",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
                title={`Active capture mic: ${activeInputDevice}`}
              >
                LIVE MIC: <span style={{ color: "var(--text-primary)" }}>{activeInputDevice}</span>
              </div>
            )}

            <div className="field" style={{ gap: 4 }}>
              <label>
                Phone Mic Pass-Through
                <span
                  className="val"
                  style={{
                    color: directLiveActive || client?.status.lsposed_connected
                      ? "var(--success)"
                      : activePassthroughDevice
                        ? "var(--accent-text)"
                        : "var(--text-tertiary)",
                  }}
                >
                  {directLiveActive
                    ? "Direct Live"
                    : client?.status.lsposed_connected
                      ? "LSPosed Hook"
                      : activePassthroughDevice
                        ? "Active"
                        : "Off"}
                </span>
              </label>
              <select
                value={config.mic_passthrough_device ?? ""}
                onChange={(e) =>
                  onPatchConfig({
                    mic_passthrough_device: e.target.value === "" ? null : e.target.value,
                  })
                }
                title="Routes your PC headphones mic live to a separate speaker next to your phone, a 3.5mm/USB-C audio cable, or a Bluetooth Hands-Free AG endpoint"
              >
                <option value="">Off — WebSocket / Direct Live / Rooted LSPosed</option>
                {devices.outputs.map((d) => {
                  const isSameAsHeadset =
                    activeOutputDevice.trim().toLowerCase() === d.name.trim().toLowerCase();
                  return (
                    <option key={d.name} value={d.name} disabled={isSameAsHeadset}>
                      {d.name}
                      {isSameAsHeadset ? " (Active Headset — blocked to avoid feedback)" : ""}
                    </option>
                  );
                })}
              </select>
            </div>

            {btGuardActive && !directLiveActive && !client?.status.lsposed_connected && !activePassthroughDevice && (
              <div
                style={{
                  fontSize: 11,
                  lineHeight: 1.45,
                  color: "var(--warn)",
                  background: "var(--warn-soft)",
                  border: "1px solid rgba(245, 158, 11, 0.3)",
                  borderRadius: 10,
                  padding: "7px 10px",
                }}
              >
                Bluetooth Audio Sink is 1-way (Phone → PC). Unrooted phones keep using the phone
                mic unless you pick a <strong>Phone Mic Pass-Through</strong> output above (e.g.
                Laptop Speakers next to your phone or a 3.5mm/USB-C cable) or use{" "}
                <strong>Direct Live</strong>.
              </div>
            )}

            {micPermission === "denied" && (
              <button className="btn-sm btn-danger" onClick={() => onOpenSettings("microphone")}>
                <MicOff size={11} /> Microphone blocked by macOS. Open Settings
              </button>
            )}

            <div
              className="vu-track"
              title="Live PC mic input level (amber line = active effective noise gate)"
            >
              <div className="vu-gate-marker" style={{ left: `${gatePct}%` }} />
              <div className="vu-fill mic" style={{ width: `${micPct}%` }} />
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <div className="field">
                <label>
                  Noise Gate{" "}
                  <span className="val">
                    {Math.round(config.mic_noise_gate * 1000)}
                    {Math.round(effectiveGate * 1000) >
                    Math.round(config.mic_noise_gate * 1000)
                      ? ` (eff ${Math.round(effectiveGate * 1000)})`
                      : ""}
                  </span>
                </label>
                <input
                  type="range"
                  min={0}
                  max={0.22}
                  step={0.005}
                  value={config.mic_noise_gate}
                  style={{ "--fill": gateFill } as React.CSSProperties}
                  onChange={(e) =>
                    onPatchConfig({ mic_noise_gate: Number(e.target.value) })
                  }
                />
              </div>
              <div className="field">
                <label>
                  Mic Gain <span className="val">{Math.round(config.mic_gain * 100)}%</span>
                </label>
                <input
                  type="range"
                  min={0.2}
                  max={2.2}
                  step={0.05}
                  value={config.mic_gain}
                  style={{ "--fill": micGainFill } as React.CSSProperties}
                  onChange={(e) => onPatchConfig({ mic_gain: Number(e.target.value) })}
                />
              </div>
            </div>

            {config.ptt_mode ? (
              <button
                className={config.ptt_pressed ? "btn-accent" : ""}
                onMouseDown={() => onPttChange(true)}
                onMouseUp={() => onPttChange(false)}
                onMouseLeave={() => onPttChange(false)}
              >
                <Mic size={13} />
                {config.ptt_pressed ? "Transmitting to AI..." : "Hold to Talk to AI"}
              </button>
            ) : (
              <div
                style={{
                  fontSize: 11,
                  color: "var(--text-muted)",
                  fontFamily: "var(--mono)",
                  display: "flex",
                  justifyContent: "space-between",
                }}
              >
                <span>
                  FLOOR: {Math.round(ambientFloor * 1000)} • TX: {txPackets.toLocaleString()}
                </span>
                <span style={{ color: gateOpen ? "var(--success)" : "var(--text-muted)" }}>
                  {gateOpen ? "GATE OPEN" : "GATE CLOSED"}
                </span>
              </div>
            )}
          </div>

          {/* Channel 2: Phone AI Voice -> PC Headset */}
          <div className="audio-channel">
            <div className="channel-head" style={{ flexWrap: "wrap" }}>
              <div className="channel-title" style={{ color: "var(--success)", whiteSpace: "nowrap" }}>
                {config.phone_to_pc_enabled ? (
                  <Volume2 size={14} />
                ) : (
                  <VolumeX size={14} color="var(--error)" />
                )}
                AI Voice → Headset
              </div>
              <button
                className={`btn-sm ${config.phone_to_pc_enabled ? "btn-ok" : "btn-danger"}`}
                onClick={() =>
                  onPatchConfig({ phone_to_pc_enabled: !config.phone_to_pc_enabled })
                }
              >
                {config.phone_to_pc_enabled ? "Headset ON" : "Muted"}
              </button>
            </div>

            <select
              value={config.audio_output_device ?? ""}
              onChange={(e) =>
                onPatchConfig({
                  audio_output_device: e.target.value === "" ? null : e.target.value,
                })
              }
            >
              <option value="">System Default Headset / Speakers (Auto-Switch)</option>
              {devices.outputs.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} ({Math.round(d.sample_rate / 1000)}kHz)
                  {d.is_default ? " ★" : ""}
                </option>
              ))}
            </select>

            {activeOutputDevice && (
              <div
                style={{
                  fontSize: 10.5,
                  fontFamily: "var(--mono)",
                  color: "var(--text-secondary)",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
                title={`Active headset output: ${activeOutputDevice}`}
              >
                LIVE OUT: <span style={{ color: "var(--text-primary)" }}>{activeOutputDevice}</span>
              </div>
            )}

            <div className="vu-track" title="Live incoming AI voice level played to PC headset">
              <div className="vu-fill spk" style={{ width: `${spkPct}%` }} />
            </div>

            <div className="field">
              <label>
                Headset Return Volume{" "}
                <span className="val">{Math.round(config.output_gain * 100)}%</span>
              </label>
              <input
                type="range"
                min={0}
                max={2.0}
                step={0.05}
                value={config.output_gain}
                style={{ "--fill": outGainFill } as React.CSSProperties}
                onChange={(e) => onPatchConfig({ output_gain: Number(e.target.value) })}
              />
            </div>

            <div
              style={{
                fontSize: 11,
                color: "var(--text-muted)",
                fontFamily: "var(--mono)",
                display: "flex",
                justifyContent: "space-between",
              }}
            >
              <span>RX: {rxPackets.toLocaleString()} pkts</span>
              <span>JITTER BUF: {jitterMs.toFixed(0)} ms</span>
            </div>
          </div>
        </div>

        {/* Optional Draggable Floating PC Caption Overlay Strip */}
        <div className="device-row" style={{ padding: "8px 11px" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 9 }}>
            <Captions size={15} color={captionsVisible ? "var(--accent-text)" : "var(--text-tertiary)"} />
            <div>
              <div style={{ fontWeight: 700, fontSize: 12 }}>
                Floating AI Text Overlay{" "}
                <span className="os-tag" style={{ marginLeft: 4 }}>
                  Optional • Draggable
                </span>
              </div>
              <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                Minimal text-only overlay pulled live from Gemini/ChatGPT via the Android app (Ctrl+Shift+C)
              </div>
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            {captionsVisible && (
              <button className="btn-sm" onClick={onTestCaption}>
                Test Pop-up
              </button>
            )}
            <button
              className={`btn-sm ${captionsVisible ? "btn-active" : "btn-accent"}`}
              onClick={onToggleCaptions}
            >
              {captionsVisible ? "Hide Overlay" : "Show Overlay"}
            </button>
          </div>
        </div>
      </div>
    </section>
  );
};
