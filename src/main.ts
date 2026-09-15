import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import "./lib/styles/tokens.css";
import "./lib/styles/base.css";
import "./lib/styles/legacy.css";
import "./lib/styles/routes/workbench.css";
import "./lib/styles/routes/breakpoints.css";
import "./lib/styles/routes/rewrite.css";
import "./lib/styles/routes/scripts.css";
import "./lib/styles/routes/devices.css";
import "./lib/styles/routes/capture.css";
import "./lib/styles/routes/settings.css";

const app = mount(App, { target: document.getElementById("app")! });

export default app;
