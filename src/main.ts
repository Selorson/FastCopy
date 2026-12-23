import { isTauri } from "@tauri-apps/api/core";
import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";

const props = import.meta.env.DEV && !isTauri() ? { job: (await import("./dev/mock")).job } : {};

export default mount(App, { target: document.getElementById("app")!, props });
