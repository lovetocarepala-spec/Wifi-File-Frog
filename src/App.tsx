import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { QRCodeSVG } from "qrcode.react";
import {
  Send,
  Download,
  HelpCircle,
  Wifi,
  Lock,
  Unlock,
  RefreshCw,
  FolderPlus,
  FilePlus,
  Trash2,
  Copy,
  Check,
  ExternalLink,
  Smartphone,
  Laptop,
  Monitor,
  Radio,
  Share2,
  X,
  FolderOpen,
} from "lucide-react";
import HelpGuide from "./components/HelpGuide";
import {
  AppInfo,
  FileEntry,
  HotspotStatus,
  IncomingOfferEvent,
  IncomingTextPayload,
  NearbyDevice,
  ServerStatus,
  TransferProgress,
  formatBytes,
} from "./types";

type Tab = "send" | "receive" | "help";

function OsIcon({ os, size = 18 }: { os: string; size?: number }) {
  const lower = os.toLowerCase();
  if (lower.includes("android") || lower.includes("ios")) {
    return <Smartphone size={size} />;
  }
  if (lower.includes("mac")) {
    return <Laptop size={size} />;
  }
  return <Monitor size={size} />;
}

export default function App() {
  const [tab, setTab] = useState<Tab>("send");
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [deviceAlias, setDeviceAlias] = useState("");
  const [serverStatus, setServerStatus] = useState<ServerStatus | null>(null);
  const [hotspot, setHotspot] = useState<HotspotStatus | null>(null);
  const [hotspotEnabled, setHotspotEnabled] = useState(false);
  const [customSsid, setCustomSsid] = useState("");
  const [customPassword, setCustomPassword] = useState("");
  const [files, setFiles] = useState<FileEntry[]>([]);
  const [nearbyDevices, setNearbyDevices] = useState<NearbyDevice[]>([]);
  const [quickText, setQuickText] = useState("");
  const [isDragging, setIsDragging] = useState(false);
  const [progress, setProgress] = useState<TransferProgress | null>(null);
  const [incomingOffer, setIncomingOffer] = useState<IncomingOfferEvent | null>(null);
  const [incomingText, setIncomingText] = useState<IncomingTextPayload | null>(null);
  const [manualUrl, setManualUrl] = useState("");
  const [manualPin, setManualPin] = useState("");
  const [statusMsg, setStatusMsg] = useState<{ kind: "info" | "success" | "error"; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const showNotice = (kind: "info" | "success" | "error", text: string) => {
    setStatusMsg({ kind, text });
    if (kind !== "error") {
      setTimeout(() => {
        setStatusMsg((prev) => (prev?.text === text ? null : prev));
      }, 5000);
    }
  };

  const copyValue = async (key: string, val: string) => {
    try {
      await writeText(val);
    } catch {
      await navigator.clipboard.writeText(val);
    }
    setCopiedKey(key);
    setTimeout(() => setCopiedKey(null), 1600);
  };

  const refreshState = async () => {
    try {
      const [info, srv, hs, shared, peers] = await Promise.all([
        invoke<AppInfo>("get_app_info"),
        invoke<ServerStatus>("get_server_status"),
        invoke<HotspotStatus>("get_hotspot_status"),
        invoke<FileEntry[]>("get_shared_files"),
        invoke<NearbyDevice[]>("get_nearby_devices"),
      ]);
      setAppInfo(info);
      setDeviceAlias(info.device_name);
      setServerStatus(srv);
      setHotspot(hs);
      setCustomSsid((prev) => prev || hs.ssid);
      setCustomPassword((prev) => prev || hs.password);
      setFiles(shared);
      setNearbyDevices(peers);
    } catch (e) {
      console.error(e);
    }
  };

  useEffect(() => {
    refreshState();

    const unlistenPromises = [
      listen<NearbyDevice[]>("nearby-devices-updated", (e) => {
        setNearbyDevices(e.payload);
      }),
      listen<TransferProgress>("transfer-progress", (e) => {
        setProgress(e.payload);
      }),
      listen<IncomingOfferEvent>("incoming-offer", (e) => {
        setIncomingOffer(e.payload);
      }),
      listen<IncomingTextPayload>("incoming-text", (e) => {
        setIncomingText(e.payload);
      }),
    ];

    // Tauri v2 desktop drag-and-drop
    let unlistenDrop: (() => void) | undefined;
    try {
      getCurrentWebview()
        .onDragDropEvent(async (event) => {
          if (event.payload.type === "over" || event.payload.type === "enter") {
            setIsDragging(true);
          } else if (event.payload.type === "leave") {
            setIsDragging(false);
          } else if (event.payload.type === "drop") {
            setIsDragging(false);
            if (event.payload.paths.length > 0) {
              const updated = await invoke<FileEntry[]>("add_shared_paths", {
                paths: event.payload.paths,
              });
              setFiles(updated);
              showNotice("success", `Added ${event.payload.paths.length} dropped item(s).`);
            }
          }
        })
        .then((fn) => {
          unlistenDrop = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore on environments where drag-drop event is unsupported
    }

    // Poll guided hotspot status every 3s while user toggles hotspot card
    const timer = setInterval(async () => {
      try {
        const hs = await invoke<HotspotStatus>("get_hotspot_status");
        setHotspot(hs);
      } catch {
        // ignore
      }
    }, 3000);

    return () => {
      clearInterval(timer);
      unlistenDrop?.();
      unlistenPromises.forEach((p) => p.then((u) => u()));
    };
  }, []);

  const totalSize = files.reduce((acc, f) => acc + f.size, 0);

  const handleSaveAlias = async () => {
    if (!deviceAlias.trim()) return;
    try {
      const updated = await invoke<string>("set_device_name", { name: deviceAlias });
      setAppInfo((prev) => (prev ? { ...prev, device_name: updated } : prev));
      showNotice("success", `Device alias updated to "${updated}".`);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleTogglePin = async () => {
    if (!serverStatus) return;
    try {
      const srv = await invoke<ServerStatus>("set_pin_required", {
        required: !serverStatus.pin_required,
      });
      setServerStatus(srv);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleRegeneratePin = async () => {
    try {
      const srv = await invoke<ServerStatus>("regenerate_pin");
      setServerStatus(srv);
      showNotice("info", `New PIN generated: ${srv.pin}`);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleAddFiles = async () => {
    try {
      const selected = await open({ multiple: true, directory: false });
      if (!selected) return;
      const paths = Array.isArray(selected) ? selected : [selected];
      const updated = await invoke<FileEntry[]>("add_shared_paths", { paths });
      setFiles(updated);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleAddFolder = async () => {
    try {
      const selected = await open({ multiple: false, directory: true });
      if (!selected || Array.isArray(selected)) return;
      const updated = await invoke<FileEntry[]>("add_shared_paths", { paths: [selected] });
      setFiles(updated);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleRemoveFile = async (relPath: string) => {
    const updated = await invoke<FileEntry[]>("remove_shared_file", { relPath });
    setFiles(updated);
  };

  const handleClearFiles = async () => {
    await invoke("clear_shared_files");
    setFiles([]);
  };

  const handleHotspotToggle = async (checked: boolean) => {
    setHotspotEnabled(checked);
    setBusy(true);
    try {
      if (checked) {
        const hs = await invoke<HotspotStatus>("start_hotspot", {
          ssid: customSsid || null,
          password: customPassword || null,
        });
        setHotspot(hs);
        setCustomSsid(hs.ssid);
        setCustomPassword(hs.password);
        showNotice(hs.active ? "success" : "info", hs.message);
      } else {
        const hs = await invoke<HotspotStatus>("stop_hotspot");
        setHotspot(hs);
        showNotice("info", hs.message);
      }
      const srv = await invoke<ServerStatus>("get_server_status");
      setServerStatus(srv);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleStartStopSharing = async () => {
    if (!serverStatus) return;
    setBusy(true);
    try {
      await invoke("set_shared_text", { text: quickText.trim() || null });
      if (serverStatus.running) {
        const srv = await invoke<ServerStatus>("stop_sharing");
        setServerStatus(srv);
        showNotice("info", "Sharing stopped.");
      } else {
        if (hotspotEnabled && !hotspot?.active) {
          const hs = await invoke<HotspotStatus>("start_hotspot", {
            ssid: customSsid || null,
            password: customPassword || null,
          });
          setHotspot(hs);
        }
        const srv = await invoke<ServerStatus>("start_sharing");
        setServerStatus(srv);
        showNotice("success", `Sharing live at ${srv.url}`);
      }
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handlePushToDevice = async (dev: NearbyDevice) => {
    if (files.length === 0 && quickText.trim().length > 0) {
      setBusy(true);
      try {
        await invoke("push_text_to_device", {
          deviceIp: dev.ip,
          devicePort: dev.port,
          content: quickText.trim(),
        });
        showNotice("success", `Beamed text to ${dev.device_name}.`);
      } catch (e) {
        showNotice("error", String(e));
      } finally {
        setBusy(false);
      }
      return;
    }

    if (files.length === 0) {
      showNotice("info", "Add files or enter text/link first, then click a nearby device.");
      return;
    }

    setBusy(true);
    showNotice("info", `Waiting for ${dev.device_name} to accept...`);
    try {
      const accepted = await invoke<boolean>("push_offer_to_device", {
        deviceIp: dev.ip,
        devicePort: dev.port,
      });
      if (accepted) {
        showNotice("success", `${dev.device_name} accepted your transfer!`);
      } else {
        showNotice("info", `${dev.device_name} declined the transfer.`);
      }
      const srv = await invoke<ServerStatus>("get_server_status");
      setServerStatus(srv);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRespondOffer = async (accepted: boolean) => {
    if (!incomingOffer) return;
    const tid = incomingOffer.transfer_id;
    setIncomingOffer(null);
    try {
      await invoke("respond_to_offer", { transferId: tid, accepted });
      if (accepted) {
        showNotice("success", "Accepted! Downloading files to your save folder.");
      }
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handlePickReceiveDir = async () => {
    try {
      const selected = await open({ directory: true, multiple: false });
      if (!selected || Array.isArray(selected)) return;
      const updated = await invoke<string>("set_receive_dir", { path: selected });
      setAppInfo((prev) => (prev ? { ...prev, receive_dir: updated } : prev));
      showNotice("success", `Save folder set to ${updated}`);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleAutoDiscover = async () => {
    setBusy(true);
    showNotice("info", "Listening on UDP port 50050 for nearby sender...");
    try {
      const [url, count] = await invoke<[string, number]>("auto_discover_and_download", {
        pin: manualPin.trim() || null,
      });
      showNotice("success", `Downloaded ${count} file(s) from ${url}.`);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleManualDownload = async () => {
    if (!manualUrl.trim()) {
      showNotice("error", "Enter a sender URL (e.g. http://192.168.1.10:8080).");
      return;
    }
    setBusy(true);
    try {
      const count = await invoke<number>("download_from_url", {
        url: manualUrl.trim(),
        pin: manualPin.trim() || null,
      });
      showNotice("success", `Downloaded ${count} file(s) successfully.`);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenMacSettings = async () => {
    try {
      await invoke("open_macos_sharing_settings");
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const wifiQrString =
    hotspot?.active && hotspot.ssid
      ? `WIFI:T:WPA;S:${hotspot.ssid};P:${hotspot.password};;`
      : null;

  return (
    <div className="app-shell">
      {/* Persistent Top Header */}
      <header className="top-header">
        <div className="brand">
          <div className="brand-icon">🐸</div>
          <div>
            <h1>Wifi File Frog</h1>
            <div className="brand-sub">
              {appInfo?.portable_mode ? "Portable Zero-Install" : "Mobile Ready"} · v
              {appInfo?.version || "1.0.0"}
            </div>
          </div>
        </div>

        <div className="header-controls">
          <div className="alias-input" title="Device alias shown on nearby Radar">
            <OsIcon os={appInfo?.os || "windows"} size={14} />
            <input
              value={deviceAlias}
              onChange={(e) => setDeviceAlias(e.target.value)}
              onBlur={handleSaveAlias}
              onKeyDown={(e) => e.key === "Enter" && handleSaveAlias()}
              placeholder="Device alias"
            />
          </div>

          <span className={`chip ${serverStatus?.running ? "active" : ""}`}>
            <Wifi size={13} />
            {serverStatus?.ip_address || appInfo?.active_ip || "No IP"}
          </span>

          <button
            className={`pin-toggle-btn ${serverStatus?.pin_required ? "on" : ""}`}
            onClick={handleTogglePin}
            title="Require 4-digit PIN for downloads"
          >
            {serverStatus?.pin_required ? <Lock size={13} /> : <Unlock size={13} />}
            {serverStatus?.pin_required ? `PIN: ${serverStatus.pin}` : "PIN Off"}
          </button>
        </div>
      </header>

      {/* Incoming Text / Link Banner */}
      {incomingText && (
        <div className="banner">
          <div style={{ minWidth: 0 }}>
            <strong>Message from {incomingText.sender_name}: </strong>
            <span style={{ wordBreak: "break-word" }}>{incomingText.content}</span>
          </div>
          <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
            <button
              className="btn"
              onClick={() => copyValue("incoming-text", incomingText.content)}
            >
              {copiedKey === "incoming-text" ? <Check size={14} /> : <Copy size={14} />}
              Copy
            </button>
            {incomingText.is_url && (
              <a
                className="btn btn-primary"
                href={incomingText.content}
                target="_blank"
                rel="noreferrer"
                style={{ textDecoration: "none" }}
              >
                <ExternalLink size={14} /> Open Link
              </a>
            )}
            <button className="icon-btn" onClick={() => setIncomingText(null)}>
              <X size={16} />
            </button>
          </div>
        </div>
      )}

      {/* Status Banner */}
      {statusMsg && (
        <div className={`banner ${statusMsg.kind}`}>
          <span>{statusMsg.text}</span>
          <button className="icon-btn" onClick={() => setStatusMsg(null)}>
            <X size={15} />
          </button>
        </div>
      )}

      {/* Tabs */}
      <nav className="tabs">
        <button className={`tab-btn ${tab === "send" ? "active" : ""}`} onClick={() => setTab("send")}>
          <Send size={16} /> Send
        </button>
        <button
          className={`tab-btn ${tab === "receive" ? "active" : ""}`}
          onClick={() => setTab("receive")}
        >
          <Download size={16} /> Receive
        </button>
        <button className={`tab-btn ${tab === "help" ? "active" : ""}`} onClick={() => setTab("help")}>
          <HelpCircle size={16} /> Help &amp; Guide
        </button>
      </nav>

      {/* SEND TAB */}
      {tab === "send" && (
        <div>
          {/* Nearby Devices Radar */}
          <div className="card">
            <h3 className="card-title">
              <span className="card-title-left">
                <Radio size={17} color="#10b981" /> Nearby Devices Radar
              </span>
              <span style={{ fontSize: 12, color: "var(--muted)", fontWeight: 400 }}>
                {nearbyDevices.length} discovered
              </span>
            </h3>
            {nearbyDevices.length === 0 ? (
              <div className="radar-empty">
                <span className="pulse-dot" />
                <span>
                  Scanning local network via mDNS (<code>_wififilefrog._tcp.local.</code>). Open
                  Wifi File Frog on another device to push directly like AirDrop.
                </span>
              </div>
            ) : (
              <div className="radar-grid">
                {nearbyDevices.map((dev) => (
                  <button
                    key={dev.id}
                    className="radar-device"
                    onClick={() => handlePushToDevice(dev)}
                    disabled={busy}
                  >
                    <div className="radar-avatar">
                      <OsIcon os={dev.os} size={18} />
                    </div>
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 700, fontSize: 13.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {dev.device_name}
                      </div>
                      <div style={{ fontSize: 11.5, color: "var(--muted)" }}>
                        {dev.os} · {dev.ip}
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Drag and Drop Zone */}
          <div className="card">
            <div className={`dropzone ${isDragging ? "dragging" : ""}`}>
              <Share2 size={28} color="#10b981" />
              <p>Drag &amp; drop files or folders here, or choose them below</p>
              <div className="btn-row">
                <button className="btn btn-primary" onClick={handleAddFiles}>
                  <FilePlus size={15} /> Add Files
                </button>
                <button className="btn" onClick={handleAddFolder}>
                  <FolderPlus size={15} /> Add Folder
                </button>
                <button className="btn btn-danger" onClick={handleClearFiles} disabled={files.length === 0}>
                  <Trash2 size={15} /> Clear List
                </button>
              </div>
            </div>

            {files.length > 0 && (
              <>
                <div style={{ fontSize: 12.5, color: "var(--muted)", marginTop: 12 }}>
                  Queued <strong>{files.length}</strong> file(s) · Total{" "}
                  <strong>{formatBytes(totalSize)}</strong>
                </div>
                <div className="file-list">
                  {files.map((f) => (
                    <div className="file-item" key={f.rel_path}>
                      <div className="file-item-meta">
                        <span>{f.rel_path}</span>
                        <span className="file-size">{formatBytes(f.size)}</span>
                      </div>
                      <button className="icon-btn" onClick={() => handleRemoveFile(f.rel_path)}>
                        <X size={14} />
                      </button>
                    </div>
                  ))}
                </div>
              </>
            )}
          </div>

          {/* Quick Text / Link Drop */}
          <div className="card">
            <h3 className="card-title">Quick Text / Link Drop</h3>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                className="input"
                placeholder="Paste a URL or text snippet to host or beam to a Radar device..."
                value={quickText}
                onChange={(e) => setQuickText(e.target.value)}
              />
              <button
                className="btn"
                onClick={async () => {
                  await invoke("set_shared_text", { text: quickText.trim() || null });
                  showNotice("success", "Text attached to sharing session.");
                }}
              >
                Save
              </button>
            </div>
          </div>

          {/* Create Personal Hotspot Card */}
          <div className="card">
            <div className="card-title">
              <label className="toggle-switch">
                <input
                  type="checkbox"
                  checked={hotspotEnabled}
                  onChange={(e) => handleHotspotToggle(e.target.checked)}
                />
                <Wifi size={16} color={hotspot?.active ? "#10b981" : "#8ea3c0"} />
                <span>Create Personal Hotspot (Offline / No Wi-Fi)</span>
              </label>
              <span className={`chip ${hotspot?.active ? "active" : ""}`}>
                {hotspot?.active ? "Active" : hotspot?.mode || "ready"}
              </span>
            </div>

            {hotspot?.mode === "guided" && appInfo?.os === "macos" && (
              <div style={{ display: "flex", alignItems: "center", gap: 10, marginTop: 8 }}>
                <button className="btn" onClick={handleOpenMacSettings}>
                  Open Internet Sharing Settings
                </button>
                <span style={{ fontSize: 12, color: "var(--muted)" }}>
                  Polling for <code>bridge100</code>...
                </span>
              </div>
            )}

            <div className="form-grid">
              <div className="field">
                <label>Hotspot SSID</label>
                <input
                  className="input"
                  value={customSsid}
                  onChange={(e) => setCustomSsid(e.target.value)}
                  placeholder="WifiFileFrog-XXXX"
                />
              </div>
              <div className="field">
                <label>Password (min 8 chars)</label>
                <input
                  className="input"
                  value={customPassword}
                  onChange={(e) => setCustomPassword(e.target.value)}
                  placeholder="8-character password"
                />
              </div>
            </div>
            {hotspot?.message && (
              <div style={{ fontSize: 12, color: "var(--muted)", marginTop: 8 }}>
                {hotspot.message}
              </div>
            )}
          </div>

          {/* Start / Stop Sharing */}
          <div className="card">
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <button
                className={`btn btn-lg ${serverStatus?.running ? "btn-danger" : "btn-primary"}`}
                onClick={handleStartStopSharing}
                disabled={busy}
              >
                {serverStatus?.running ? "Stop Sharing" : "Start Sharing"}
              </button>
              {serverStatus?.pin_required && (
                <button className="btn" onClick={handleRegeneratePin} title="New 4-digit PIN">
                  <RefreshCw size={15} />
                </button>
              )}
            </div>

            {progress && progress.direction === "send" && (
              <div className="progress-wrap">
                <div className="progress-head">
                  <span>Sending {progress.file_name}</span>
                  <span>
                    {progress.percent.toFixed(0)}% · {progress.speed_mb_s.toFixed(1)} MB/s
                  </span>
                </div>
                <div className="progress-track">
                  <div className="progress-fill" style={{ width: `${Math.min(100, progress.percent)}%` }} />
                </div>
              </div>
            )}

            {/* Dual-QR / Single-QR Connection Panel */}
            {serverStatus?.running && serverStatus.qr_url && (
              <div className="qr-grid">
                {wifiQrString && (
                  <div className="qr-card">
                    <div className="qr-step">Step 1 — Join Wi-Fi QR</div>
                    <div className="qr-box">
                      <QRCodeSVG value={wifiQrString} size={156} />
                    </div>
                    <div className="qr-copy-row">
                      <span>SSID: {hotspot?.ssid}</span>
                      <button className="icon-btn" onClick={() => copyValue("ssid", hotspot?.ssid || "")}>
                        {copiedKey === "ssid" ? <Check size={14} color="#10b981" /> : <Copy size={14} />}
                      </button>
                    </div>
                    <div className="qr-copy-row">
                      <span>Pass: {hotspot?.password}</span>
                      <button className="icon-btn" onClick={() => copyValue("pw", hotspot?.password || "")}>
                        {copiedKey === "pw" ? <Check size={14} color="#10b981" /> : <Copy size={14} />}
                      </button>
                    </div>
                  </div>
                )}

                <div className="qr-card">
                  <div className="qr-step">
                    {wifiQrString ? "Step 2 — Open Transfer QR" : "Scan to Download in Any Browser"}
                  </div>
                  <div className="qr-box">
                    <QRCodeSVG value={serverStatus.qr_url} size={156} />
                  </div>
                  {serverStatus.pin_required && (
                    <div style={{ marginBottom: 8 }}>
                      <span className="pin-badge">
                        <Lock size={14} /> {serverStatus.pin}
                      </span>
                    </div>
                  )}
                  <div className="qr-copy-row">
                    <span>{serverStatus.qr_url}</span>
                    <button
                      className="icon-btn"
                      onClick={() => copyValue("url", serverStatus.qr_url || "")}
                    >
                      {copiedKey === "url" ? <Check size={14} color="#10b981" /> : <Copy size={14} />}
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {/* RECEIVE TAB */}
      {tab === "receive" && (
        <div>
          <div className="card">
            <h3 className="card-title">Save Folder</h3>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <input className="input" readOnly value={appInfo?.receive_dir || ""} />
              <button className="btn" onClick={handlePickReceiveDir}>
                <FolderOpen size={15} /> Change
              </button>
            </div>
          </div>

          <div className="card">
            <h3 className="card-title">Auto-Discover &amp; Download (Legacy UDP 50050)</h3>
            <p style={{ fontSize: 13, color: "var(--muted)", marginTop: 0 }}>
              Listens for <code>WIFI_BEAMER_URL:&lt;url&gt;</code> broadcasts, fetches{" "}
              <code>/manifest.json</code>, and downloads all files into your save folder.
            </p>
            <button
              className="btn btn-primary btn-lg"
              onClick={handleAutoDiscover}
              disabled={busy}
            >
              <Radio size={17} /> Auto-Discover &amp; Download
            </button>
          </div>

          <div className="card">
            <h3 className="card-title">Manual URL &amp; PIN Download</h3>
            <div className="form-grid">
              <div className="field">
                <label>Sender URL</label>
                <input
                  className="input"
                  placeholder="http://192.168.1.25:8080"
                  value={manualUrl}
                  onChange={(e) => setManualUrl(e.target.value)}
                />
              </div>
              <div className="field">
                <label>4-Digit PIN (optional)</label>
                <input
                  className="input"
                  placeholder="0000"
                  maxLength={4}
                  value={manualPin}
                  onChange={(e) => setManualPin(e.target.value)}
                />
              </div>
            </div>
            <button
              className="btn btn-primary"
              style={{ marginTop: 12 }}
              onClick={handleManualDownload}
              disabled={busy}
            >
              <Download size={15} /> Download Files
            </button>

            {progress && progress.direction === "receive" && (
              <div className="progress-wrap">
                <div className="progress-head">
                  <span>Downloading {progress.file_name}</span>
                  <span>
                    {progress.percent.toFixed(0)}% · {progress.speed_mb_s.toFixed(1)} MB/s
                  </span>
                </div>
                <div className="progress-track">
                  <div className="progress-fill" style={{ width: `${Math.min(100, progress.percent)}%` }} />
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {/* HELP & GUIDE TAB */}
      {tab === "help" && <HelpGuide />}

      {/* Global Incoming Offer Modal (AirDrop-Style) */}
      {incomingOffer && (
        <div className="modal-backdrop">
          <div className="modal">
            <div className="radar-avatar" style={{ margin: "0 auto", width: 52, height: 52 }}>
              <OsIcon os={incomingOffer.sender_os} size={24} />
            </div>
            <h2>Incoming Transfer</h2>
            <p style={{ color: "var(--muted)", fontSize: 13.5, margin: "0 0 14px" }}>
              <strong>{incomingOffer.sender_name}</strong> ({incomingOffer.sender_os}) wants to send{" "}
              <strong>{incomingOffer.files.length}</strong> file(s) ·{" "}
              <strong>{formatBytes(incomingOffer.total_size)}</strong>
            </p>
            <div className="file-list" style={{ marginBottom: 18, textAlign: "left" }}>
              {incomingOffer.files.map((f, i) => (
                <div className="file-item" key={i}>
                  <span className="file-item-meta">{f.name}</span>
                  <span className="file-size">{formatBytes(f.size)}</span>
                </div>
              ))}
            </div>
            <div className="btn-row">
              <button className="btn btn-danger" onClick={() => handleRespondOffer(false)}>
                Decline
              </button>
              <button className="btn btn-primary" onClick={() => handleRespondOffer(true)}>
                Accept
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
