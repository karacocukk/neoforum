(function () {
  // Admin sidebar behaves as a single-open accordion: opening a group closes the rest.
  var navGroups = document.querySelectorAll('.adm-nav-group');
  navGroups.forEach(function (group) {
    group.addEventListener('toggle', function () {
      if (!group.open) return;
      navGroups.forEach(function (other) {
        if (other !== group && other.open) other.open = false;
      });
    });
  });

  // The Forums parent row navigates to its page; its caret toggles the Tags sub-menu.
  document.querySelectorAll('[data-adm-nav-href]').forEach(function (summary) {
    summary.addEventListener('click', function (ev) {
      if (ev.detail === 0) return;
      if (ev.target && ev.target.closest && ev.target.closest('.adm-nav-caret')) return;
      ev.preventDefault();
      window.location.assign(summary.getAttribute('data-adm-nav-href'));
    });
    summary.addEventListener('keydown', function (ev) {
      if (ev.key !== 'Enter') return;
      ev.preventDefault();
      window.location.assign(summary.getAttribute('data-adm-nav-href'));
    });
  });

  var memberSearchForm = document.querySelector('[data-adm-member-search]');
  if (memberSearchForm) {
    var memberSearchInput = memberSearchForm.querySelector('[data-adm-member-search-input]');
    var memberResults = document.querySelector('[data-adm-member-results]');
    var memberCount = document.querySelector('[data-adm-member-count]');
    var memberSearchTimer = null;
    var memberSearchController = null;
    var memberSearchSequence = 0;

    var memberSearchUrl = function () {
      var url = new URL(memberSearchForm.getAttribute('action'), window.location.origin);
      var filterInput = memberSearchForm.querySelector('input[name="filter"]');
      var query = memberSearchInput.value.trim();
      if (filterInput && filterInput.value) url.searchParams.set('filter', filterInput.value);
      if (query) url.searchParams.set('q', query);
      else url.searchParams.delete('q');
      return url;
    };

    var syncMemberFilterLinks = function (url) {
      document.querySelectorAll('.adm-filter-tabs a').forEach(function (link) {
        var next = new URL(link.getAttribute('href'), window.location.origin);
        var query = url.searchParams.get('q');
        if (query) next.searchParams.set('q', query);
        else next.searchParams.delete('q');
        link.setAttribute('href', next.pathname + next.search);
      });
    };

    var renderMemberSearch = function (html, url) {
      if (!memberResults) return;
      var doc = new DOMParser().parseFromString(html, 'text/html');
      var results = doc.querySelector('[data-adm-member-results]');
      if (!results) return;
      memberResults.innerHTML = results.innerHTML;
      var count = doc.querySelector('[data-adm-member-count]');
      if (count && memberCount) memberCount.textContent = count.textContent;
      syncMemberFilterLinks(url);
      window.history.replaceState(null, '', url.pathname + url.search);
    };

    var runMemberSearch = function () {
      if (!memberResults) return;
      var url = memberSearchUrl();
      var sequence = ++memberSearchSequence;
      if (memberSearchController) memberSearchController.abort();
      memberSearchController = window.AbortController ? new AbortController() : null;
      memberResults.classList.add('is-loading');
      memberResults.setAttribute('aria-busy', 'true');
      var options = {
        credentials: 'same-origin',
        headers: { 'X-Requested-With': 'fetch' }
      };
      if (memberSearchController) options.signal = memberSearchController.signal;
      fetch(url.pathname + url.search, options)
        .then(function (response) {
          return response.ok ? response.text() : null;
        })
        .then(function (html) {
          if (html && sequence === memberSearchSequence) renderMemberSearch(html, url);
        })
        .catch(function () {})
        .then(function () {
          if (sequence !== memberSearchSequence || !memberResults) return;
          memberResults.classList.remove('is-loading');
          memberResults.removeAttribute('aria-busy');
        });
    };

    var scheduleMemberSearch = function () {
      clearTimeout(memberSearchTimer);
      memberSearchTimer = setTimeout(runMemberSearch, 220);
    };

    memberSearchInput.addEventListener('input', scheduleMemberSearch);
    memberSearchInput.addEventListener('search', scheduleMemberSearch);
    memberSearchForm.addEventListener('submit', function (ev) {
      ev.preventDefault();
      clearTimeout(memberSearchTimer);
      runMemberSearch();
    });
  }

  var globalModerator = document.getElementById('adm-global-moderator');
  if (globalModerator) {
    var forumScopeChecks = document.querySelectorAll('[data-forum-scope-checkbox]');
    var syncGlobalModerator = function () {
      var isGlobal = globalModerator.checked;
      forumScopeChecks.forEach(function (checkbox) {
        if (isGlobal) checkbox.checked = true;
        checkbox.disabled = isGlobal;
      });
    };
    globalModerator.addEventListener('change', syncGlobalModerator);
    syncGlobalModerator();
  }

  var themeBtn = document.getElementById('adm-theme-toggle');
  if (themeBtn) {
    themeBtn.addEventListener('click', function () {
      var cur = document.documentElement.getAttribute('data-theme') === 'dark' ? 'dark' : 'light';
      var next = cur === 'dark' ? 'light' : 'dark';
      document.documentElement.setAttribute('data-theme', next);
      try { localStorage.setItem('neo_theme_v3', next); } catch (e) {}
    });
  }

  var admAlerts = document.querySelectorAll('[data-adm-alert]');
  if (admAlerts.length) {
    try {
      var admUrl = new URL(window.location.href);
      if (admUrl.searchParams.has('notice') || admUrl.searchParams.has('err')) {
        admUrl.searchParams.delete('notice');
        admUrl.searchParams.delete('err');
        window.history.replaceState(null, '', admUrl.pathname + admUrl.search + admUrl.hash);
      }
    } catch (e) {}
    admAlerts.forEach(function (alert) {
      if (alert.classList.contains('is-ok')) {
        var timer = setTimeout(function () { alert.remove(); }, 4500);
        alert.addEventListener('mouseenter', function () { clearTimeout(timer); });
        alert.addEventListener('mouseleave', function () {
          timer = setTimeout(function () { alert.remove(); }, 2000);
        });
      }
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

  document.querySelectorAll('[data-adm-secret-toggle]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var inputId = btn.getAttribute('data-adm-secret-toggle');
      var input = inputId && document.getElementById(inputId);
      if (!input) return;
      var showing = input.type === 'password';
      input.type = showing ? 'text' : 'password';
      btn.setAttribute('aria-pressed', showing ? 'true' : 'false');
      btn.setAttribute('aria-label', showing ? btn.getAttribute('data-hide-label') : btn.getAttribute('data-show-label'));
      btn.classList.toggle('is-visible', showing);
    });
  });

  document.addEventListener('submit', function (ev) {
    var form = ev.target;
    if (!form || !form.getAttribute) return;
    var msg = form.getAttribute('data-adm-confirm');
    if (msg && !window.confirm(msg)) {
      ev.preventDefault();
    }
  });

  function syncNodeForm(form) {
    var activeType = 'forum';
    var checkedRadio = form.querySelector('[data-node-type-radio]:checked');
    var select = form.querySelector('[data-node-type-select]');
    if (checkedRadio) activeType = checkedRadio.value;
    else if (select) activeType = select.value;

    form.querySelectorAll('[data-node-only]').forEach(function (el) {
      var target = el.getAttribute('data-node-only');
      el.hidden = !target.split(',').includes(activeType);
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
      var lastGroup = null;
      opts.forEach(function (opt, idx) {
        if (opt.parentNode && opt.parentNode.tagName === 'OPTGROUP' && opt.parentNode !== lastGroup) {
          lastGroup = opt.parentNode;
          var grp = document.createElement('li');
          grp.className = 'adm-select-group';
          grp.setAttribute('role', 'presentation');
          grp.textContent = lastGroup.label || '';
          menu.appendChild(grp);
        }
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

  document.addEventListener('click', function (ev) {
    closeAllSelects(null);
    var openMenus = document.querySelectorAll('.adm-menu[open]');
    openMenus.forEach(function (menu) {
      if (!menu.contains(ev.target)) menu.removeAttribute('open');
    });
  });
  document.addEventListener('keydown', function (ev) {
    if (ev.key === 'Escape') {
      closeAllSelects(null);
      document.querySelectorAll('.adm-menu[open]').forEach(function (menu) {
        menu.removeAttribute('open');
      });
    }
  });

  // Floating row action menus (.adm-menu): position with fixed coords so tables never clip
  function positionRowMenu(menu) {
    var summary = menu.querySelector('summary');
    var panel = menu.querySelector('.adm-menu-panel');
    if (!summary || !panel) return;
    var rect = summary.getBoundingClientRect();
    var panelW = panel.offsetWidth || 196;
    var panelH = panel.offsetHeight || 220;
    var left = Math.max(8, Math.min(rect.right - panelW, window.innerWidth - panelW - 8));
    var spaceBelow = window.innerHeight - rect.bottom - 8;
    var top = spaceBelow < panelH && rect.top > spaceBelow
      ? Math.max(8, rect.top - panelH - 4)
      : Math.min(window.innerHeight - panelH - 8, rect.bottom + 4);
    panel.style.left = left + 'px';
    panel.style.top = top + 'px';
  }

  document.addEventListener('toggle', function (ev) {
    var menu = ev.target;
    if (!menu || !menu.classList || !menu.classList.contains('adm-menu')) return;
    if (!menu.open) return;
    document.querySelectorAll('.adm-menu[open]').forEach(function (other) {
      if (other !== menu) other.removeAttribute('open');
    });
    positionRowMenu(menu);
  }, true);

  var mainWrap = document.querySelector('.adm-main-wrap');
  if (mainWrap) {
    mainWrap.addEventListener('scroll', function () {
      document.querySelectorAll('.adm-menu[open]').forEach(function (menu) {
        menu.removeAttribute('open');
      });
    }, { passive: true });
  }
  window.addEventListener('resize', function () {
    document.querySelectorAll('.adm-menu[open]').forEach(positionRowMenu);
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

  // Mail provider dynamic panel switching & SMTP quick presets
  var mailForm = document.querySelector('[data-mail-settings-form]');
  if (mailForm) {
    var providerSelect = mailForm.querySelector('[data-mail-provider-select]');
    var smtpPanel = mailForm.querySelector('[data-mail-provider-panel="smtp"]');
    var apiPanel = mailForm.querySelector('[data-mail-provider-panel="api"]');

    function syncMailProvider() {
      if (!providerSelect) return;
      var active = providerSelect.value || 'disabled';
      var opt = providerSelect.options[providerSelect.selectedIndex];
      var isSmtp = active === 'smtp';
      var isApi = active !== 'disabled' && !isSmtp;

      if (smtpPanel) smtpPanel.hidden = !isSmtp;
      if (apiPanel) {
        apiPanel.hidden = !isApi;
        if (isApi && opt) {
          var titleEl = apiPanel.querySelector('[data-api-panel-title]');
          var hintEl = apiPanel.querySelector('[data-api-panel-hint]');
          var keyInput = apiPanel.querySelector('[data-api-key-input]');
          var savedBadge = apiPanel.querySelector('[data-api-saved-badge]');
          var clearWrap = apiPanel.querySelector('[data-api-clear-wrap]');
          var clearInput = apiPanel.querySelector('[data-api-clear-input]');
          var savedRaw = apiPanel.getAttribute('data-saved-api-providers') || '';
          var savedList = savedRaw ? savedRaw.split(',') : [];
          var hasSaved = savedList.indexOf(active) !== -1;

          if (titleEl) titleEl.textContent = opt.getAttribute('data-api-title') || 'API';
          if (hintEl) hintEl.textContent = opt.getAttribute('data-api-hint') || '';
          if (savedBadge) savedBadge.hidden = !hasSaved;
          if (clearWrap) clearWrap.hidden = !hasSaved;
          if (clearInput && !hasSaved) clearInput.checked = false;
          if (keyInput) {
            var keepPh = apiPanel.getAttribute('data-keep-placeholder') || '';
            var rawPh = opt.getAttribute('data-api-placeholder') || '••••••••••••';
            keyInput.placeholder = hasSaved ? keepPh : rawPh;
          }

          var activeExtra = opt.getAttribute('data-api-extra') || '';
          apiPanel.querySelectorAll('[data-api-extra-field]').forEach(function (el) {
            el.hidden = el.getAttribute('data-api-extra-field') !== activeExtra;
          });
        }
      }
    }

    syncMailProvider();
    if (providerSelect) {
      providerSelect.addEventListener('change', syncMailProvider);
    }

    var smtpPreset = mailForm.querySelector('[data-smtp-preset]');
    if (smtpPreset) {
      smtpPreset.addEventListener('change', function () {
        var opt = smtpPreset.options[smtpPreset.selectedIndex];
        if (!opt || !opt.value) return;
        var host = opt.getAttribute('data-host') || '';
        var port = opt.getAttribute('data-port') || '587';
        var sec = opt.getAttribute('data-sec') || 'starttls';
        var hostInput = document.getElementById('smtp_host');
        var portInput = document.getElementById('smtp_port');
        var secSelect = document.getElementById('smtp_security');
        if (hostInput && host) hostInput.value = host;
        if (portInput && port) portInput.value = port;
        if (secSelect && sec) {
          secSelect.value = sec;
          secSelect.dispatchEvent(new Event('change', { bubbles: true }));
        }
      });
    }
  }

  // Email template tabs, variable insertion, and live sandboxed preview
  var tplTabs = document.querySelectorAll('[data-mail-tpl-tab]');
  var tplPanels = document.querySelectorAll('[data-mail-tpl-panel]');
  if (tplTabs.length && tplPanels.length) {
    var lastFocusedField = null;

    function escapeHtml(str) {
      return String(str)
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
    }

    function renderPanelPreview(panel, forceRemount) {
      if (!panel) return;
      var subjInput = panel.querySelector('[data-mail-subject-input]');
      var htmlInput = panel.querySelector('[data-mail-html-input]');
      var subjOut = panel.querySelector('[data-mail-preview-subject]');
      var frame = panel.querySelector('[data-mail-preview-frame]');
      if (!subjInput || !htmlInput || !frame) return;

      var key = panel.getAttribute('data-mail-tpl-panel') || 'test_email';
      var site = panel.getAttribute('data-sample-site') || 'https://forum.example.com';
      var forumName = panel.getAttribute('data-sample-forum') || 'NeoForum';
      var username = panel.getAttribute('data-sample-user') || 'admin';
      var email = panel.getAttribute('data-sample-email') || 'member@example.com';
      var actionUrl = key === 'password_reset'
        ? site + '/reset-password#example-preview-token'
        : key === 'email_verification'
          ? site + '/verify-email#example-preview-token'
          : key === 'followed_reply'
            ? site + '/threads/sample-discussion.1/#post-2'
            : site;
      var expires = key === 'email_verification' ? '1440' : '30';
      var year = String(new Date().getFullYear());
      var threadTitle = 'Sample Discussion Thread';
      var replyAuthor = 'alex';
      var replySnippet = 'Thanks for sharing this update. Here is a quick follow-up with the details.';
      var unsubscribeUrl = site + '/email/unsubscribe?token=example-token';
      var threadUnfollowUrl = site + '/email/unsubscribe?token=example-token&thread=1';

      function subVars(src, htmlMode) {
        var f = htmlMode ? escapeHtml : function (v) { return v; };
        return src
          .replace(/\{\{forum_name\}\}/g, f(forumName))
          .replace(/\{\{site_url\}\}/g, f(site))
          .replace(/\{\{username\}\}/g, f(username))
          .replace(/\{\{email\}\}/g, f(email))
          .replace(/\{\{action_url\}\}/g, f(actionUrl))
          .replace(/\{\{expires_minutes\}\}/g, f(expires))
          .replace(/\{\{year\}\}/g, f(year))
          .replace(/\{\{thread_title\}\}/g, f(threadTitle))
          .replace(/\{\{reply_author\}\}/g, f(replyAuthor))
          .replace(/\{\{reply_snippet\}\}/g, f(replySnippet))
          .replace(/\{\{unsubscribe_url\}\}/g, f(unsubscribeUrl))
          .replace(/\{\{thread_unfollow_url\}\}/g, f(threadUnfollowUrl));
      }

      if (subjOut) {
        subjOut.textContent = subVars(subjInput.value, false);
      }

      var renderedHtml = subVars(htmlInput.value, true);
      if (forceRemount && frame.parentNode) {
        void panel.offsetWidth;
        var fresh = document.createElement('iframe');
        fresh.className = frame.className;
        fresh.setAttribute('sandbox', '');
        fresh.setAttribute('title', frame.getAttribute('title') || '');
        fresh.setAttribute('data-mail-preview-frame', '');
        frame.parentNode.replaceChild(fresh, frame);
        fresh.srcdoc = renderedHtml;
      } else {
        frame.srcdoc = renderedHtml;
      }
    }

    function activateTplTab(key) {
      tplTabs.forEach(function (btn) {
        btn.classList.toggle('is-active', btn.getAttribute('data-mail-tpl-tab') === key);
      });
      tplPanels.forEach(function (panel) {
        var active = panel.getAttribute('data-mail-tpl-panel') === key;
        panel.hidden = !active;
        if (active) {
          renderPanelPreview(panel, true);
          lastFocusedField = panel.querySelector('[data-mail-html-input]');
        }
      });
    }

    tplTabs.forEach(function (btn) {
      btn.addEventListener('click', function () {
        activateTplTab(btn.getAttribute('data-mail-tpl-tab'));
      });
    });

    tplPanels.forEach(function (panel) {
      panel.querySelectorAll('input[type="text"], input:not([type]), textarea').forEach(function (el) {
        el.addEventListener('focus', function () {
          lastFocusedField = el;
        });
      });
      var subjInput = panel.querySelector('[data-mail-subject-input]');
      var htmlInput = panel.querySelector('[data-mail-html-input]');
      var timer = null;
      function schedulePreview() {
        clearTimeout(timer);
        timer = setTimeout(function () { renderPanelPreview(panel); }, 120);
      }
      if (subjInput) subjInput.addEventListener('input', schedulePreview);
      if (htmlInput) htmlInput.addEventListener('input', schedulePreview);

      var previewWrap = panel.querySelector('[data-mail-preview-wrap]');
      panel.querySelectorAll('[data-preview-mode]').forEach(function (modeBtn) {
        modeBtn.addEventListener('click', function () {
          var mode = modeBtn.getAttribute('data-preview-mode');
          panel.querySelectorAll('[data-preview-mode]').forEach(function (b) {
            b.classList.toggle('is-active', b === modeBtn);
          });
          if (previewWrap) {
            previewWrap.classList.toggle('is-mobile', mode === 'mobile');
          }
        });
      });

      if (!panel.hidden) {
        renderPanelPreview(panel);
        lastFocusedField = htmlInput;
      }
    });

    document.querySelectorAll('[data-insert-var]').forEach(function (chip) {
      chip.addEventListener('click', function () {
        var token = chip.getAttribute('data-insert-var') || '';
        var activePanel = document.querySelector('[data-mail-tpl-panel]:not([hidden])');
        if (!activePanel) return;
        var field = (lastFocusedField && activePanel.contains(lastFocusedField))
          ? lastFocusedField
          : activePanel.querySelector('[data-mail-html-input]');
        if (!field) return;
        var start = typeof field.selectionStart === 'number' ? field.selectionStart : field.value.length;
        var end = typeof field.selectionEnd === 'number' ? field.selectionEnd : field.value.length;
        field.value = field.value.slice(0, start) + token + field.value.slice(end);
        field.focus();
        field.setSelectionRange(start + token.length, start + token.length);
        field.dispatchEvent(new Event('input', { bubbles: true }));
      });
    });
  }

  var tagAddPanel = document.getElementById('tag-add-panel');
  var tagAddToggle = document.querySelector('[data-tag-add-toggle]');

  function closeTagEditPanels(except) {
    document.querySelectorAll('[data-tag-edit-panel]').forEach(function (panel) {
      if (panel === except) return;
      panel.hidden = true;
      var button = document.querySelector('[data-tag-edit-toggle][aria-controls="' + panel.id + '"]');
      if (button) button.setAttribute('aria-expanded', 'false');
    });
  }

  function setTagAddOpen(open) {
    if (!tagAddPanel) return;
    tagAddPanel.hidden = !open;
    if (tagAddToggle) tagAddToggle.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (open) closeTagEditPanels(null);
  }

  if (tagAddToggle && tagAddPanel) {
    tagAddToggle.addEventListener('click', function () {
      setTagAddOpen(tagAddPanel.hidden);
    });
  }

  document.querySelectorAll('[data-tag-add-cancel]').forEach(function (button) {
    button.addEventListener('click', function () {
      setTagAddOpen(false);
    });
  });

  document.querySelectorAll('[data-tag-edit-toggle]').forEach(function (button) {
    button.addEventListener('click', function () {
      var panelId = button.getAttribute('aria-controls');
      var panel = panelId && document.getElementById(panelId);
      if (!panel) return;
      var open = panel.hidden;
      closeTagEditPanels(panel);
      setTagAddOpen(false);
      panel.hidden = !open;
      button.setAttribute('aria-expanded', open ? 'true' : 'false');
      if (open) {
        var nameInput = panel.querySelector('[data-tag-name]');
        if (nameInput) nameInput.focus();
      }
    });
  });

  document.querySelectorAll('[data-tag-edit-cancel]').forEach(function (button) {
    button.addEventListener('click', function () {
      var panel = button.closest('[data-tag-edit-panel]');
      if (!panel) return;
      panel.hidden = true;
      var toggle = document.querySelector('[data-tag-edit-toggle][aria-controls="' + panel.id + '"]');
      if (toggle) toggle.setAttribute('aria-expanded', 'false');
    });
  });

  function normalizeTagColor(value) {
    var color = String(value || '').trim().toLowerCase();
    if (!color) return null;
    if (color.charAt(0) !== '#') color = '#' + color;
    return /^#[0-9a-f]{6}$/.test(color) ? color : null;
  }

  function tagBadgeTextColor(color) {
    var hex = color.replace('#', '');
    var red = parseInt(hex.slice(0, 2), 16);
    var green = parseInt(hex.slice(2, 4), 16);
    var blue = parseInt(hex.slice(4, 6), 16);
    var luminance = (red * 299 + green * 587 + blue * 114) / 1000;
    return luminance > 155 ? '#142942' : '#ffffff';
  }

  function updateTagPreview(form) {
    var picker = form.querySelector('[data-tag-color-picker]');
    var code = form.querySelector('[data-tag-color-code]');
    var preview = form.querySelector('[data-tag-preview]');
    var name = form.querySelector('[data-tag-name]');
    if (!preview) return;
    var typed = code ? normalizeTagColor(code.value) : null;
    var picked = picker ? normalizeTagColor(picker.value) : null;
    var color = typed || picked || '#4d6b99';
    if (typed && picker) picker.value = typed;
    preview.style.background = color;
    preview.style.borderColor = color;
    preview.style.color = tagBadgeTextColor(color);
    preview.textContent = (name && name.value.trim()) || preview.getAttribute('data-preview-empty') || '';
  }

  document.querySelectorAll('[data-tag-editor]').forEach(function (form) {
    var picker = form.querySelector('[data-tag-color-picker]');
    var code = form.querySelector('[data-tag-color-code]');
    var name = form.querySelector('[data-tag-name]');
    if (picker && code) {
      picker.addEventListener('input', function () {
        code.value = picker.value;
        updateTagPreview(form);
      });
    }
    if (code) {
      code.addEventListener('input', function () {
        updateTagPreview(form);
      });
    }
    if (name) {
      name.addEventListener('input', function () {
        updateTagPreview(form);
      });
    }
    updateTagPreview(form);
  });

  var currentAdminPath = window.location.pathname.replace(/\/+$/, '');
  document.querySelectorAll('.adm-nav-subitem').forEach(function (link) {
    try {
      var url = new URL(link.getAttribute('href'), window.location.origin);
      if (url.pathname.replace(/\/+$/, '') === currentAdminPath) link.classList.add('is-active');
    } catch (_) {}
  });
})();
