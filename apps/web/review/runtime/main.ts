import '@fontsource-variable/dm-sans/wght.css';
import '@fontsource/marcellus/400.css';
import '../../src/newsreader.css';
import '../../src/app.css';
import '../../src/ui/shell.css';
import { mount } from 'svelte';
import Review from './Review.svelte';

const prototype = document.getElementById('prototype')!;

// Kiosk input may arrive as a mouse or as a click without a preceding touch.
function usePointerFocus() {
  prototype.removeAttribute('data-keyboard-focus');
}
window.addEventListener('pointerdown', usePointerFocus, true);
window.addEventListener('touchstart', usePointerFocus, { capture: true, passive: true });
window.addEventListener('click', event => {
  if (event.detail > 0) usePointerFocus();
}, true);
window.addEventListener('keydown', event => {
  if (['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
    prototype.setAttribute('data-keyboard-focus', '');
  }
}, true);

mount(Review, { target: prototype });
