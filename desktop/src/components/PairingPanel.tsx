import React, { useState } from "react";
import {
  Airplay,
  Bluetooth,
  Copy,
  Headphones,
  KeyRound,
  Layers,
  QrCode,
  RefreshCw,
  Smartphone,
  Sparkles,
  Usb,
  Volume2,
  VolumeX,
} from "lucide-react";
import type {
  AdbStatus,
  BluetoothSinkStatus,
  ConnectedClientInfo,
  DirectLiveStartRequest,
  DirectLiveStatus,
  PairingInfo,
  SettingsPane,
} from "../types";

interface Props {
  pairing: PairingInfo | null;
  client: ConnectedClientInfo | null;
  adb: AdbStatus | null;
  bluetooth: BluetoothSinkStatus | null;
  directLive: DirectLiveStatus;
  isMac: boolean;
  onOpenSettings: (pane: SettingsPane) => void;
  onRotatePin: () => void;
  onCopy: (text: string, label: string) => void;
  onRefreshAdb: () => void;
  onEnableUsbTunnel: (serial?: string) => void;
  onSpawnVirtualDisplay: (serial: string, targetApp: string) => void;
  onStopVirtualDisplay: (serial: string) => void;
  onRefreshBluetooth: () => void;
  onConnectBluetooth: (id: string, name: string) => void;
  onSetBluetoothVolume: (volume: number) => void;
  onSetBluetoothMuted: (muted: boolean) => void;
  onDisconnectBluetooth: () => void;
  onStartDirectLive: (req: DirectLiveStartRequest) => void;
  onStopDirectLive: () => void;
}

type DeckTab = "pair" | "adb" | "bluetooth" | "direct";

export const PairingPanel: React.FC<Props> = ({
  pairing,
  client,
  adb,
  bluetooth,
  directLive,
  isMac,
  onOpenSettings,
  onRotatePin,
  onCopy,
  onRefreshAdb,
  onEnableUsbTunnel,
  onSpawnVirtualDisplay,
  onStopVirtualDisplay,
  onRefreshBluetooth,
  onConnectBluetooth,
  onSetBluetoothVolume,
  onSetBluetoothMuted,
  onDisconnectBluetooth,
  onStartDirectLive,
  onStopDirectLive,
}) => {
  const [tab, setTab] = useState<DeckTab>("pair");
  const [targetApp, setTargetApp] = useState<string>("gemini");
  const [provider, setProvider] = useState<"gemini" | "openai">("gemini");
  const [apiKey, setApiKey] = useState<string>("");
  const [model, setModel] = useState<string>("models/gemini-2.0-flash-exp");
  const [systemPrompt, setSystemPrompt] = useState<string>(
    "You are watching my live PC screen while we talk over voice. Give fast, practical, concise answers.",
  );

  const handleProviderChange = (next: "gemini" | "openai") => {
    setProvider(next);
    setModel(
      next === "gemini" ? "models/gemini-2.0-flash-exp" : "gpt-4o-realtime-preview",
    );
  };

  const btVolFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, bluetooth?.volume ?? 1))})`;

  return (
    <section className="panel" data-glow="" style={{ flex: 1 }}>
      <div className="tabs-bar">
        <button
          className={`tab-btn ${tab === "pair" ? "active" : ""}`}
          onClick={() => setTab("pair")}
        >
          <QrCode size={12} /> Pair Phone
        </button>
        <button
          className={`tab-btn ${tab === "adb" ? "active" : ""}`}
          onClick={() => {
            setTab("adb");
            onRefreshAdb();
          }}
        >
          <Usb size={12} /> Android ADB
        </button>
        <button
          className={`tab-btn ${tab === "bluetooth" ? "active" : ""}`}
          onClick={() => {
            setTab("bluetooth");
            onRefreshBluetooth();
          }}
        >
          <Bluetooth size={12} /> {isMac ? "Phone Audio" : "BT Audio"}
        </button>
        <button
          className={`tab-btn ${tab === "direct" ? "active" : ""}`}
          onClick={() => setTab("direct")}
        >
          <Sparkles size={12} /> Direct Live
        </button>
      </div>

      <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        {tab === "pair" && pairing && (
          <>
            <div className="qr-row">
              <div
                className="qr-box"
                dangerouslySetInnerHTML={{ __html: pairing.qr_svg }}
              />
              <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ fontSize: 11, color: "var(--text-muted)", textTransform: "uppercase" }}>
                  6-Digit Pairing PIN
                </div>
                <div className="pin-display">{pairing.pin}</div>
                <div style={{ fontSize: 11, color: "var(--text-secondary)", lineHeight: 1.4 }}>
                  Scan with <strong>iPhone Camera</strong>, <strong>Android Camera</strong>, or{" "}
                  <strong>MirrorBridge Mobile</strong>. Instant Safari/Chrome bridge works with zero install!
                </div>
                <button className="btn-sm" onClick={onRotatePin}>
                  <KeyRound size={12} /> Rotate PIN
                </button>
              </div>
            </div>

            <div className="field">
              <label>Instant Mobile Web Bridge (iOS Safari / Android Chrome)</label>
              <div className="code-line">
                <span>{pairing.web_url}</span>
                <button
                  className="btn-sm"
                  onClick={() => onCopy(pairing.web_url, "Web Bridge URL")}
                >
                  <Copy size={11} />
                </button>
              </div>
            </div>

            <div className="field">
              <label>USB Tunnel Endpoint (Android adb reverse)</label>
              <div className="code-line">
                <span>{pairing.usb_ws_url}</span>
                <button
                  className="btn-sm"
                  onClick={() => onCopy(pairing.usb_ws_url, "USB WebSocket URL")}
                >
                  <Copy size={11} />
                </button>
              </div>
            </div>

            <div
              style={{
                background: "var(--bg-input)",
                border: "1px solid var(--border-subtle)",
                borderRadius: 10,
                padding: 11,
              }}
            >
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  marginBottom: 6,
                }}
              >
                <span style={{ fontWeight: 700, fontSize: 12, display: "flex", gap: 6, alignItems: "center" }}>
                  <Smartphone size={13} color="var(--accent-text)" />
                  {client ? `${client.device_name} (${client.platform.toUpperCase()})` : "No Phone Paired"}
                </span>
                {client && (
                  <span className="os-tag">
                    {client.via_usb_adb ? "USB" : client.remote_addr}
                  </span>
                )}
              </div>

              {client ? (
                <div className="cap-pills">
                  <span className={`cap-pill ${client.capabilities.screen_viewer ? "on" : ""}`}>
                    Screen Viewer
                  </span>
                  <span className={`cap-pill ${client.status.audio_capture_active ? "on" : ""}`}>
                    Audio Capture
                  </span>
                  <span className={`cap-pill ${client.status.youtube_excluded ? "on" : ""}`}>
                    YouTube Excluded
                  </span>
                  <span className={`cap-pill ${client.status.pip_active ? "on" : ""}`}>
                    PiP Active
                  </span>
                  <span className={`cap-pill ${client.status.lsposed_connected ? "on" : ""}`}>
                    LSPosed Cam/Mic
                  </span>
                </div>
              ) : (
                <div style={{ fontSize: 12, color: "var(--text-muted)", lineHeight: 1.5 }}>
                  mDNS advertising <code>_mirrorbridge._tcp.local.</code> on{" "}
                  <code>{pairing.lan_ip}:{pairing.port}</code>. Open MirrorBridge on Android or iOS,
                  or scan the QR code above.
                </div>
              )}
            </div>
          </>
        )}

        {tab === "adb" && (
          <>
            <div className="info-callout">
              <strong>Background Multitasking (No Root Required on Android):</strong> Connect your
              Android phone via USB debugging to create a sub-15 ms USB tunnel and spawn a{" "}
              <strong>Secondary Virtual Display (1280×720)</strong>. MirrorBridge + Gemini Live /
              ChatGPT run on Display #2 while your phone's main screen stays free for YouTube.
            </div>

            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <span style={{ fontSize: 12, color: "var(--text-secondary)" }}>
                ADB Status:{" "}
                <strong style={{ color: adb?.adb_available ? "var(--success)" : "var(--warn)" }}>
                  {adb?.adb_available ? "Detected" : "Not Found"}
                </strong>
              </span>
              <button className="btn-sm" onClick={onRefreshAdb}>
                <RefreshCw size={12} /> Scan USB
              </button>
            </div>

            <div className="field">
              <label>Target AI App for Background Virtual Display</label>
              <select value={targetApp} onChange={(e) => setTargetApp(e.target.value)}>
                <option value="gemini">Google Gemini Live (com.google.android.apps.bard)</option>
                <option value="chatgpt">ChatGPT Live / Voice (com.openai.chatgpt)</option>
                <option value="universal">Universal (MirrorBridge Viewer Only)</option>
              </select>
            </div>

            {adb && adb.devices.length > 0 ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {adb.devices.map((dev) => (
                  <div key={dev.serial} className="device-row" style={{ flexDirection: "column", alignItems: "stretch" }}>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <div>
                        <div style={{ fontWeight: 700 }}>{dev.model}</div>
                        <div style={{ fontSize: 11, fontFamily: "var(--mono)", color: "var(--text-muted)" }}>
                          {dev.serial} • {dev.state}
                        </div>
                      </div>
                      <span className={`cap-pill ${dev.reverse_active ? "on" : ""}`}>
                        {dev.reverse_active ? "USB TUNNEL ON" : "NO TUNNEL"}
                      </span>
                    </div>

                    <div style={{ display: "flex", gap: 6, marginTop: 6, flexWrap: "wrap" }}>
                      <button
                        className="btn-sm btn-accent"
                        disabled={dev.state !== "device"}
                        onClick={() => onEnableUsbTunnel(dev.serial)}
                      >
                        <Usb size={12} /> Enable USB Tunnel
                      </button>

                      {!adb.virtual_display_active ? (
                        <button
                          className="btn-sm btn-ok"
                          disabled={dev.state !== "device"}
                          onClick={() => onSpawnVirtualDisplay(dev.serial, targetApp)}
                        >
                          <Layers size={12} /> Spawn Virtual Display
                        </button>
                      ) : (
                        <button
                          className="btn-sm btn-danger"
                          onClick={() => onStopVirtualDisplay(dev.serial)}
                        >
                          Remove Virtual Display #{adb.virtual_display_id ?? 1}
                        </button>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            ) : (
              <div
                style={{
                  padding: 16,
                  textAlign: "center",
                  borderRadius: 9,
                  border: "1px dashed var(--border-strong)",
                  color: "var(--text-muted)",
                  fontSize: 12,
                }}
              >
                No USB Android devices detected. Enable <strong>USB Debugging</strong> on your
                phone and plug in a USB cable, or use LAN Wi-Fi pairing.
              </div>
            )}
          </>
        )}

        {tab === "bluetooth" && isMac && (
          <>
            <div className="info-callout">
              <strong>Phone audio on a Mac:</strong> {bluetooth?.platform_note}
            </div>

            <div className="audio-channel">
              <div className="channel-title" style={{ color: "var(--accent-text)" }}>
                <Smartphone size={14} /> iPhone: MirrorBridge app over Wi-Fi
              </div>
              <div style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.5 }}>
                Pair the iOS app with the QR code, then tap the round Audio button and choose Start
                Broadcast. App sound from the iPhone plays through the output chosen under AI Voice →
                Headset.
              </div>
              <span className={`cap-pill ${client?.status.audio_capture_active ? "on" : ""}`}>
                {client?.status.audio_capture_active ? "Phone audio on" : "Phone audio off"}
              </span>
            </div>

            <div className="audio-channel">
              <div className="channel-title" style={{ color: "var(--accent-text)" }}>
                <Airplay size={14} /> iPhone without the app: AirPlay
              </div>
              <div style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.5 }}>
                Turn on AirPlay Receiver on this Mac. On the iPhone, open Control Center, touch and
                hold the media controls, tap the AirPlay icon and choose this Mac. Some live voice
                calls stay on the iPhone; if yours does, use Direct Live.
              </div>
              <button className="btn-sm btn-accent" onClick={() => onOpenSettings("airplay")}>
                Open AirPlay Settings
              </button>
            </div>

            <div className="audio-channel">
              <div className="channel-title" style={{ color: "var(--accent-text)" }}>
                <Smartphone size={14} /> Android: MirrorBridge app
              </div>
              <div style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.5 }}>
                Install the Android app, pair it with the QR code, and start audio capture. Sound
                plays through the output chosen under AI Voice → Headset.
              </div>
            </div>

            <div className="audio-channel">
              <div className="channel-title" style={{ color: "var(--success)" }}>
                <Headphones size={14} /> Bluetooth headset on this Mac
              </div>
              <div style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.5 }}>
                AirPods and other headsets work. Connect one in macOS and MirrorBridge switches to it
                when it becomes the Mac's default device.
              </div>
              <button className="btn-sm" onClick={() => onOpenSettings("bluetooth")}>
                Open Bluetooth Settings
              </button>
            </div>
          </>
        )}

        {tab === "bluetooth" && !isMac && (
          <>
            <div className="info-callout">
              <strong>Native PC Bluetooth Audio Sink:</strong>{" "}
              {bluetooth?.platform_note ??
                "Route paired iPhone or Android audio directly into your PC headset."}
            </div>

            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <span style={{ fontSize: 12, color: "var(--text-secondary)" }}>
                Active Sink:{" "}
                <strong style={{ color: bluetooth?.active_device_name ? "var(--success)" : "var(--text-muted)" }}>
                  {bluetooth?.active_device_name ?? "Disconnected"}
                </strong>
              </span>
              <div style={{ display: "flex", gap: 6 }}>
                {bluetooth?.active_device_id && (
                  <button className="btn-sm btn-danger" onClick={onDisconnectBluetooth}>
                    Disconnect
                  </button>
                )}
                <button className="btn-sm" onClick={onRefreshBluetooth}>
                  <RefreshCw size={12} /> Refresh
                </button>
              </div>
            </div>

            {bluetooth?.supported && (
              <div className="audio-channel">
                <div className="channel-head">
                  <div className="channel-title" style={{ color: bluetooth.muted ? "var(--error)" : "var(--accent-text)" }}>
                    {bluetooth.muted ? <VolumeX size={14} color="var(--error)" /> : <Volume2 size={14} />}
                    Bluetooth Sink Volume
                  </div>
                  <button
                    className={`btn-sm ${bluetooth.muted ? "btn-danger-solid" : "btn-ok"}`}
                    onClick={() => onSetBluetoothMuted(!bluetooth.muted)}
                    title="Mute or unmute only the incoming Bluetooth audio stream (other PC apps stay unaffected)"
                  >
                    {bluetooth.muted ? <VolumeX size={12} /> : <Volume2 size={12} />}
                    {bluetooth.muted ? "BT Muted" : "Mute BT"}
                  </button>
                </div>

                <div className="field">
                  <label>
                    Sink Output Level{" "}
                    <span className="val">
                      {bluetooth.muted ? "MUTED" : `${Math.round(bluetooth.volume * 100)}%`}
                    </span>
                  </label>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.02}
                    value={bluetooth.volume}
                    style={{ "--fill": btVolFill } as React.CSSProperties}
                    onChange={(e) => onSetBluetoothVolume(Number(e.target.value))}
                  />
                </div>

                <div style={{ fontSize: 11, color: "var(--text-muted)", lineHeight: 1.4 }}>
                  Controls only the Bluetooth audio routed from your phone — other PC audio stays untouched.
                </div>
              </div>
            )}

            {bluetooth && bluetooth.devices.length > 0 ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {bluetooth.devices.map((d) => (
                  <div key={d.id} className="device-row">
                    <div>
                      <div style={{ fontWeight: 700 }}>{d.name}</div>
                      <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                        {d.connected ? "Streaming audio to PC headset" : "Paired Bluetooth phone"}
                      </div>
                    </div>
                    {d.connected ? (
                      <button className="btn-sm btn-danger" onClick={onDisconnectBluetooth}>
                        Disconnect
                      </button>
                    ) : (
                      <button
                        className="btn-sm btn-accent"
                        onClick={() => onConnectBluetooth(d.id, d.name)}
                      >
                        <Bluetooth size={12} /> Connect Sink
                      </button>
                    )}
                  </div>
                ))}
              </div>
            ) : (
              <div
                style={{
                  padding: 14,
                  borderRadius: 9,
                  border: "1px dashed var(--border-strong)",
                  color: "var(--text-muted)",
                  fontSize: 12,
                  lineHeight: 1.5,
                }}
              >
                {bluetooth?.supported
                  ? "No paired Bluetooth phones discovered yet. Pair your Android or iPhone in Windows Settings → Bluetooth & devices, then click Refresh."
                  : "Bluetooth phone audio is not available on this system. Use the MirrorBridge phone app over Wi-Fi or USB."}
              </div>
            )}
          </>
        )}

        {tab === "direct" && (
          <>
            <div className="info-callout">
              <strong>Zero-Phone Direct Live Mode (Windows &amp; macOS):</strong> Stream your PC
              screen and PC headset microphone directly to <strong>Gemini Multimodal Live</strong>{" "}
              or <strong>OpenAI Realtime</strong> APIs — keeping your phone 100% untouched for
              YouTube! API key stays strictly in RAM.
            </div>

            <div className="field">
              <label>Provider</label>
              <select
                value={provider}
                onChange={(e) => handleProviderChange(e.target.value as "gemini" | "openai")}
                disabled={directLive.active}
              >
                <option value="gemini">Google Gemini Multimodal Live (Screen + Voice)</option>
                <option value="openai">OpenAI Realtime API (Voice)</option>
              </select>
            </div>

            <div className="field">
              <label>Model ID</label>
              <input
                type="text"
                value={model}
                onChange={(e) => setModel(e.target.value)}
                disabled={directLive.active}
              />
            </div>

            <div className="field">
              <label>API Key (RAM-only, never persisted)</label>
              <input
                type="password"
                placeholder={provider === "gemini" ? "AIza..." : "sk-..."}
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                disabled={directLive.active}
              />
            </div>

            <div className="field">
              <label>Assistant Persona / System Instruction</label>
              <textarea
                rows={2}
                value={systemPrompt}
                onChange={(e) => setSystemPrompt(e.target.value)}
                disabled={directLive.active}
              />
            </div>

            <div style={{ display: "flex", gap: 8 }}>
              {!directLive.active ? (
                <button
                  className="btn-accent"
                  style={{ flex: 1 }}
                  disabled={apiKey.trim().length < 8}
                  onClick={() =>
                    onStartDirectLive({
                      provider,
                      api_key: apiKey,
                      model,
                      system_instruction: systemPrompt,
                      frame_fps: 1.0,
                    })
                  }
                >
                  <Sparkles size={14} /> Start Direct PC Live Session
                </button>
              ) : (
                <button
                  className="btn-danger-solid"
                  style={{ flex: 1 }}
                  onClick={onStopDirectLive}
                >
                  Stop Direct Live ({directLive.state} • {directLive.frames_sent} frames)
                </button>
              )}
            </div>

            {directLive.last_transcript && (
              <div className="code-line" style={{ flexDirection: "column", alignItems: "flex-start" }}>
                <span style={{ color: "var(--accent-text)", fontSize: 10 }}>LIVE TRANSCRIPT</span>
                <span>{directLive.last_transcript}</span>
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
};
