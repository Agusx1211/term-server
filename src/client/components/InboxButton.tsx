import { Inbox } from "lucide-preact";

export function InboxButton({ count, onOpen }: { count: number; onOpen: () => void }) {
  return (
    <button
      class="icon-button inbox-button"
      onClick={onOpen}
      title="Open inbox (Ctrl/Cmd + Shift + .)"
      aria-label={count ? `Open inbox, ${count} pending` : "Open inbox"}
      aria-haspopup="dialog"
      aria-keyshortcuts="Control+Shift+. Meta+Shift+."
    >
      <Inbox size={16} />
      {count > 0 && <span>{count > 99 ? "99+" : count}</span>}
    </button>
  );
}
