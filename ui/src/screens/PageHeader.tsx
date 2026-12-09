interface PageHeaderProps {
  title: string;
}

export function PageHeader({ title }: PageHeaderProps) {
  return (
    <header className="shell-head">
      <p className="shell-crumb">Rentbook / {title}</p>
      <h1>{title}</h1>
    </header>
  );
}
