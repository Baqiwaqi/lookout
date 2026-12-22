import * as React from "react";
import { confirming } from "./reviewStatus";
import type { Review } from "./useReview";

const choices = [
  { action: "click", label: "Click…", title: "Review a single left click" },
  { action: "type", label: "Type…", title: "Review text for the marked field" },
] as const;

export function PointActions({ id, review }: { readonly id: string; readonly review: Review }) {
  const status = review.status(id);
  if (status) return <p className="point-result">{status.text}</p>;
  return (
    <div className="point-actions">
      {choices.map(({ action, label, title }) => (
        <button
          key={action}
          type="button"
          title={title}
          onClick={() => {
            review.start(id, action, confirming);
          }}
        >
          {label}
        </button>
      ))}
    </div>
  );
}
