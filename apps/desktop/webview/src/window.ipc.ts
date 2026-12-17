import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";

export function closeWindow() {
  return getCurrentWindow().close();
}

export async function resizeWindow(expand: boolean, hasAnswer: boolean) {
  const size = expand
    ? new LogicalSize(Math.min(900, screen.availWidth), Math.min(660, screen.availHeight))
    : new LogicalSize(600, hasAnswer ? 250 : 120);
  const current = getCurrentWindow();
  const resized = new Promise<Event>((resolve) => {
    window.addEventListener("resize", resolve, { once: true });
  });
  await current.setSize(size);
  await resized;
  await current.center();
}
