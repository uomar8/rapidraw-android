import { invoke } from '@tauri-apps/api/core';
import { Invokes } from '../types/invokes';

export interface AndroidStorageRoot {
  name: string;
  path: string;
  kind: string;
  writable: boolean;
}

export interface NativeAndroidBridge {
  setWebViewTransparent?: (transparent: boolean) => void;
  hasAllFilesAccess?: () => boolean;
  requestAllFilesAccess?: () => void;
  openLogs?: () => void;
  shareFile?: (path: string, mimeType: string) => void;
  performHaptic?: (kind: string) => void;
  consumeLaunchUri?: () => string;
  getVersionLabel?: () => string;
}

declare global {
  interface Window {
    AndroidBridge?: NativeAndroidBridge;
    __onAndroidPause?: () => void;
  }
}

const getBridge = (): NativeAndroidBridge | undefined => {
  if (typeof window === 'undefined') return undefined;
  return window.AndroidBridge;
};

export const isAndroidBridgeAvailable = (): boolean => Boolean(getBridge());

export const setAndroidWebViewTransparent = (transparent: boolean): void => {
  try {
    getBridge()?.setWebViewTransparent?.(transparent);
  } catch {
    // Ignore when bridge is unavailable on desktop builds
  }
};

export const hasAllFilesAccess = (): boolean => {
  try {
    return getBridge()?.hasAllFilesAccess?.() ?? true;
  } catch {
    return true;
  }
};

export const requestAllFilesAccess = (): void => {
  try {
    getBridge()?.requestAllFilesAccess?.();
  } catch {
    // Ignore on non-Android hosts
  }
};

export const openAndroidLogs = (): void => {
  try {
    getBridge()?.openLogs?.();
  } catch {
    // Ignore on non-Android hosts
  }
};

export const shareAndroidFile = (path: string, mimeType = 'image/*'): void => {
  try {
    getBridge()?.shareFile?.(path, mimeType);
  } catch {
    // Ignore on non-Android hosts
  }
};

export const consumeAndroidLaunchUri = (): string | null => {
  try {
    const uri = getBridge()?.consumeLaunchUri?.();
    return uri && uri.trim().length > 0 ? uri.trim() : null;
  } catch {
    return null;
  }
};

export const getAndroidVersionLabel = (): string => {
  try {
    return getBridge()?.getVersionLabel?.() || '';
  } catch {
    return '';
  }
};

export async function listAndroidStorageRoots(): Promise<AndroidStorageRoot[]> {
  try {
    const roots = await invoke<AndroidStorageRoot[]>(Invokes.ListAndroidStorageRoots);
    return Array.isArray(roots) ? roots : [];
  } catch {
    return [];
  }
}
