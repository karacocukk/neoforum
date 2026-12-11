(function () {
  var field = document.querySelector('[data-prefix-field]');
  if (!field) return;

  var input = field.querySelector('[data-prefix-input]');
  var chipList = field.querySelector('[data-prefix-chip-list]');
  var tagsValue = field.querySelector('[data-prefix-tags-value]');
  var panel = field.querySelector('[data-prefix-suggestions]');
  var datalist = document.getElementById('prefix-suggestions');
  var removeLabel = field.getAttribute('data-prefix-remove-label') || 'Remove tag';
  var maxLabel = field.getAttribute('data-prefix-max-label') || 'Maximum 3 tags';
  var inputPlaceholder = input.placeholder;
  if (!input || !chipList || !tagsValue || !panel) return;

  var MAX_TAGS = 3;
  var options = datalist
    ? Array.prototype.slice.call(datalist.options).map(function (option) {
        return option.value;
      })
    : [];
  var tags = [];
  var matches = [];
  var activeIndex = -1;

  if (datalist) input.removeAttribute('list');

  function normalize(value) {
    return value.trim().replace(/^#+\s*/, '').slice(0, 32);
  }

  function hasTag(value) {
    var lower = value.toLocaleLowerCase();
    return tags.some(function (tag) {
      return tag.toLocaleLowerCase() === lower;
    });
  }

  function syncForm() {
    tagsValue.value = tags.length ? JSON.stringify(tags) : '';
  }

  function hideSuggestions() {
    panel.hidden = true;
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
    activeIndex = -1;
  }

  function renderChips() {
    chipList.innerHTML = '';
    var atLimit = tags.length >= MAX_TAGS;
    input.disabled = atLimit;
    input.placeholder = atLimit ? maxLabel : inputPlaceholder;
    tags.forEach(function (tag, index) {
      var chip = document.createElement('span');
      chip.className = 'prefix-chip';
      var text = document.createElement('span');
      text.className = 'prefix-chip-text';
      text.textContent = tag;
      var remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'prefix-chip-remove';
      remove.setAttribute('data-prefix-remove', String(index));
      remove.setAttribute('aria-label', removeLabel + ': ' + tag);
      remove.textContent = '\u00d7';
      remove.addEventListener('click', function () {
        tags.splice(index, 1);
        syncForm();
        renderChips();
        input.focus();
      });
      chip.appendChild(text);
      chip.appendChild(remove);
      chipList.appendChild(chip);
    });
  }

  function addTag(value) {
    var clean = normalize(value);
    if (!clean || tags.length >= MAX_TAGS || hasTag(clean)) return false;
    tags.push(clean);
    syncForm();
    renderChips();
    input.value = '';
    hideSuggestions();
    return true;
  }

  function showSuggestions() {
    var query = normalize(input.value).toLocaleLowerCase();
    if (!query) {
      hideSuggestions();
      return;
    }
    matches = options
      .filter(function (option) {
        return !hasTag(option) && option.toLocaleLowerCase().indexOf(query) !== -1;
      })
      .sort(function (a, b) {
        var aStarts = a.toLocaleLowerCase().indexOf(query) === 0 ? 0 : 1;
        var bStarts = b.toLocaleLowerCase().indexOf(query) === 0 ? 0 : 1;
        return aStarts - bStarts || a.toLocaleLowerCase().localeCompare(b.toLocaleLowerCase());
      })
      .slice(0, 6);

    if (!matches.length) {
      hideSuggestions();
      return;
    }

    panel.innerHTML = '';
    matches.forEach(function (value, index) {
      var option = document.createElement('button');
      option.type = 'button';
      option.className = 'prefix-suggestion';
      option.id = 'prefix-suggestion-' + index;
      option.setAttribute('role', 'option');
      option.setAttribute('data-prefix-suggestion', value);
      option.textContent = value;
      panel.appendChild(option);
    });
    panel.hidden = false;
    input.setAttribute('aria-expanded', 'true');
    activeIndex = -1;
  }

  function highlight(index) {
    var items = panel.querySelectorAll('[data-prefix-suggestion]');
    if (!items.length) return;
    activeIndex = (index + items.length) % items.length;
    items.forEach(function (item, itemIndex) {
      var active = itemIndex === activeIndex;
      item.classList.toggle('is-active', active);
      item.setAttribute('aria-selected', active ? 'true' : 'false');
    });
    input.setAttribute('aria-activedescendant', items[activeIndex].id);
  }

  input.addEventListener('input', showSuggestions);
  input.addEventListener('focus', showSuggestions);

  input.addEventListener('keydown', function (ev) {
    if (ev.key === 'Enter') {
      var value = activeIndex >= 0 && matches[activeIndex] ? matches[activeIndex] : input.value;
      var clean = normalize(value);
      if (!clean) return;
      ev.preventDefault();
      addTag(value);
      input.focus();
    } else if (ev.key === 'ArrowDown') {
      if (!panel.hidden) {
        ev.preventDefault();
        highlight(activeIndex + 1);
      }
    } else if (ev.key === 'ArrowUp') {
      if (!panel.hidden) {
        ev.preventDefault();
        highlight(activeIndex - 1);
      }
    } else if (ev.key === 'Escape') {
      hideSuggestions();
    }
  });

  panel.addEventListener('mousedown', function (ev) {
    ev.preventDefault();
  });

  panel.addEventListener('click', function (ev) {
    var option = ev.target.closest('[data-prefix-suggestion]');
    if (option) {
      addTag(option.getAttribute('data-prefix-suggestion'));
      input.focus();
    }
  });

  input.addEventListener('blur', function () {
    window.setTimeout(hideSuggestions, 120);
  });

  if (input.form) {
    input.form.addEventListener('submit', function () {
      addTag(input.value);
      syncForm();
    });
  }

  syncForm();
  renderChips();
})();
