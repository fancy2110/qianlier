import { invoke } from "@tauri-apps/api/core";

// --- DTOs matching src-tauri/src/commands/tunnel.rs ---

export interface TunnelDevice {
  deviceId: string;
  deviceName: string;
  connected: boolean;
  bytesReceived: number;
  bytesSent: number;
  activeStreams: number;
}

export type TunnelGatewayState =
  | "idle"
  | "starting"
  | "listening"
  | "pairing"
  | "connected"
  | "stopping"
  | "failed";

export interface TunnelGatewayStatus {
  state: TunnelGatewayState;
  host: string;
  port: number;
  devices: TunnelDevice[];
  error?: string;
}

export interface PairingSession {
  code: string;
  expiresInSecs: number;
  deviceName?: string;
}

export interface StartTunnelGatewayInput {
  host: string;
  port: number;
}

// --- Commands ---

export const getTunnelGatewayStatus = () =>
  invoke<TunnelGatewayStatus>("get_tunnel_gateway_status");

export const startTunnelGateway = (input: StartTunnelGatewayInput) =>
  invoke<TunnelGatewayStatus>("start_tunnel_gateway", { input });

export const stopTunnelGateway = () =>
  invoke<TunnelGatewayStatus>("stop_tunnel_gateway");

export const startTunnelPairing = () =>
  invoke<PairingSession>("start_tunnel_pairing");

export const confirmTunnelPairing = (
  code: string,
  deviceId: string,
  deviceName: string,
  publicKeyHex?: string,
) =>
  invoke<TunnelDevice>("confirm_tunnel_pairing", {
    input: { code, deviceId, deviceName, publicKeyHex },
  });

export const revokeTunnelDevice = (deviceId: string) =>
  invoke<void>("revoke_tunnel_device", { deviceId });
