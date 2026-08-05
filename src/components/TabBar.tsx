import { useState } from "react";
import { noteName } from "../lib/api";
import { useStore } from "../state/store";
import type { Pane } from "../state/workspace";
import { ContextMenu, type MenuState } from "./ContextMenu";

export function TabBar({ pane }: { pane: Pane }) {
  const setActiveInPane = useStore((s) => s.setActiveInPane);
  const closeTabInPane = useStore((s) => s.closeTabInPane);
  const splitActivePane = useStore((s) => s.splitActivePane);
  const setActivePane = useStore((s) => s.setActivePane);
  const [menu, setMenu] = useState<MenuState | null>(null);

  const onContext = (e: React.MouseEvent, path: string) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Close", onClick: () => closeTabInPane(pane.id, path) },
        {
          label: "Close others",
          onClick: () =>
            pane.tabs.filter((t) => t !== path).forEach((t) => closeTabInPane(pane.id, t)),
        },
        {
          label: "Split right",
          onClick: () => {
            setActivePane(pane.id);
            setActiveInPane(pane.id, path);
            splitActivePane();
          },
        },
      ],
    });
  };

  return (
    <div
      role="tablist"
      className="onyx-chrome flex h-[var(--onyx-h-tabbar)] shrink-0 items-stretch overflow-x-auto border-b"
    >
      {pane.tabs.map((path) => {
        const isActive = path === pane.activeTab;
        return (
          <div
            key={path}
            draggable
            onDragStart={(e) => {
              e.dataTransfer.setData(
                "application/onyx-tab",
                JSON.stringify({ path, from: pane.id })
              );
              e.dataTransfer.effectAllowed = "move";
            }}
            role="tab"
            aria-selected={isActive}
            onClick={() => setActiveInPane(pane.id, path)}
            onContextMenu={(e) => onContext(e, path)}
            className="onyx-tab-doc group flex cursor-pointer items-center gap-2 border-r px-3 text-sm"
          >
            <span className="max-w-[12rem] truncate">{noteName(path)}</span>
            <button
              onClick={(e) => {
                e.stopPropagation();
                closeTabInPane(pane.id, path);
              }}
              aria-label={`Close ${noteName(path)}`}
              className="onyx-hoverable rounded px-1 leading-none opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
            >
              ×
            </button>
          </div>
        );
      })}
      <ContextMenu menu={menu} onClose={() => setMenu(null)} />
    </div>
  );
}
