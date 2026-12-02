(() => {
  const key = 'grimoria.theme';
  const root = document.documentElement;
  const color = document.querySelector('meta[name="theme-color"]');

  function applyTheme(value) {
    const theme = value === 'light' ? 'light' : 'dark';
    const changed = root.dataset.theme !== theme;
    root.dataset.theme = theme;
    if (color) color.content = theme === 'light' ? '#f7f0e2' : '#17151b';
    if (changed) window.dispatchEvent(new Event('grimoria:theme-change'));
  }

  let storage;
  let savedTheme;
  try {
    storage = localStorage;
    savedTheme = storage.getItem(key);
  } catch {
    // The device may restrict storage, including on the access screen.
  }
  applyTheme(savedTheme);

  window.grimoriaAppearance = {
    setTheme(theme) {
      if (theme !== 'dark' && theme !== 'light') return;
      applyTheme(theme);
      try {
        storage?.setItem(key, theme);
      } catch {
        // Keep the selected appearance for this page.
      }
    },
  };

  window.addEventListener('storage', (event) => {
    if (storage && event.storageArea === storage && (event.key === key || event.key === null)) {
      applyTheme(event.newValue);
    }
  });
})();
