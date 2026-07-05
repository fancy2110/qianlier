import { invoke } from '@tauri-apps/api/core';

export interface TunnelDevice {
  deviceId: string;
  deviceName: string;
  connected: boolean;
  bytesReceived: number;
  bytesSent: number;
  activeStreams: number;
}

export interface TunnelGatewayStatus {
  state: 'listening';
  host: string;
  port: number;
  devices: TunnelDevice[];
}

export const getTunnelGatewayStatus = () =>
  invoke<TunnelGatewayStatus>('get_tunnel_gateway_status');

export const revokeTunnelDevice = (deviceId: string) =>
  invoke<void>('revoke_tunnel_device', { deviceId });
