export interface DisplayDescriptor {
  id: number;
  name: string;
  width: number;
  height: number;
  logical_width: number;
  logical_height: number;
  is_primary: boolean;
  is_virtual: boolean;
}

export interface PermissionStatus {
  screen_recording: boolean;
  accessibility: boolean;
  platform: string;
}

export interface TrustedPeer {
  device_id: string;
  fingerprint: string;
  name: string;
  last_addr: string;
  mac_addr: string | null;
  os: string;
  trusted_at: string;
}

export interface HostStatusSnapshot {
  device_id: string;
  fingerprint: string;
  host_name: string;
  lan_ips: string[];
  port: number;
  running: boolean;
  pairing_code: string;
  has_unattended_password: boolean;
  capture_source: "virtual_test_canvas" | "real_screen";
  allow_loopback_input: boolean;
  active_sessions: number;
  virtual_display_active: boolean;
  has_physical_display: boolean;
  permissions: PermissionStatus;
  displays: DisplayDescriptor[];
  trusted_peers: TrustedPeer[];
}

export interface DeviceCardInfo {
  id: string;
  device_id: string;
  fingerprint: string;
  name: string;
  os: string;
  addr: string;
  port: number;
  mac_addr: string | null;
  online: boolean;
  trusted: boolean;
  is_loopback: boolean;
}

export interface FileTransferProgress {
  file_name: string;
  bytes_sent: number;
  total_bytes: number;
  percent: number;
  speed_mb_s: number;
  status: "hashing" | "sending" | "done" | "error";
  saved_path: string | null;
  error: string | null;
}

export interface ViewerPreferences {
  codec: "h264" | "hevc";
  fps: 30 | 60 | 120;
  bitrateKbps: number;
  chroma444: boolean;
  theme: "light" | "dark";
}

export interface UpdaterSettings {
  current_version: string;
  repo: string;
  has_token: boolean;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string;
  tag_name: string;
  has_update: boolean;
  release_name: string;
  release_notes: string;
  published_at: string;
  release_url: string;
  asset_name: string | null;
  asset_size: number | null;
  asset_download_url: string | null;
  asset_api_url: string | null;
  asset_digest: string | null;
}

export interface UpdateProgressEvent {
  stage: "downloading" | "verifying" | "installing" | "done" | "error";
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
  saved_path: string | null;
}
