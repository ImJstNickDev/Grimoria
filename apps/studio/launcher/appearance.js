(() => {
  const key = 'grimoria-studio-theme';
  const { dataset } = document.documentElement;

  try {
    dataset.theme = localStorage.getItem(key) === 'light' ? 'light' : 'dark';
  } catch {
    dataset.theme = 'dark';
  }

  document.addEventListener('DOMContentLoaded', () => {
    const theme = document.querySelector('#theme');
    theme.value = dataset.theme;
    theme.addEventListener('change', () => {
      dataset.theme = theme.value === 'light' ? 'light' : 'dark';
      try {
        localStorage.setItem(key, dataset.theme);
      } catch {
        // The current window can still change theme if its storage is unavailable.
      }
    });
  }, { once: true });
})();
