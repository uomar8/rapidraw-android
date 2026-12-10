import { useEffect, useState } from 'react';

export type LayoutTier = 'phone-portrait' | 'foldable-landscape' | 'tablet';

export interface AndroidInsets {
  top: number;
  right: number;
  bottom: number;
  left: number;
  imeVisible: boolean;
}

export interface AdaptiveLayoutState {
  tier: LayoutTier;
  width: number;
  height: number;
  isPortrait: boolean;
  isCoarsePointer: boolean;
  isTouchDevice: boolean;
  insets: AndroidInsets;
}

const ZERO_INSETS: AndroidInsets = {
  top: 0,
  right: 0,
  bottom: 0,
  left: 0,
  imeVisible: false,
};

function queryCoarsePointer(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
  return window.matchMedia('(pointer: coarse)').matches;
}

function queryTouchDevice(): boolean {
  if (typeof window === 'undefined') return false;
  return queryCoarsePointer() || (navigator.maxTouchPoints ?? 0) > 0;
}

function readViewportDimensions(): { width: number; height: number } {
  if (typeof window === 'undefined') {
    return { width: 1280, height: 720 };
  }
  const width = Math.round(window.visualViewport?.width ?? window.innerWidth);
  const height = Math.round(window.visualViewport?.height ?? window.innerHeight);
  return { width, height };
}

export function computeLayoutTier(width: number, height: number, isCoarsePointer: boolean): LayoutTier {
  if (width >= 1000) return 'tablet';
  if ((width >= 600 && width < 1000) || (isCoarsePointer && width < 1000 && width > height)) {
    return 'foldable-landscape';
  }
  if (width < 600 && height >= width) return 'phone-portrait';
  return width < 600 ? 'phone-portrait' : 'foldable-landscape';
}

function syncInsetCssVariables(insets: AndroidInsets) {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.style.setProperty('--android-inset-top', `${Math.max(0, insets.top)}px`);
  root.style.setProperty('--android-inset-right', `${Math.max(0, insets.right)}px`);
  root.style.setProperty('--android-inset-bottom', `${Math.max(0, insets.bottom)}px`);
  root.style.setProperty('--android-inset-left', `${Math.max(0, insets.left)}px`);
}

export function useAdaptiveLayout(): AdaptiveLayoutState {
  const [insets, setInsets] = useState<AndroidInsets>(ZERO_INSETS);
  const [metrics, setMetrics] = useState(() => {
    const { width, height } = readViewportDimensions();
    const isCoarsePointer = queryCoarsePointer();
    const isTouchDevice = queryTouchDevice();
    return {
      width,
      height,
      isPortrait: height >= width,
      isCoarsePointer,
      isTouchDevice,
      tier: computeLayoutTier(width, height, isCoarsePointer),
    };
  });

  useEffect(() => {
    if (typeof window === 'undefined') return;
    syncInsetCssVariables(insets);
  }, [insets]);

  useEffect(() => {
    if (typeof window === 'undefined') return;

    const updateMetrics = () => {
      const { width, height } = readViewportDimensions();
      const isCoarsePointer = queryCoarsePointer();
      const isTouchDevice = queryTouchDevice();
      const tier = computeLayoutTier(width, height, isCoarsePointer);
      const isPortrait = height >= width;
      setMetrics((prev) =>
        prev.width === width &&
        prev.height === height &&
        prev.isCoarsePointer === isCoarsePointer &&
        prev.isTouchDevice === isTouchDevice &&
        prev.tier === tier
          ? prev
          : { width, height, isPortrait, isCoarsePointer, isTouchDevice, tier },
      );
    };

    const handleInsets = (event: Event) => {
      const detail = (event as CustomEvent<Partial<AndroidInsets>>).detail;
      if (!detail) return;
      const next: AndroidInsets = {
        top: Number(detail.top) || 0,
        right: Number(detail.right) || 0,
        bottom: Number(detail.bottom) || 0,
        left: Number(detail.left) || 0,
        imeVisible: Boolean(detail.imeVisible),
      };
      syncInsetCssVariables(next);
      setInsets(next);
    };

    const coarseMedia = typeof window.matchMedia === 'function' ? window.matchMedia('(pointer: coarse)') : null;

    updateMetrics();
    window.addEventListener('resize', updateMetrics);
    window.addEventListener('orientationchange', updateMetrics);
    window.visualViewport?.addEventListener('resize', updateMetrics);
    window.addEventListener('android-insets', handleInsets);
    coarseMedia?.addEventListener?.('change', updateMetrics);

    return () => {
      window.removeEventListener('resize', updateMetrics);
      window.removeEventListener('orientationchange', updateMetrics);
      window.visualViewport?.removeEventListener('resize', updateMetrics);
      window.removeEventListener('android-insets', handleInsets);
      coarseMedia?.removeEventListener?.('change', updateMetrics);
    };
  }, []);

  return {
    ...metrics,
    insets,
  };
}
