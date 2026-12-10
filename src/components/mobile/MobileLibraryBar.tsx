import { Menu, Search, Settings, FileText, FolderPlus, Share2, Download, Trash2, X } from 'lucide-react';
import { useLibraryStore } from '../../store/useLibraryStore';
import { useUIStore } from '../../store/useUIStore';
import { hapticTick } from '../../utils/haptics';
import { openAndroidLogs, shareAndroidFile } from '../../utils/androidBridge';

interface MobileLibraryBarProps {
  isAndroid: boolean;
  onOpenSourcesDrawer: () => void;
  onOpenFolder: () => void;
  onExportSelected?: () => void;
  onDeleteSelected?: () => void;
}

function folderBasename(path: string | null): string {
  if (!path) return 'Library';
  const normalized = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = normalized.lastIndexOf('/');
  return idx >= 0 ? normalized.slice(idx + 1) || normalized : normalized;
}

export default function MobileLibraryBar({
  isAndroid,
  onOpenSourcesDrawer,
  onOpenFolder,
  onExportSelected,
  onDeleteSelected,
}: MobileLibraryBarProps) {
  const currentFolderPath = useLibraryStore((s) => s.currentFolderPath);
  const activeAlbumId = useLibraryStore((s) => s.activeAlbumId);
  const multiSelectedPaths = useLibraryStore((s) => s.multiSelectedPaths);
  const clearSelection = useLibraryStore((s) => s.clearSelection);
  const setUI = useUIStore((s) => s.setUI);
  const requestSearchFocus = useUIStore((s) => s.requestSearchFocus);

  const title = activeAlbumId ? `Album` : folderBasename(currentFolderPath);
  const singleSelectedPath = multiSelectedPaths.length === 1 ? multiSelectedPaths[0] : null;

  return (
    <>
      <div
        className="flex items-center justify-between gap-2 px-2 py-1.5 bg-bg-secondary border-b border-surface shrink-0 min-h-[52px]"
        style={{ paddingTop: 'max(0.375rem, var(--android-inset-top, 0px))' }}
      >
        <div className="flex items-center gap-1.5 min-w-0 flex-1">
          <button
            type="button"
            onClick={() => {
              hapticTick();
              onOpenSourcesDrawer();
            }}
            className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg bg-surface text-text-primary active:bg-card-active shrink-0"
            aria-label="Open Sources Drawer"
          >
            <Menu size={20} />
          </button>
          <button
            type="button"
            onClick={() => {
              hapticTick();
              onOpenSourcesDrawer();
            }}
            className="min-h-[44px] px-2 flex items-center min-w-0 text-left rounded-lg active:bg-surface"
          >
            <span className="text-sm font-semibold text-text-primary truncate">{title}</span>
          </button>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => {
              hapticTick();
              requestSearchFocus();
            }}
            className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg text-text-secondary hover:text-text-primary active:bg-surface"
            aria-label="Search Library"
          >
            <Search size={19} />
          </button>
          <button
            type="button"
            onClick={() => {
              hapticTick();
              onOpenFolder();
            }}
            className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg text-text-secondary hover:text-text-primary active:bg-surface"
            aria-label="Add Folder"
          >
            <FolderPlus size={19} />
          </button>
          {isAndroid && (
            <button
              type="button"
              onClick={() => {
                hapticTick();
                openAndroidLogs();
              }}
              className="min-h-[44px] px-2.5 flex items-center justify-center gap-1 rounded-lg bg-surface text-xs font-semibold text-text-secondary active:bg-card-active"
              aria-label="Open Diagnostic Logs"
            >
              <FileText size={15} />
              <span>LOG</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              hapticTick();
              setUI({ isSettingsOpen: true });
            }}
            className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-lg text-text-secondary hover:text-text-primary active:bg-surface"
            aria-label="Settings"
          >
            <Settings size={19} />
          </button>
        </div>
      </div>

      {multiSelectedPaths.length > 0 && (
        <div
          className="fixed left-1/2 -translate-x-1/2 z-40 flex items-center gap-1.5 px-3 py-1.5 rounded-2xl bg-bg-secondary/95 backdrop-blur-md border border-border-color/60 shadow-2xl"
          style={{ bottom: 'calc(max(12px, var(--android-inset-bottom, 0px)) + 8px)' }}
        >
          <span className="px-2 text-xs font-semibold text-text-primary whitespace-nowrap">
            {multiSelectedPaths.length} selected
          </span>

          {onExportSelected && (
            <button
              type="button"
              onClick={() => {
                hapticTick();
                onExportSelected();
              }}
              className="min-h-[44px] px-3 flex items-center gap-1.5 rounded-xl bg-accent text-button-text text-xs font-semibold active:opacity-85"
            >
              <Download size={16} />
              <span>Export</span>
            </button>
          )}

          {isAndroid && singleSelectedPath && (
            <button
              type="button"
              onClick={() => {
                hapticTick();
                shareAndroidFile(singleSelectedPath);
              }}
              className="min-h-[44px] px-3 flex items-center gap-1.5 rounded-xl bg-surface text-text-primary text-xs font-medium active:bg-card-active"
            >
              <Share2 size={16} />
              <span>Share</span>
            </button>
          )}

          {onDeleteSelected && (
            <button
              type="button"
              onClick={() => {
                hapticTick();
                onDeleteSelected();
              }}
              className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-xl text-red-400 active:bg-red-500/20"
              aria-label="Delete Selected"
            >
              <Trash2 size={18} />
            </button>
          )}

          <button
            type="button"
            onClick={() => {
              hapticTick();
              clearSelection();
            }}
            className="min-h-[44px] min-w-[44px] flex items-center justify-center rounded-xl text-text-secondary active:bg-surface"
            aria-label="Clear Selection"
          >
            <X size={18} />
          </button>
        </div>
      )}
    </>
  );
}
