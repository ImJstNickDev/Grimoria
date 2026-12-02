import '@fontsource-variable/dm-sans/wght.css';
import '@fontsource-variable/dm-sans/wght-italic.css';
import '@fontsource/marcellus/400.css';
import './newsreader.css';
import { flushSync, mount } from 'svelte';
import App from './App.svelte';
import './app.css';

const target = document.getElementById('app')!;
flushSync(() => mount(App, { target }));

// Studio waits for this DOM signal before adopting the instance.
target.dataset.grimoriaReady = 'true';
