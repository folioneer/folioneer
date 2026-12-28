interface FieldErrorProps {
  id: string;
  error?: string;
}

/** What a field to correct says, in red under it. Renders nothing without an error. */
export function FieldError({ id, error }: FieldErrorProps) {
  if (!error) return null;
  return (
    <p id={id} role="alert" className="text-xs text-m3-error mt-1 ml-1">
      {error}
    </p>
  );
}
