import { useEffect, useRef, useState } from 'react';
import clsx from 'clsx';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { Panel } from '../../types/ui';
import { PANEL_ICONS } from '../panel/PanelSwitcher';
import { useUIStore } from '../../store/useUIStore';
import { useEditorStore } from '../../store/useEditorStore';
import { hapticTick } from '../../utils/haptics';

type SheetSnap = 'collapsed' | 'half' | 'tall';

const PHOTO_SHEET_PANELS: Panel[] = [
  Panel.Adjustments,
  Panel.Crop,
  Panel.Masks,
  Panel.Ai,
  Panel.Presets,
  Panel.Metadata,
  Panel.Export,
];

const VIDEO_SHEET_PANELS: Panel[] = [
  Panel.MediaPool,
  Panel.Inspector,
  Panel.Adjustments,
  Panel.Crop,
  Panel.Masks,
  Panel.Effects,
  Panel.Captions,
  Panel.Mixer,
  Panel.Export,
];

const SHEET_HEIGHT_VH: Record<SheetSnap, number | null> = {
  collapsed: null,
  half: 42,
  tall: 74,
};

interface MobileEditorSheetProps {
  activePanel: Panel | null;
  onPanelSelect: (panel: Panel) => void;
  children: React.ReactNode;
  bottomBar?: React.ReactNode;
}

export default function MobileEditorSheet({
  activePanel,
  onPanelSelect,
  children,
  bottomBar,
}: MobileEditorSheetProps) {
  const workspaceMode = useUIStore((s) => s.workspaceMode);
  const selectedImagePath = useEditorStore((s) => s.selectedImage?.path ?? null);
  const panels = workspaceMode === 'video' ? VIDEO_SHEET_PANELS : PHOTO_SHEET_PANELS;

  const [snap, setSnap] = useState<SheetSnap>('collapsed');
  const [dragOffsetPx, setDragOffsetPx] = useState<number>(0);
  const dragStartRef = useRef<{ y: number; startSnap: SheetSnap } | null>(null);
  const lastHandleTapRef = useRef(0);

  useEffect(() => {
    setSnap('collapsed');
  }, [selectedImagePath]);

  const cycleSnap = () => {
    hapticTick();
    setSnap((prev) => (prev === 'collapsed' ? 'half' : prev === 'half' ? 'tall' : 'collapsed'));
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragStartRef.current = { y: e.clientY, startSnap: snap };
    setDragOffsetPx(0);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragStartRef.current) return;
    setDragOffsetPx(e.clientY - dragStartRef.current.y);
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const state = dragStartRef.current;
    dragStartRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (!state) return;

    const delta = dragOffsetPx;
    setDragOffsetPx(0);

    if (Math.abs(delta) < 10) {
      const now = Date.now();
      if (now - lastHandleTapRef.current < 280) {
        lastHandleTapRef.current = 0;
        setSnap((prev) => (prev === 'collapsed' ? 'half' : 'collapsed'));
      } else {
        lastHandleTapRef.current = now;
        cycleSnap();
      }
      return;
    }

    hapticTick();
    if (delta < -48) {
      setSnap(state.startSnap === 'collapsed' ? 'half' : 'tall');
    } else if (delta > 48) {
      setSnap(state.startSnap === 'tall' ? 'half' : 'collapsed');
    }
  };

  const snapVh = SHEET_HEIGHT_VH[snap];
  const baseBodyHeight = snapVh === null ? '0px' : `calc(${snapVh}vh - ${Math.round(dragOffsetPx)}px)`;

  return (
    <div
      className="flex flex-col w-full bg-bg-secondary rounded-t-xl border-t border-border-color/40 shadow-2xl overflow-hidden shrink-0"
      style={{ paddingBottom: 'var(--android-inset-bottom, 0px)' }}
    >
      <div
        className="flex items-center justify-between px-3 py-1.5 border-b border-surface/70 select-none touch-none cursor-grab active:cursor-grabbing"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
      >
        <div className="w-8" />
        <div className="w-10 h-1.5 rounded-full bg-text-secondary/45" />
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            cycleSnap();
          }}
          className="min-h-[32px] min-w-[32px] flex items-center justify-center rounded-md text-text-secondary hover:text-text-primary"
          aria-label={snap === 'collapsed' ? 'Expand tool sheet' : 'Resize tool sheet'}
        >
          {snap === 'collapsed' ? <ChevronUp size={16} /> : <ChevronDown size={16} />}
        </button>
      </div>

      {snap !== 'collapsed' && (
        <div
          className="w-full overflow-y-auto overscroll-contain custom-scrollbar touch-pan-y transition-[max-height,height] duration-200 ease-out"
          style={{
            height: baseBodyHeight,
            minHeight: dragStartRef.current ? '96px' : undefined,
            maxHeight: '78vh',
          }}
        >
          {children}
        </div>
      )}

      <div className="flex items-center gap-1 px-2 py-1 border-t border-surface bg-bg-secondary overflow-x-auto custom-scrollbar shrink-0">
        {panels.map((id) => {
          const Icon = PANEL_ICONS[id];
          const isActive = activePanel === id && snap !== 'collapsed';
          return (
            <button
              key={id}
              type="button"
              onClick={() => {
                hapticTick();
                if (activePanel === id) {
                  setSnap((prev) => (prev === 'collapsed' ? 'half' : 'collapsed'));
                } else {
                  onPanelSelect(id);
                  if (snap === 'collapsed') setSnap('half');
                }
              }}
              className={clsx(
                'min-h-[44px] min-w-[44px] px-3 flex items-center justify-center rounded-lg shrink-0 transition-colors',
                isActive
                  ? 'bg-accent/20 text-accent ring-1 ring-accent/40'
                  : activePanel === id
                    ? 'bg-surface text-text-primary'
                    : 'text-text-secondary hover:bg-surface hover:text-text-primary',
              )}
              aria-label={id}
            >
              <Icon size={20} />
            </button>
          );
        })}
      </div>

      {bottomBar}
    </div>
  );
}
