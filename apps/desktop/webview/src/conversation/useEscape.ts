import * as React from "react";

export function useEscape(action: () => void) {
  const escape = React.useEffectEvent(action);
  React.useEffect(() => {
    function keyDown(event: Readonly<Pick<KeyboardEvent, "key">>) {
      if (event.key === "Escape") escape();
    }
    window.addEventListener("keydown", keyDown);
    return () => {
      window.removeEventListener("keydown", keyDown);
    };
  }, []);
}
