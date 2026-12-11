(function () {
  var field = document.querySelector('[data-prefix-field]');
  if (!field) return;

  var input = field.querySelector('[data-prefix-input]');
  var chip = field.querySelector('[data-prefix-chip]');
  var chipText = field.querySelector('[data-prefix-chip-text]');
  var remove = field.querySelector('[data-prefix-remove]');
  var panel = field.querySelector('[data-prefix-suggestions]');
  var datalist = document.getElementById('prefix-suggestions');
  if (!input || !chip || !chipText || !remove || !panel) return;

  var options = datalist
    ? Array.prototype.slice.call(datalist.options).map(function (option) {
        return option.value;
      })
    : [];
  var matches = [];
  var activeIndex = -1;

  if (datalist) input.removeAttribute('list');

  function normalize(value) {
    return value.trim().replace(/^#+\s*/, '').slice(0, 32);
  }

  function hideSuggestions() {
    panel.hidden = true;
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
    activeIndex = -1;
  }

  function showSuggestions() {
    var query = normalize(input.value).toLocaleLowerCase();
    if (!query || field.classList.contains('has-value')) {
      hideSuggestions();
      return;
    }
    matches = options
      .filter(function (option) {
        return option.toLocaleLowerCase().indexOf(query) !== -1;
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

  function commit(value) {
    var clean = normalize(value);
    if (!clean) return false;
    input.value = clean;
    chipText.textContent = clean;
    chip.hidden = false;
    field.classList.add('has-value');
    hideSuggestions();
    input.blur();
    return true;
  }

  function clear() {
    input.value = '';
    chipText.textContent = '';
    chip.hidden = true;
    field.classList.remove('has-value');
    hideSuggestions();
    input.focus();
    showSuggestions();
  }

  input.addEventListener('input', showSuggestions);
  input.addEventListener('focus', showSuggestions);

  input.addEventListener('keydown', function (ev) {
    if (ev.key === 'Enter') {
      var value = activeIndex >= 0 && matches[activeIndex] ? matches[activeIndex] : input.value;
      if (normalize(value)) {
        ev.preventDefault();
        commit(value);
      }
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
    if (option) commit(option.getAttribute('data-prefix-suggestion'));
  });

  input.addEventListener('blur', function () {
    window.setTimeout(hideSuggestions, 120);
  });

  remove.addEventListener('click', clear);

  if (input.form) {
    input.form.addEventListener('submit', function () {
      var clean = normalize(input.value);
      if (clean) input.value = clean;
    });
  }

  if (input.value) commit(input.value);
})();
