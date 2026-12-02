import '@fontsource-variable/dm-sans/wght.css';
import '@fontsource/marcellus/400.css';
import '../../src/newsreader.css';
import '../../src/app.css';
import '../../src/ui/shell.css';
import { mount } from 'svelte';
import Review from './Review.svelte';

mount(Review, { target: document.getElementById('prototype')! });
