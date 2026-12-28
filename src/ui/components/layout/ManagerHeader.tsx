import type { ReactNode } from "react";
import { SearchField } from "../field";

/** The search over the page's list. */
export interface ManagerSearch {
  id: string;
  term: string;
  onChange: (value: string) => void;
  placeholder?: string;
}

interface ManagerHeaderProps {
  /** None: the page's list has no search. */
  search?: ManagerSearch;
  actions?: ReactNode;
}

export function ManagerHeader({ search, actions }: ManagerHeaderProps) {
  return (
    <div className="p-4 flex items-center gap-4">
      <div className="flex-1">
        {search && (
          <SearchField
            id={search.id}
            value={search.term}
            onChange={search.onChange}
            placeholder={search.placeholder}
          />
        )}
      </div>
      {actions}
    </div>
  );
}
