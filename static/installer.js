const languageMenus = document.querySelectorAll(".installer-language-menu");

document.addEventListener("pointerdown", (event) => {
  languageMenus.forEach((menu) => {
    if (menu.open && !menu.contains(event.target)) {
      menu.open = false;
    }
  });
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    languageMenus.forEach((menu) => {
      menu.open = false;
    });
  }
});
