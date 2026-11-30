import '@fontsource/dm-sans/latin-400.css';
import '@fontsource/dm-sans/latin-600.css';
import '@fontsource/instrument-serif/latin-400.css';
import { flushSync, mount } from 'svelte';
import App from './App.svelte';
import './app.css';

const target = document.getElementById('app')!;
flushSync(() => mount(App, { target }));

// Studio waits for this DOM signal before adopting the instance.
target.dataset.grimoriaReady = 'true';
