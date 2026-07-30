import "./app.css";
import App from "./App.svelte";
import TimerWidget from "./TimerWidget.svelte";
import { mount } from "svelte";

// Both the overlay and the timer widget are served from this single page; the
// backend opens the widget via index.html?view=timer, so we route on the query
// param and mount the matching root component.
const view = new URLSearchParams(window.location.search).get("view");
const target = document.getElementById("app")!;

const app = mount(view === "timer" ? TimerWidget : App, { target });

export default app;
