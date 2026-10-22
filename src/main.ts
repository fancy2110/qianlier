import { mount } from "svelte";
import App from "./App.svelte";
import {
    startupMark,
    startupMarkNavigationTimeline,
} from "$lib/utils/startupPerf";
import { armSplashFallback } from "$lib/utils/splash";
import { registerFrontendLogForwarding } from "$lib/utils/frontendLog";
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

startupMark("main_entry");
armSplashFallback();
registerFrontendLogForwarding();

const app = mount(App, { target: document.getElementById("app")! });

startupMarkNavigationTimeline();

export default app;
