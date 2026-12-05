(() => {
  const list = document.querySelector("[data-custom-nav-list]");
  if (!list) return;

  const rows = () => Array.from(list.querySelectorAll("[data-custom-nav-row]"));
  const reindex = () => {
    rows().forEach((row, index) => {
      row.querySelectorAll("[data-nav-field]").forEach((field) => {
        const key = field.dataset.navField;
        const prefix = key === "label" ? "custom_nav_label_" :
          key === "url" ? "custom_nav_url_" : "custom_nav_new_tab_";
        field.name = prefix + index;
        if (key !== "new_tab") {
          field.id = prefix + index;
          const label = field.closest(".adm-field")?.querySelector("label");
          if (label) label.htmlFor = field.id;
        }
      });
    });
  };

  list.addEventListener("click", (event) => {
    const button = event.target.closest("button");
    if (!button) return;

    if (button.matches("[data-nav-add]")) {
      const firstEmpty = rows().find((row) =>
        !row.querySelector('[data-nav-field="label"]').value.trim() &&
        !row.querySelector('[data-nav-field="url"]').value.trim()
      );
      (firstEmpty || rows().at(-1))?.querySelector('[data-nav-field="label"]')?.focus();
      return;
    }

    const row = button.closest("[data-custom-nav-row]");
    if (!row) return;
    if (button.matches("[data-nav-remove]")) {
      row.querySelectorAll("input").forEach((input) => {
        if (input.type === "checkbox") input.checked = false;
        else input.value = "";
      });
    } else if (button.dataset.navMove === "up" && row.previousElementSibling?.matches("[data-custom-nav-row]")) {
      row.parentNode.insertBefore(row, row.previousElementSibling);
    } else if (button.dataset.navMove === "down" && row.nextElementSibling?.matches("[data-custom-nav-row]")) {
      row.parentNode.insertBefore(row.nextElementSibling, row);
    }
    reindex();
  });
})();
