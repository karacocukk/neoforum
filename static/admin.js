(function () {
  var themeBtn = document.getElementById('adm-theme-toggle');
  if (themeBtn) {
    themeBtn.addEventListener('click', function () {
      var cur = document.documentElement.getAttribute('data-theme') === 'dark' ? 'dark' : 'light';
      var next = cur === 'dark' ? 'light' : 'dark';
      document.documentElement.setAttribute('data-theme', next);
      try { localStorage.setItem('neo_theme_v3', next); } catch (e) {}
    });
  }

  document.querySelectorAll('[data-adm-dismiss]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var alert = btn.closest('[data-adm-alert]');
      if (alert) alert.remove();
    });
  });

  document.querySelectorAll('[data-adm-toggle]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var targetId = btn.getAttribute('data-adm-toggle');
      if (!targetId) return;
      var el = document.getElementById(targetId);
      if (!el) return;
      el.hidden = !el.hidden;
    });
  });

  document.querySelectorAll('[data-adm-confirm]').forEach(function (form) {
    form.addEventListener('submit', function (ev) {
      var msg = form.getAttribute('data-adm-confirm');
      if (msg && !window.confirm(msg)) {
        ev.preventDefault();
      }
    });
  });

  function syncNodeForm(form) {
    var activeType = 'forum';
    var checkedRadio = form.querySelector('[data-node-type-radio]:checked');
    var select = form.querySelector('[data-node-type-select]');
    if (checkedRadio) activeType = checkedRadio.value;
    else if (select) activeType = select.value;

    form.querySelectorAll('[data-node-only]').forEach(function (el) {
      var target = el.getAttribute('data-node-only');
      el.hidden = target !== activeType;
    });
  }

  document.querySelectorAll('[data-node-form]').forEach(function (form) {
    syncNodeForm(form);
    form.querySelectorAll('[data-node-type-radio], [data-node-type-select]').forEach(function (ctrl) {
      ctrl.addEventListener('change', function () { syncNodeForm(form); });
    });
  });

  // Aligned custom select dropdowns for all <select> inside admin shell
  var openWraps = [];
  function closeAllSelects(except) {
    openWraps.forEach(function (w) {
      if (w !== except) {
        w.classList.remove('is-open', 'is-dropup');
        var t = w.querySelector('.adm-select-trigger');
        var m = w.querySelector('.adm-select-menu');
        if (t) t.setAttribute('aria-expanded', 'false');
        if (m) m.hidden = true;
      }
    });
  }

  function enhanceSelect(select) {
    if (select.dataset.admEnhanced === '1') return;
    select.dataset.admEnhanced = '1';

    var wrap = document.createElement('div');
    wrap.className = 'adm-select-wrap';
    select.parentNode.insertBefore(wrap, select);
    wrap.appendChild(select);
    select.classList.add('adm-select-native');
    select.tabIndex = -1;

    var trigger = document.createElement('button');
    trigger.type = 'button';
    trigger.className = 'adm-select-trigger';
    trigger.setAttribute('aria-haspopup', 'listbox');
    trigger.setAttribute('aria-expanded', 'false');

    var valSpan = document.createElement('span');
    valSpan.className = 'adm-select-value';

    var chev = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    chev.setAttribute('class', 'adm-select-chevron');
    chev.setAttribute('viewBox', '0 0 24 24');
    chev.setAttribute('fill', 'none');
    chev.setAttribute('stroke', 'currentColor');
    chev.setAttribute('stroke-width', '2.2');
    chev.setAttribute('stroke-linecap', 'round');
    chev.setAttribute('stroke-linejoin', 'round');
    chev.setAttribute('aria-hidden', 'true');
    var poly = document.createElementNS('http://www.w3.org/2000/svg', 'polyline');
    poly.setAttribute('points', '6 9 12 15 18 9');
    chev.appendChild(poly);

    trigger.appendChild(valSpan);
    trigger.appendChild(chev);

    var menu = document.createElement('ul');
    menu.className = 'adm-select-menu';
    menu.setAttribute('role', 'listbox');
    menu.hidden = true;

    wrap.appendChild(trigger);
    wrap.appendChild(menu);
    openWraps.push(wrap);

    function renderOptions() {
      menu.innerHTML = '';
      var opts = Array.prototype.slice.call(select.options);
      opts.forEach(function (opt, idx) {
        var li = document.createElement('li');
        li.className = 'adm-select-option' + (opt.selected ? ' is-selected' : '');
        li.setAttribute('role', 'option');
        li.setAttribute('aria-selected', opt.selected ? 'true' : 'false');
        li.dataset.index = String(idx);

        var text = document.createElement('span');
        text.textContent = opt.textContent;

        var check = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        check.setAttribute('class', 'adm-select-check');
        check.setAttribute('viewBox', '0 0 24 24');
        check.setAttribute('fill', 'none');
        check.setAttribute('stroke', 'currentColor');
        check.setAttribute('stroke-width', '2.5');
        check.setAttribute('stroke-linecap', 'round');
        check.setAttribute('stroke-linejoin', 'round');
        check.setAttribute('aria-hidden', 'true');
        var cp = document.createElementNS('http://www.w3.org/2000/svg', 'polyline');
        cp.setAttribute('points', '20 6 9 17 4 12');
        check.appendChild(cp);

        li.appendChild(text);
        li.appendChild(check);
        li.addEventListener('click', function () {
          select.selectedIndex = idx;
          select.dispatchEvent(new Event('change', { bubbles: true }));
          syncLabel();
          closeAllSelects(null);
          trigger.focus();
        });
        menu.appendChild(li);
      });
    }

    function syncLabel() {
      var sel = select.options[select.selectedIndex];
      valSpan.textContent = sel ? sel.textContent : '';
      var items = menu.querySelectorAll('.adm-select-option');
      items.forEach(function (li, i) {
        var active = i === select.selectedIndex;
        li.classList.toggle('is-selected', active);
        li.setAttribute('aria-selected', active ? 'true' : 'false');
      });
    }

    renderOptions();
    syncLabel();

    if (select.id) {
      var lbl = document.querySelector('label[for="' + select.id + '"]');
      if (lbl) {
        lbl.addEventListener('click', function (ev) {
          ev.preventDefault();
          trigger.focus();
          trigger.click();
        });
      }
    }

    trigger.addEventListener('click', function (ev) {
      ev.stopPropagation();
      var willOpen = !wrap.classList.contains('is-open');
      closeAllSelects(wrap);
      if (willOpen) {
        var rect = trigger.getBoundingClientRect();
        var spaceBelow = window.innerHeight - rect.bottom;
        var dropup = spaceBelow < 220 && rect.top > spaceBelow;
        wrap.classList.toggle('is-dropup', dropup);
        wrap.classList.add('is-open');
        trigger.setAttribute('aria-expanded', 'true');
        menu.hidden = false;
      } else {
        wrap.classList.remove('is-open', 'is-dropup');
        trigger.setAttribute('aria-expanded', 'false');
        menu.hidden = true;
      }
    });

    trigger.addEventListener('keydown', function (ev) {
      if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') {
        ev.preventDefault();
        var delta = ev.key === 'ArrowDown' ? 1 : -1;
        var next = Math.max(0, Math.min(select.options.length - 1, select.selectedIndex + delta));
        if (next !== select.selectedIndex) {
          select.selectedIndex = next;
          select.dispatchEvent(new Event('change', { bubbles: true }));
          syncLabel();
        }
      } else if (ev.key === 'Escape') {
        closeAllSelects(null);
      }
    });

    select.addEventListener('change', syncLabel);
  }

  document.querySelectorAll('.adm-shell select').forEach(enhanceSelect);

  document.addEventListener('click', function () {
    closeAllSelects(null);
  });
  document.addEventListener('keydown', function (ev) {
    if (ev.key === 'Escape') closeAllSelects(null);
  });

  document.querySelectorAll('[data-add-child]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var parentId = btn.getAttribute('data-add-child');
      var form = document.querySelector('#new-forum [data-node-form]');
      if (!form) return;
      var forumRadio = form.querySelector('[data-node-type-radio][value="forum"]');
      if (forumRadio) forumRadio.checked = true;
      var parentSelect = document.getElementById('node-parent-id');
      if (parentSelect && parentId) {
        parentSelect.value = parentId;
        parentSelect.dispatchEvent(new Event('change', { bubbles: true }));
      }
      syncNodeForm(form);
      var titleInput = document.getElementById('category-name');
      if (titleInput) {
        titleInput.scrollIntoView({ behavior: 'smooth', block: 'center' });
        setTimeout(function () { titleInput.focus(); }, 180);
      }
    });
  });
})();
