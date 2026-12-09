(function () {
  try {
    var theme = localStorage.getItem('neo_theme_v3');
    var width = localStorage.getItem('neo_width_v3');
    if (theme === 'dark' || theme === 'light') {
      document.documentElement.setAttribute('data-theme', theme);
    }
    if (width === 'wide' || width === 'standard') {
      document.documentElement.setAttribute('data-width', width);
    }
  } catch (_) {}
})();
