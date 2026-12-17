import { getCurrentWindow } from "@tauri-apps/api/window";

export function closeWindow() {
  return getCurrentWindow().close();
}
