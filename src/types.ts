export interface FileEntry {
  rel_path: string;
  name: string;
  size: number;
  mime_type: string;
}

export interface NearbyDevice {
  id: string;
  device_name: string;
  os: string;
  ip: string;
  port: number;
  version: string;
  last_seen_ms: number;
}

export interface HotspotStatus {
  active: boolean;
  ssid: string;
  password: string;
  ip_address: string | null;
  mode: "native" | "guided" | "unsupported";
  message: string;
}

export interface TransferProgress {
  transfer_id: string;
  direction: "send" | "receive";
  file_name: string;
  bytes_transferred: number;
  total_bytes: number;
  percent: number;
  speed_mb_s: number;
  done: boolean;
}

export interface OfferFileMeta {
  name: string;
  rel_path: string;
  size: number;
  mime_type: string;
  thumbnail_base64?: string | null;
}

export interface IncomingOfferEvent {
  transfer_id: string;
  sender_name: string;
  sender_os: string;
  sender_url?: string | null;
  total_size: number;
  files: OfferFileMeta[];
}

export interface IncomingTextPayload {
  sender_name: string;
  content: string;
  is_url: boolean;
}

export interface ServerStatus {
  running: boolean;
  ip_address: string | null;
  port: number;
  url: string | null;
  qr_url: string | null;
  pin: string;
  pin_required: boolean;
  token: string;
  file_count: number;
  total_size: number;
}

export interface AppInfo {
  device_name: string;
  os: string;
  version: string;
  active_ip: string | null;
  receive_dir: string;
  data_dir: string;
  portable_mode: boolean;
}

export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, i);
  return `${val.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}
