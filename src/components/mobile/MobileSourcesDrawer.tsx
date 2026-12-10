import { useEffect, useState, CSSProperties } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { X, HardDrive, ShieldAlert, Settings, FileText, FolderPlus, ChevronRight } from 'lucide-react';
import clsx from 'clsx';
import FolderTree from '../panel/right/FolderTree';
import { AlbumItem } from '../../types/library';
import {
  AndroidStorageRoot,
  getAndroidVersionLabel,
  hasAllFilesAccess,
  isAndroidBridgeAvailable,
  listAndroidStorageRoots,
  openAndroidLogs,
  requestAllFilesAccess,
} from '../../utils/androidBridge';
import { hapticTick } from '../../utils/haptics';

interface MobileSourcesDrawerProps {
  isOpen: boolean;
  onClose: () => void;
  isAndroid: boolean;
  isResizing: boolean;
  isInstantTransition: boolean;
  onContextMenu: (event: React.MouseEvent, path: string | null, isPinned?: boolean) => void;
  onAlbumContextMenu: (event: React.MouseEvent, item: AlbumItem | null) => void;
  onFolderSelect: (folder: string, skipHistory?: boolean) => void;
  onSelectAlbum: (albumId: string, albumName: string, images: string[], skipHistory?: boolean) => void;
  onToggleFolder: (folder: string) => void;
  onOpenFolder: () => void;
  onOpenQuickRoot: (path: string) => Promise<void> | void;
  onOpenSettings: () => void;
  onNavBack: () => void;
  onNavForward: () => void;
}

const DRAWER_TREE_STYLE: CSSProperties = {
  width: '100%',
  height: '100%',
};

export default function MobileSourcesDrawer({
  isOpen,
  onClose,
  isAndroid,
  isResizing,
  isInstantTransition,
  onContextMenu,
  onAlbumContextMenu,
  onFolderSelect,
  onSelectAlbum,
  onToggleFolder,
  onOpenFolder,
  onOpenQuickRoot,
  onOpenSettings,
  onNavBack,
  onNavForward,
}: MobileSourcesDrawerProps) {
  const [roots, setRoots] = useState<AndroidStorageRoot[]>([]);
  const [hasAccess, setHasAccess] = useState<boolean>(() => !isAndroid || hasAllFilesAccess());
  const versionLabel = isAndroid ? getAndroidVersionLabel() : '';
  const hasBridge = isAndroidBridgeAvailable();

  useEffect(() => {
    if (!isOpen || !isAndroid) return;

    const refreshStatus = () => {
      setHasAccess(hasAllFilesAccess());
      listAndroidStorageRoots().then(setRoots).catch(() => {});
    };

    refreshStatus();

    const onVisibility = () => {
      if (document.visibilityState === 'visible') refreshStatus();
    };
    window.addEventListener('focus', refreshStatus);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.removeEventListener('focus', refreshStatus);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [isOpen, isAndroid]);

  return (
    <AnimatePresence>
      {isOpen && (
        <div className="fixed inset-0 z-50 flex">
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18 }}
            className="fixed inset-0 bg-black/60 backdrop-blur-[2px]"
            onClick={onClose}
          />

          <motion.aside
            initial={{ x: '-100%' }}
            animate={{ x: 0 }}
            exit={{ x: '-100%' }}
            transition={{ type: 'spring', damping: 30, stiffness: 320 }}
            className="relative z-10 flex flex-col w-[min(86vw,340px)] h-full bg-bg-secondary border-r border-border-color/40 shadow-2xl overflow-hidden"
            style={{
              paddingTop: 'var(--android-inset-top, 0px)',
              paddingBottom: 'var(--android-inset-bottom, 0px)',
              paddingLeft: 'var(--android-inset-left, 0px)',
            }}
          >
            <div className="flex items-center justify-between gap-2 px-3 py-2.5 border-b border-surface shrink-0">
              <div className="min-w-0">
                <div className="text-sm font-semibold text-text-primary truncate">RapidRAW</div>
                {versionLabel && (
                  <div className="text-[11px] text-text-secondary truncate">{versionLabel}</div>
                )}
              </div>

              <div className="flex items-center gap-1 shrink-0">
                {(isAndroid || hasBridge) && (
                  <button
                    type="button"
                    onClick={() => {
                      hapticTick();
                      openAndroidLogs();
                    }}
                    className="min-h-[44px] min-w-[44px] px-2.5 flex items-center justify-center gap-1 rounded-lg bg-surface text-xs font-semibold text-text-secondary active:bg-card-active"
                    aria-label="Open Logs"
                  >
                    <FileText size={15} />
                    <span>LOG</span>
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    hapticTick();
                    onClose();
                    onOpenSettings();
                  }}
                  className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg text-text-secondary hover:text-text-primary active:bg-surface"
                  aria-label="Settings"
                >
                  <Settings size={20} />
                </button>
                <button
                  type="button"
                  onClick={onClose}
                  className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg text-text-secondary hover:text-text-primary active:bg-surface"
                  aria-label="Close drawer"
                >
                  <X size={20} />
                </button>
              </div>
            </div>

            {isAndroid && !hasAccess && (
              <div className="mx-3 mt-3 p-3 rounded-xl bg-amber-500/15 border border-amber-400/35 shrink-0">
                <div className="flex items-start gap-2.5">
                  <ShieldAlert size={18} className="text-amber-400 shrink-0 mt-0.5" />
                  <div className="min-w-0 flex-1">
                    <div className="text-xs font-semibold text-text-primary">All-Files Access Needed</div>
                    <p className="text-[11px] text-text-secondary mt-0.5 leading-snug">
                      Grant storage access to browse RAW photos on internal storage, SD cards, and USB OTG drives.
                    </p>
                    <button
                      type="button"
                      onClick={() => {
                        hapticTick();
                        requestAllFilesAccess();
                      }}
                      className="mt-2 min-h-[38px] px-3 rounded-lg bg-accent text-button-text text-xs font-semibold active:opacity-85"
                    >
                      Grant Access
                    </button>
                  </div>
                </div>
              </div>
            )}

            {isAndroid && roots.length > 0 && (
              <div className="px-3 pt-3 pb-2 border-b border-surface/80 shrink-0">
                <div className="flex items-center justify-between mb-1.5">
                  <span className="text-[11px] font-semibold uppercase tracking-wider text-text-secondary">
                    Storage Volumes
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      hapticTick();
                      onClose();
                      onOpenFolder();
                    }}
                    className="min-h-[32px] px-2 flex items-center gap-1 rounded-md text-[11px] font-medium text-accent active:bg-surface"
                  >
                    <FolderPlus size={14} />
                    <span>App Library</span>
                  </button>
                </div>
                <div className="space-y-1 max-h-40 overflow-y-auto custom-scrollbar">
                  {roots.map((root) => (
                    <button
                      key={root.path}
                      type="button"
                      onClick={() => {
                        hapticTick();
                        Promise.resolve(onOpenQuickRoot(root.path)).finally(onClose);
                      }}
                      className={clsx(
                        'w-full min-h-[44px] px-2.5 py-1.5 rounded-lg flex items-center gap-2.5 text-left transition-colors',
                        'bg-bg-primary/60 hover:bg-surface active:bg-card-active',
                      )}
                    >
                      <HardDrive size={17} className="text-accent shrink-0" />
                      <div className="min-w-0 flex-1">
                        <div className="text-xs font-medium text-text-primary truncate">{root.name}</div>
                        <div className="text-[10px] text-text-secondary truncate">{root.path}</div>
                      </div>
                      <ChevronRight size={15} className="text-text-secondary shrink-0" />
                    </button>
                  ))}
                </div>
              </div>
            )}

            <div className="flex-1 min-h-0 overflow-hidden">
              <FolderTree
                isResizing={isResizing}
                onContextMenu={onContextMenu}
                onAlbumContextMenu={onAlbumContextMenu}
                onFolderSelect={(folder, skipHistory) => {
                  onFolderSelect(folder, skipHistory);
                  onClose();
                }}
                onSelectAlbum={(albumId, albumName, images, skipHistory) => {
                  onSelectAlbum(albumId, albumName, images, skipHistory);
                  onClose();
                }}
                onToggleFolder={onToggleFolder}
                onOpenFolder={() => {
                  onClose();
                  onOpenFolder();
                }}
                onNavBack={onNavBack}
                onNavForward={onNavForward}
                style={DRAWER_TREE_STYLE}
                isInstantTransition={isInstantTransition}
              />
            </div>
          </motion.aside>
        </div>
      )}
    </AnimatePresence>
  );
}
