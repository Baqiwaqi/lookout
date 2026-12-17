import * as React from "react";
import { createRoot } from "react-dom/client";
import { Lookout } from "./Lookout";

const root = document.querySelector("#root");
if (!root) throw new Error("Missing webview root");
createRoot(root).render(<Lookout />);
