import { useToasts } from "../state/toasts";

/** Stacked, self-dismissing notices in the bottom-right. Click to dismiss early. */
export function Toasts() {
  const toasts = useToasts((s) => s.toasts);
  const dismiss = useToasts((s) => s.dismiss);

  if (toasts.length === 0) return null;

  return (
    <div className="pointer-events-none fixed bottom-9 right-4 z-50 flex flex-col items-end gap-2">
      {toasts.map((t) => (
        <button
          key={t.id}
          onClick={() => dismiss(t.id)}
          title="Dismiss"
          className={`pointer-events-auto max-w-sm rounded-md px-3 py-2 text-left text-xs shadow-lg ring-1 ${
            t.kind === "error"
              ? "bg-red-600 text-white ring-red-700/50"
              : "bg-neutral-800 text-neutral-100 ring-black/20 dark:bg-neutral-700"
          }`}
        >
          {t.message}
        </button>
      ))}
    </div>
  );
}
