import React from "react";
import { Headphones, Mic, MicOff, RefreshCw, ShieldCheck, Volume2, VolumeX } from "lucide-react";
import type {
  AudioDevicesResponse,
  BridgeConfig,
  ConnectedClientInfo,
} from "../types";

interface Props {
  config: BridgeConfig;
  devices: AudioDevicesResponse;
  micRms: number;
  speakerRms: number;
  jitterMs: number;
  txPackets: number;
  rxPackets: number;
  client: ConnectedClientInfo | null;
  onPatchConfig: (patch: Partial<BridgeConfig>) => void;
  onPttChange: (pressed: boolean) => void;
  onRefreshDevices: () => void;
}

export const AudioConsole: React.FC<Props> = ({
  config,
  devices,
  micRms,
  speakerRms,
  jitterMs,
  txPackets,
  rxPackets,
  client,
  onPatchConfig,
  onPttChange,
  onRefreshDevices,
}) => {
  const micPct = Math.min(100, Math.round(Math.pow(micRms, 0.55) * 100));
  const spkPct = Math.min(100, Math.round(Math.pow(speakerRms, 0.55) * 100));
  const gatePct = Math.min(100, Math.round(Math.pow(config.mic_noise_gate, 0.55) * 100));

  const ytIsolated = Boolean(
    client?.status.youtube_excluded || client?.status.lsposed_connected,
  );

  return (
    <section className="panel" style={{ flexShrink: 0 }}>
      <div className="panel-header">
        <div className="panel-title">
          <Headphones size={14} color="#34d399" />
          Bidirectional Headset Audio Console (16 kHz Low-Latency PCM)
        </div>
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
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

      <div className="panel-body">
        <div className="audio-grid">
          {/* Channel 1: PC Mic -> Phone AI */}
          <div className="audio-channel">
            <div className="channel-head">
              <div className="channel-title" style={{ color: "#22d3ee" }}>
                {config.mic_muted ? <MicOff size={14} color="#f43f5e" /> : <Mic size={14} />}
                PC Headset Mic → Phone AI
              </div>
              <div style={{ display: "flex", gap: 5 }}>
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
              <option value="">System Default Microphone</option>
              {devices.inputs.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} ({Math.round(d.sample_rate / 1000)}kHz)
                  {d.is_default ? " ★" : ""}
                </option>
              ))}
            </select>

            <div className="vu-track" title="Live PC mic input level (amber line = noise gate)">
              <div className="vu-gate-marker" style={{ left: `${gatePct}%` }} />
              <div className="vu-fill mic" style={{ width: `${micPct}%` }} />
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <div className="field">
                <label>
                  Noise Gate <span className="val">{Math.round(config.mic_noise_gate * 1000)}</span>
                </label>
                <input
                  type="range"
                  min={0}
                  max={0.12}
                  step={0.004}
                  value={config.mic_noise_gate}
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
                <span>TX: {txPackets.toLocaleString()} pkts</span>
                <span>{config.mic_to_phone_enabled ? "ROUTING ACTIVE" : "DISABLED"}</span>
              </div>
            )}
          </div>

          {/* Channel 2: Phone AI Voice -> PC Headset */}
          <div className="audio-channel">
            <div className="channel-head">
              <div className="channel-title" style={{ color: "#34d399" }}>
                {config.phone_to_pc_enabled ? (
                  <Volume2 size={14} />
                ) : (
                  <VolumeX size={14} color="#f43f5e" />
                )}
                Phone AI Voice → PC Headset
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
              <option value="">System Default Headset / Speakers</option>
              {devices.outputs.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} ({Math.round(d.sample_rate / 1000)}kHz)
                  {d.is_default ? " ★" : ""}
                </option>
              ))}
            </select>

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
      </div>
    </section>
  );
};
