export const PAGES = ["Overview", "Properties", "Tenants", "Leases", "Arrears", "Expenses", "Vendors", "Documents", "Backup", "Settings"] as const;
export type Page = (typeof PAGES)[number];

const ICONS: Record<Page, string> = {
  Overview: "◎",
  Properties: "⌂",
  Tenants: "☺",
  Leases: "▤",
  Arrears: "⚠",
  Expenses: "¤",
  Vendors: "⚒",
  Documents: "▦",
  Backup: "⤓",
  Settings: "⚙",
};

interface SidebarProps {
  page: Page;
  onNavigate: (page: Page) => void;
  onLock: () => void;
}

export function Sidebar({ page, onNavigate, onLock }: SidebarProps) {
  return (
    <aside className="shell-side">
      <div className="shell-brand">
        <span className="shell-logo" aria-hidden="true">
          R
        </span>
        Rentbook
      </div>
      <nav aria-label="Pages" className="shell-nav">
        {PAGES.map((name) => (
          <button
            key={name}
            type="button"
            aria-current={name === page ? "page" : undefined}
            onClick={() => onNavigate(name)}
          >
            <span className="shell-icon" aria-hidden="true">
              {ICONS[name]}
            </span>
            {name}
          </button>
        ))}
      </nav>
      <div className="shell-side-foot">
        <p className="shell-vault">
          <span className="shell-dot" aria-hidden="true" />
          Vault unlocked
          <small>Auto-locks after 15 min idle</small>
        </p>
        <button type="button" className="shell-lock" onClick={onLock}>
          Lock now
        </button>
      </div>
    </aside>
  );
}
