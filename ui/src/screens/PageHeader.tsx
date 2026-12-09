interface PageHeaderAction {
  label: string;
  onClick: () => void;
}

interface PageHeaderProps {
  title: string;
  action?: PageHeaderAction;
}

export function PageHeader({ title, action }: PageHeaderProps) {
  return (
    <header className="shell-head">
      <p className="shell-crumb">Rentbook / {title}</p>
      <h1>{title}</h1>
      {action && (
        <button type="button" className="btn-primary" onClick={action.onClick}>
          {action.label}
        </button>
      )}
    </header>
  );
}
