interface ProgressBarProps {
  percent: number;
  label: string;
  className?: string;
}

export function ProgressBar({ percent, label, className = "" }: ProgressBarProps) {
  return (
    <div
      className={`h-1.5 bg-m3-outline/30 rounded-full overflow-hidden ${className}`}
      role="progressbar"
      aria-label={label}
      aria-valuenow={percent}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div
        className="h-full bg-m3-primary rounded-full transition-all"
        style={{ width: `${percent}%` }}
      />
    </div>
  );
}
