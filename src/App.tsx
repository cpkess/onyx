import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./lib/api";
import { useStore } from "./state/store";
import { LeftSidebar } from "./components/LeftSidebar";
import { PaneView } from "./components/PaneView";
import { Sidebar } from "./components/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { GraphView } from "./components/GraphView";
import { Settings } from "./components/Settings";
import { StatusBar } from "./components/StatusBar";
import { Toasts } from "./components/Toasts";
import { HoverPreview } from "./components/HoverPreview";
import { TemplatePicker } from "./components/TemplatePicker";
import { DatePicker } from "./components/DatePicker";
import { DataviewBuilder } from "./components/DataviewBuilder";
import { UpdateBanner } from "./components/UpdateBanner";
import { ImportDropZone } from "./components/ImportDropZone";
import { runHotkey } from "./commands/registry";
import { invalidatePages } from "./dataview/pages";
import { invalidateBlockRefs } from "./dataview/blockrefs";

function Toolbar() {
  const vault = useStore((s) => s.vault);
  const openPalette = useStore((s) => s.openPalette);
  const setGraphOpen = useStore((s) => s.setGraphOpen);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const toggleSidebar = useStore((s) => s.toggleSidebar);

  return (
    <header className="onyx-chrome flex h-[var(--onyx-h-toolbar)] shrink-0 items-center gap-2 border-b px-3">
      {/* The vault name is the subject of the window; the app name is context
        * for it, not a peer — hence the weight split rather than two bold words. */}
      <span className="text-[color:var(--onyx-muted)]">Onyx</span>
      <span className="text-[color:var(--onyx-border)]" aria-hidden="true">
        /
      </span>
      <span className="truncate font-medium text-[color:var(--onyx-text)]">
        {vault?.name}
      </span>
      <div className="flex-1" />
      {/* Named, like every other control group. `⚙` and `⮞` left two of these
        * four as glyphs, so the row read as two buttons and two symbols. */}
      <ToolbarButton onClick={() => openPalette("files")} hint="⌘O">
        Search
      </ToolbarButton>
      <ToolbarButton onClick={() => setGraphOpen(true)} hint="⌘G">
        Graph
      </ToolbarButton>
      <ToolbarButton onClick={() => setSettingsOpen(true)}>Settings</ToolbarButton>
      <ToolbarButton onClick={toggleSidebar} hint="⌘\">
        Panel
      </ToolbarButton>
    </header>
  );
}

/** A toolbar action. `hint` is the shortcut, shown in the tooltip. */
function ToolbarButton({
  onClick,
  hint,
  children,
}: {
  onClick: () => void;
  hint?: string;
  children: string;
}) {
  return (
    <button
      onClick={onClick}
      title={hint ? `${children} (${hint})` : children}
      className="onyx-hoverable rounded-md px-2 py-1 text-sm text-[color:var(--onyx-muted)]"
    >
      {children}
    </button>
  );
}

function Welcome() {
  const chooseVault = useStore((s) => s.chooseVault);
  return (
    <div className="flex h-full flex-col items-center justify-center gap-6 bg-white dark:bg-neutral-900">
      <div className="text-center">
        <h1 className="text-3xl font-bold text-neutral-800 dark:text-neutral-100">
          Onyx
        </h1>
        <p className="mt-2 text-neutral-500">
          An AI-augmented, local-first knowledge base.
        </p>
      </div>
      <button
        onClick={chooseVault}
        className="rounded-lg bg-[var(--onyx-accent)] px-5 py-2.5 font-medium text-white hover:opacity-90"
      >
        Open a vault folder…
      </button>
    </div>
  );
}

export default function App() {
  const vault = useStore((s) => s.vault);
  const panes = useStore((s) => s.panes);
  const sidebarOpen = useStore((s) => s.sidebarOpen);
  const initVault = useStore((s) => s.initVault);
  const refreshTree = useStore((s) => s.refreshTree);

  useEffect(() => {
    initVault();
  }, [initVault]);

  // Re-index + refresh the tree when the vault changes on disk.
  useEffect(() => {
    const unlisten = listen("vault-changed", async () => {
      try {
        await api.reindex();
      } catch {
        /* no vault open */
      }
      refreshTree();
      invalidatePages();
      invalidateBlockRefs();
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [refreshTree]);

  // Global keyboard shortcuts via the command registry.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return; // already handled (e.g. CodeMirror ⌘F)
      if (runHotkey(e)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!vault) return <Welcome />;

  return (
    <div className="flex h-full flex-col bg-white text-neutral-900 dark:bg-neutral-900 dark:text-neutral-100">
      <Toolbar />
      <div className="flex min-h-0 flex-1">
        <aside
          aria-label="Navigation"
          className="onyx-chrome w-[var(--onyx-rail-left)] shrink-0 overflow-hidden border-r"
        >
          <LeftSidebar />
        </aside>
        <main className="flex min-w-0 flex-1">
          {panes.map((p, i) => (
            <PaneView key={p.id} pane={p} showSplitBorder={i > 0} />
          ))}
        </main>
        {sidebarOpen && (
          <aside
            aria-label="Context"
            className="onyx-chrome w-[var(--onyx-rail-right)] shrink-0 overflow-hidden border-l"
          >
            <Sidebar />
          </aside>
        )}
      </div>
      <StatusBar />
      <CommandPalette />
      <GraphView />
      <Settings />
      <TemplatePicker />
      <DatePicker />
      <DataviewBuilder />
      <HoverPreview />
      <UpdateBanner />
      <ImportDropZone />
      <Toasts />
    </div>
  );
}
