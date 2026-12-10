import { useEffect } from 'react';
import { closeTopModal, useUIStore } from '../store/useUIStore';
import { useSettingsStore } from '../store/useSettingsStore';

export function useAndroidBackHandler() {
  const osPlatform = useSettingsStore((s) => s.osPlatform);

  useEffect(() => {
    if (osPlatform !== 'android') return;

    const androidWin = window as unknown as { __handleAndroidBack?: () => void };
    androidWin.__handleAndroidBack = () => {
      if (closeTopModal()) return;

      const uiState = useUIStore.getState();
      if (uiState.isMobileSourcesDrawerOpen) {
        uiState.setUI({ isMobileSourcesDrawerOpen: false });
        return;
      }
      if (uiState.isSettingsOpen) {
        uiState.setUI({ isSettingsOpen: false });
        return;
      }

      const ev = new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true });
      window.dispatchEvent(ev);
      if (!ev.defaultPrevented && useUIStore.getState().activeView === 'editor') {
        uiState.setUI({ activeView: 'library' });
      }
    };

    return () => {
      delete androidWin.__handleAndroidBack;
    };
  }, [osPlatform]);
}
