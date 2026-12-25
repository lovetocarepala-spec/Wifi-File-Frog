import { useState } from "react";
import { ChevronDown, ChevronRight, Search, BookOpen, ShieldAlert, Wrench } from "lucide-react";

interface GuideItem {
  id: string;
  title: string;
  steps: string[];
}

const EXAMPLES: GuideItem[] = [
  {
    id: "ex1",
    title: "Example 1: Same Wi-Fi (AirDrop-Style)",
    steps: [
      "Open Wifi File Frog on both devices connected to the same Wi-Fi network.",
      "On the sender, drag files or folders into the Drop Zone (or click Add Files / Add Folder).",
      "Click the target device on the Nearby Devices Radar.",
      "On the receiver, tap Accept in the incoming transfer modal to download directly into Downloads.",
    ],
  },
  {
    id: "ex2",
    title: "Example 2: No Wi-Fi / Offline (Personal Hotspot + Dual-QR)",
    steps: [
      "On the Send tab, enable Create Personal Hotspot (auto-generated SSID & password, or customize them).",
      "Add your files and click Start Sharing.",
      "On any phone (no app required!), scan Step 1 — Join Wi-Fi QR to connect directly to the hotspot.",
      "Scan Step 2 — Open Transfer QR to open the browser download page and tap Download.",
    ],
  },
  {
    id: "ex3",
    title: "Example 3: Beam a Link or Clipboard Text",
    steps: [
      "Paste any URL or text snippet into the Quick Text / Link Drop box on the Send tab.",
      "Click a device on the Nearby Devices Radar (or click Beam Text).",
      "The receiver instantly sees a banner with one-click Copy to Clipboard and Open Link actions.",
    ],
  },
  {
    id: "ex4",
    title: "Example 4: USB Portable Mode (Zero-Install)",
    steps: [
      "Copy wififilefrog.exe onto a USB flash drive.",
      "Plug it into any Windows PC and double-click — no administrator install needed.",
      "All runtime data stays in ./wififilefrog_data next to the executable; nothing is written to AppData or the Windows Registry.",
    ],
  },
];

export default function HelpGuide() {
  const [query, setQuery] = useState("");
  const [openId, setOpenId] = useState<string>("ex1");

  const filtered = EXAMPLES.filter(
    (e) =>
      e.title.toLowerCase().includes(query.toLowerCase()) ||
      e.steps.some((s) => s.toLowerCase().includes(query.toLowerCase()))
  );

  return (
    <div>
      <div className="card">
        <h3 className="card-title">
          <span className="card-title-left">
            <BookOpen size={17} color="#10b981" /> Quick-Start Examples
          </span>
        </h3>
        <div style={{ position: "relative", marginBottom: 12 }}>
          <Search
            size={15}
            style={{ position: "absolute", left: 10, top: 11, color: "#8ea3c0" }}
          />
          <input
            className="input"
            style={{ paddingLeft: 32 }}
            placeholder="Search help topics..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>

        {filtered.map((item) => {
          const isOpen = openId === item.id;
          return (
            <div className="accordion-item" key={item.id}>
              <button
                className="accordion-btn"
                onClick={() => setOpenId(isOpen ? "" : item.id)}
              >
                <span>{item.title}</span>
                {isOpen ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
              </button>
              {isOpen && (
                <div className="accordion-body">
                  <ol style={{ margin: 0, paddingLeft: 20 }}>
                    {item.steps.map((step, i) => (
                      <li key={i} style={{ marginBottom: 4 }}>
                        {step}
                      </li>
                    ))}
                  </ol>
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div className="card">
        <h3 className="card-title">
          <span className="card-title-left">
            <ShieldAlert size={17} color="#f59e0b" /> What's Possible vs. OS Limitations
          </span>
        </h3>
        <div style={{ overflowX: "auto" }}>
          <table className="compat-table">
            <thead>
              <tr>
                <th>Capability</th>
                <th>Status</th>
                <th>Details</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <td>Cross-Platform Nearby Radar</td>
                <td className="status-yes">Supported</td>
                <td>mDNS (_wififilefrog._tcp.local.) works across Windows, macOS, Linux, Android &amp; iOS on the same LAN/hotspot.</td>
              </tr>
              <tr>
                <td>Offline Hotspot + Dual-QR</td>
                <td className="status-yes">Supported</td>
                <td>Native on Windows (WinRT) &amp; Linux (nmcli); guided Settings + auto-detect on macOS, Android &amp; iOS.</td>
              </tr>
              <tr>
                <td>Browser-Only Receiving</td>
                <td className="status-yes">Supported</td>
                <td>Phones and laptops can scan the QR and download files with zero app install.</td>
              </tr>
              <tr>
                <td>4-Digit PIN Protection</td>
                <td className="status-yes">Supported</td>
                <td>Random PIN &amp; URL-safe session token per session; returns HTTP 401 when locked.</td>
              </tr>
              <tr>
                <td>Android Share Sheet</td>
                <td className="status-yes">Supported</td>
                <td>Registered for SEND and SEND_MULTIPLE intent filters in AndroidManifest.xml.</td>
              </tr>
              <tr>
                <td>Zero-Install USB Portability</td>
                <td className="status-yes">Supported</td>
                <td>Desktop builds store data only in ./wififilefrog_data next to the binary.</td>
              </tr>
              <tr>
                <td>Native Apple AirDrop Menu</td>
                <td className="status-no">Not Possible</td>
                <td>Apple restricts its proprietary AirDrop sheet to Apple devices/apps only.</td>
              </tr>
              <tr>
                <td>Background Receiving on Mobile</td>
                <td className="status-limit">Limited</td>
                <td>Android and iOS suspend background servers; keep Wifi File Frog open while receiving.</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <div className="card">
        <h3 className="card-title">
          <span className="card-title-left">
            <Wrench size={17} color="#38bdf8" /> Troubleshooting Tips
          </span>
        </h3>
        <div style={{ fontSize: 13, color: "var(--muted)", lineHeight: 1.65 }}>
          <p style={{ marginTop: 0 }}>
            <strong style={{ color: "var(--text)" }}>Windows / Linux Firewall:</strong> Allow
            incoming traffic on TCP port <code>8080</code> (file server) and UDP ports{" "}
            <code>50050</code> (legacy auto-discover) &amp; <code>5353</code> (mDNS Radar).
          </p>
          <p>
            <strong style={{ color: "var(--text)" }}>macOS Internet Sharing:</strong> Click{" "}
            <em>Open Internet Sharing Settings</em>, enable Wi-Fi sharing, and wait for{" "}
            <code>bridge100</code> to be detected automatically.
          </p>
          <p style={{ marginBottom: 0 }}>
            <strong style={{ color: "var(--text)" }}>iOS Local Network Permission:</strong> If
            nearby devices do not appear, check iOS Settings &rarr; Wifi File Frog &rarr; Local
            Network and make sure it is enabled.
          </p>
        </div>
      </div>
    </div>
  );
}
