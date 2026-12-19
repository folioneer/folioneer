import type { ButtonHTMLAttributes, ReactNode } from "react";

interface LinkButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  id: string;
  children: ReactNode;
}

/** An action written as a link inside a line of text. */
export function LinkButton({
  children,
  type = "button",
  className = "",
  ...props
}: LinkButtonProps) {
  return (
    <button
      type={type}
      className={`text-m3-primary underline-offset-2 hover:underline focus:outline-none focus-visible:rounded-sm focus-visible:ring-2 focus-visible:ring-m3-primary ${className}`}
      {...props}
    >
      {children}
    </button>
  );
}
