import * as React from "react";
import { SessionStatus } from "../session/SessionStatus";
import type { Session } from "../session/useSession";
import type { WindowView } from "./useWindowView";

const icons = {
  settings:
    "m10 2-.8 2.6-2 .9-2.6-.7-2 3.5 1.9 1.9v3.6l-1.9 1.9 2 3.5 2.6-.7 2 .9L10 22h4l.8-2.6 2-.9 2.6.7 2-3.5-1.9-1.9v-3.6l1.9-1.9-2-3.5-2.6.7-2-.9L14 2zM12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z",
  expand: "M14 10l7-7m-6 0h6v6M10 14l-7 7m6 0H3v-6",
  collapse: "M21 3l-7 7m0-6v6h6M3 21l7-7m0 6v-6H4",
  close: "m6 6 12 12M6 18 18 6",
};

type IconProps = {
  readonly label: string;
  readonly icon: keyof typeof icons;
  readonly pressed?: boolean;
  readonly onClick: () => void;
};

function IconButton({ label, icon, pressed, onClick }: IconProps) {
  return (
    <button type="button" aria-label={label} aria-pressed={pressed} title={label} onClick={onClick}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d={icons[icon]} />
      </svg>
    </button>
  );
}

export function WindowHeader({
  view,
  session,
}: {
  readonly view: WindowView;
  readonly session: Session;
}) {
  return (
    <header data-tauri-drag-region="">
      <div className="brand">
        <img src="/lookout.svg" alt="" width="28" height="22" />
        <span>Lookout</span>
      </div>
      {view.error && <span role="alert">{view.error}</span>}
      <SessionStatus session={session} />
      <IconButton
        label="Speech settings"
        icon="settings"
        pressed={view.settings}
        onClick={view.toggleSettings}
      />
      <IconButton
        label={view.expanded ? "Collapse" : "Expand"}
        icon={view.expanded ? "collapse" : "expand"}
        onClick={view.toggleSize}
      />
      <IconButton label="Close" icon="close" onClick={view.close} />
    </header>
  );
}
