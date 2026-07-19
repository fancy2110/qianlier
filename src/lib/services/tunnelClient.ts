import { addPluginListener, invoke, type PluginListener } from "@tauri-apps/api/core";

export interface DeviceNetworkInfo {
  interfaceName: string;
  displayName: string;
  address: string;
  prefixLength: number;
  subnet: string | null;
}

export interface TunnelStatus {
  state:
    | "idle"
    | "authorizing"
    | "starting"
    | "capturing"
    | "failed"
    | "unsupported";
  permissionGranted: boolean;
  packets: number;
  bytes: number;
  ipv4Packets: number;
  ipv6Packets: number;
  tcpPackets: number;
  udpPackets: number;
  lastProtocol: string | null;
  lastSource: string | null;
  lastDestination: string | null;
  deviceIps: string[];
  deviceNetworks: DeviceNetworkInfo[];
  error: string | null;
}

export interface NetworkStatus {
  deviceIps: string[];
  deviceNetworks: DeviceNetworkInfo[];
}

export const emptyNetworkStatus: NetworkStatus = {
  deviceIps: [],
  deviceNetworks: [],
};

export const emptyTunnelStatus: TunnelStatus = {
  state: "idle",
  permissionGranted: false,
  packets: 0,
  bytes: 0,
  ipv4Packets: 0,
  ipv6Packets: 0,
  tcpPackets: 0,
  udpPackets: 0,
  lastProtocol: null,
  lastSource: null,
  lastDestination: null,
  deviceIps: [],
  deviceNetworks: [],
  error: null,
};

export const startTunnel = () => invoke<TunnelStatus>("plugin:tunnel|start");
export const stopTunnel = () => invoke<TunnelStatus>("plugin:tunnel|stop");
export const getTunnelStatus = () =>
  invoke<TunnelStatus>("plugin:tunnel|status");

export const getNetworkStatus = () =>
  invoke<NetworkStatus>("plugin:tunnel|network_status");

export const listenNetworkStatusChanged = (
  handler: (status: NetworkStatus) => void,
): Promise<PluginListener> =>
  addPluginListener<NetworkStatus>(
    "tunnel",
    "network-status-changed",
    handler,
  );
