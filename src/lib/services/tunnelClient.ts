import { addPluginListener, type PluginListener } from "@tauri-apps/api/core";
import { invoke } from "$lib/utils/ipc";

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
  error: null,
};

export const startTunnel = () => invoke<TunnelStatus>("plugin:tunnel|start");
export const stopTunnel = () => invoke<TunnelStatus>("plugin:tunnel|stop");
export const getTunnelStatus = () =>
  invoke<TunnelStatus>("plugin:tunnel|status");

export const getNetworkStatus = () =>
  invoke<NetworkStatus>("plugin:tunnel|network_status").then((result) => {
    console.log(
      "[tunnelClient] getNetworkStatus:",
      result.deviceIps.length,
      "IPs,",
      result.deviceNetworks.length,
      "networks",
      result,
    );
    return result;
  });

export const listenNetworkStatusChanged = (
  handler: (status: NetworkStatus) => void,
): Promise<PluginListener> =>
  addPluginListener<NetworkStatus>(
    "tunnel",
    "network-status-changed",
    (event) => {
      console.log(
        "[tunnelClient] network-status-changed event:",
        event.deviceIps?.length ?? 0,
        "IPs,",
        event.deviceNetworks?.length ?? 0,
        "networks",
        event,
      );
      handler(event);
    },
  );
