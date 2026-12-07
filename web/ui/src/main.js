// main.js — mounts the app (the theme is applied by theme.svelte.js before the first paint of the components).
import { mount } from 'svelte';
import './app.css';
import './lib/theme.svelte.js';
import App from './App.svelte';

const app = mount(App, { target: document.getElementById('app') });
document.getElementById('boot')?.remove(); // index.html's bar: the page is there
export default app;
