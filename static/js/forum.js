(function () {
  var root = document.documentElement;
  var basePath = document.body.dataset.basePath || '';

  document.addEventListener('click', function (event) {
    var target = event.target instanceof Element ? event.target : null;
    if (!target) return;

    var confirmControl = target.closest('[data-confirm-click]');
    if (confirmControl && !window.confirm(confirmControl.dataset.confirmClick || 'Are you sure?')) {
      event.preventDefault();
      event.stopImmediatePropagation();
      return;
    }

    var control = target.closest('[data-action]');
    if (!control) return;
    switch (control.dataset.action) {
      case 'copy-post-link': window.copyPostLink(control.dataset.postUrl, control); break;
      case 'share-post': window.sharePost(control); break;
      case 'toggle-post-quote': window.togglePostQuote(control); break;
      case 'quote-post': window.quotePost(control); break;
      case 'insert-selected-quotes': window.insertSelectedQuotes(); break;
      case 'clear-selected-quotes': window.clearSelectedPostQuotes(); break;
      case 'share-thread': if (window.shareThread) window.shareThread(control); break;
      case 'copy-page-link': window.copyPageLink(control); break;
      case 'toggle-filter-menu': window.toggleFilterMenu(); break;
      case 'mark-row-read': window.markRowRead(control); break;
      case 'scroll-top': window.scrollTo({ top: 0, behavior: 'smooth' }); break;
      case 'scroll-bottom': window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'smooth' }); break;
    }
  }, true);

  document.addEventListener('submit', function (event) {
    var form = event.target instanceof HTMLFormElement ? event.target : null;
    if (form && form.hasAttribute('data-confirm-submit')
      && !window.confirm(form.dataset.confirmSubmit || 'Are you sure?')) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, true);

  document.body.addEventListener('htmx:configRequest', function (event) {
    var token = document.querySelector('meta[name="csrf-token"]')?.content;
    if (token) event.detail.headers['X-CSRF-Token'] = token;
  });

  function formatLocalTimes(scope) {
    (scope || document).querySelectorAll('time[data-local-time]').forEach(function (time) {
      if (!time.dateTime || time.dataset.localised) return;
      var date = new Date(time.dateTime);
      if (Number.isNaN(date.getTime())) return;
      try {
        time.textContent = new Intl.DateTimeFormat(document.documentElement.lang || undefined, {
          dateStyle: 'medium', timeStyle: 'short'
        }).format(date);
        time.dataset.localised = '1';
      } catch (_) {}
    });
  }
  formatLocalTimes(document);
  document.body.addEventListener('htmx:afterSwap', function (event) { formatLocalTimes(event.target); });

  var updateTabScrollHints = function () {
    document.querySelectorAll('.nf-tabs-wrap').forEach(function (wrapper) {
      var tabs = wrapper.querySelector('.nf-tabs');
      var hint = wrapper.querySelector('.nf-tabs-scroll-hint');
      if (!tabs || !hint) return;
      hint.hidden = tabs.scrollWidth <= tabs.clientWidth + 1 || tabs.scrollLeft + tabs.clientWidth >= tabs.scrollWidth - 1;
    });
  };
  updateTabScrollHints();
  document.querySelectorAll('.nf-tabs').forEach(function (tabs) {
    tabs.addEventListener('scroll', updateTabScrollHints, { passive: true });
  });
  window.addEventListener('resize', updateTabScrollHints);
  document.body.addEventListener('htmx:afterSwap', updateTabScrollHints);

  var updateAccountNavScrollHints = function () {
    document.querySelectorAll('.profile-hub-scroll-wrap').forEach(function (wrapper) {
      var links = wrapper.querySelector('.profile-hub-links');
      var left = wrapper.querySelector('.profile-hub-arrow-left');
      var right = wrapper.querySelector('.profile-hub-arrow-right');
      if (!links || !left || !right) return;
      var max = links.scrollWidth - links.clientWidth;
      left.hidden = max <= 2 || links.scrollLeft <= 2;
      right.hidden = max <= 2 || links.scrollLeft >= max - 2;
    });
  };
  var accountNavStep = function (links) {
    return Math.max(80, Math.round(links.clientWidth * 0.6));
  };
  var prefersReducedMotion = function () {
    return window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  };
  var centerAccountNavActive = function (wrapper, animate) {
    var links = wrapper.querySelector('.profile-hub-links');
    var active = links && links.querySelector('.profile-hub-link.is-active');
    if (!links || !active) return;
    var stripRect = links.getBoundingClientRect();
    var activeRect = active.getBoundingClientRect();
    var delta = (activeRect.left + activeRect.width / 2) - (stripRect.left + stripRect.width / 2);
    var target = Math.max(0, Math.min(links.scrollLeft + delta, links.scrollWidth - links.clientWidth));
    if (Math.abs(target - links.scrollLeft) <= 2) return;
    if (animate && !prefersReducedMotion()) {
      links.scrollTo({ left: target, behavior: 'smooth' });
    } else {
      links.scrollLeft = target;
    }
  };
  var alignAccountNav = function (animate) {
    document.querySelectorAll('.profile-hub-scroll-wrap').forEach(function (wrapper) {
      centerAccountNavActive(wrapper, animate);
    });
    updateAccountNavScrollHints();
  };
  var scrollAccountNav = function (button, direction) {
    var wrapper = button.closest('.profile-hub-scroll-wrap');
    var links = wrapper && wrapper.querySelector('.profile-hub-links');
    if (!links) return;
    links.scrollBy({ left: direction * accountNavStep(links), behavior: 'smooth' });
  };
  var initAccountNavScrollers = function () {
    document.querySelectorAll('.profile-hub-scroll-wrap').forEach(function (wrapper) {
      if (wrapper.dataset.scrollReady === '1') return;
      var links = wrapper.querySelector('.profile-hub-links');
      var left = wrapper.querySelector('.profile-hub-arrow-left');
      var right = wrapper.querySelector('.profile-hub-arrow-right');
      if (!links || !left || !right) return;
      wrapper.dataset.scrollReady = '1';
      left.addEventListener('click', function () { scrollAccountNav(left, -1); });
      right.addEventListener('click', function () { scrollAccountNav(right, 1); });
      links.addEventListener('scroll', updateAccountNavScrollHints, { passive: true });
      if (window.ResizeObserver) new ResizeObserver(updateAccountNavScrollHints).observe(links);
      if (accountNavInitialized) centerAccountNavActive(wrapper, true);
      updateAccountNavScrollHints();
    });
  };
  var accountNavInitialized = false;
  initAccountNavScrollers();
  var finishAccountNavInitial = function () {
    alignAccountNav(true);
    accountNavInitialized = true;
  };
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(finishAccountNavInitial);
  else requestAnimationFrame(finishAccountNavInitial);
  window.addEventListener('resize', function () { alignAccountNav(false); });
  document.body.addEventListener('htmx:afterSwap', initAccountNavScrollers);

  var themeBtn = document.getElementById('theme-toggle');
  var widthBtn = document.getElementById('width-toggle');
  var mobileThemeBtn = document.getElementById('mobile-theme-toggle');

  [themeBtn, mobileThemeBtn].filter(Boolean).forEach(function (button) {
    button.addEventListener('click', function () {
      var next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
      root.setAttribute('data-theme', next);
      try { localStorage.setItem('neo_theme_v3', next); } catch (e) {}
    });
  });

  if (widthBtn) {
    widthBtn.addEventListener('click', function () {
      var next = root.getAttribute('data-width') === 'wide' ? 'standard' : 'wide';
      root.setAttribute('data-width', next);
      try { localStorage.setItem('neo_width_v3', next); } catch (e) {}
    });
  }

  // Close dropdowns when clicking outside
  document.addEventListener('click', function (e) {
    document.querySelectorAll('.search-box').forEach(function (box) {
      var dd = box.querySelector('.search-dropdown');
      if (dd && !box.contains(e.target)) dd.innerHTML = '';
    });
    var filterWrap = document.querySelector('.filter-menu-wrap');
    var filterMenu = document.getElementById('filter-menu');
    if (filterWrap && filterMenu && !filterWrap.contains(e.target)) {
      filterMenu.hidden = true;
    }
  });

  var mobileMenuToggle = document.getElementById('mobile-menu-toggle');
  var mobileMenuDrawer = document.getElementById('mobile-menu-drawer');
  var mobileMenuBackdrop = document.getElementById('mobile-menu-backdrop');
  var mobileMenuClose = document.getElementById('mobile-menu-close');
  var mobileSearchToggle = document.getElementById('mobile-search-toggle');
  var mobileSearchPanel = document.getElementById('mobile-search-panel');
  var closeMobilePanels = function () {
    if (mobileMenuDrawer && mobileMenuToggle) {
      mobileMenuDrawer.hidden = true;
      mobileMenuToggle.setAttribute('aria-expanded', 'false');
      if (mobileMenuBackdrop) mobileMenuBackdrop.hidden = true;
      document.body.classList.remove('mobile-menu-open');
    }
    if (mobileSearchPanel && mobileSearchToggle) {
      mobileSearchPanel.hidden = true;
      mobileSearchToggle.setAttribute('aria-expanded', 'false');
    }
  };
  if (mobileMenuToggle && mobileMenuDrawer) {
    mobileMenuToggle.addEventListener('click', function () {
      var opening = mobileMenuDrawer.hidden;
      closeMobilePanels();
      mobileMenuDrawer.hidden = !opening;
      mobileMenuToggle.setAttribute('aria-expanded', String(opening));
      if (opening) {
        if (mobileMenuBackdrop) mobileMenuBackdrop.hidden = false;
        document.body.classList.add('mobile-menu-open');
        mobileMenuClose?.focus();
      }
    });
  }
  if (mobileMenuBackdrop) {
    mobileMenuBackdrop.addEventListener('click', function () {
      closeMobilePanels();
      mobileMenuToggle?.focus();
    });
  }
  if (mobileMenuClose) {
    mobileMenuClose.addEventListener('click', function () {
      closeMobilePanels();
      mobileMenuToggle?.focus();
    });
  }
  if (mobileSearchToggle && mobileSearchPanel) {
    mobileSearchToggle.addEventListener('click', function () {
      var opening = mobileSearchPanel.hidden;
      closeMobilePanels();
      mobileSearchPanel.hidden = !opening;
      mobileSearchToggle.setAttribute('aria-expanded', String(opening));
      if (opening) document.getElementById('mobile-global-search')?.focus();
    });
  }
  document.addEventListener('keydown', function (event) {
    if (event.key === 'Tab' && mobileMenuDrawer && !mobileMenuDrawer.hidden) {
      var menuFocusables = mobileMenuDrawer.querySelectorAll('a[href], button:not([disabled])');
      var firstMenuFocusable = menuFocusables[0];
      var lastMenuFocusable = menuFocusables[menuFocusables.length - 1];
      if (event.shiftKey && document.activeElement === firstMenuFocusable) {
        event.preventDefault();
        lastMenuFocusable?.focus();
      } else if (!event.shiftKey && document.activeElement === lastMenuFocusable) {
        event.preventDefault();
        firstMenuFocusable?.focus();
      }
    }
    if (event.key === 'Escape') {
      var focusSearchToggle = mobileSearchPanel && !mobileSearchPanel.hidden;
      var focusMenuToggle = mobileMenuDrawer && !mobileMenuDrawer.hidden;
      closeMobilePanels();
      if (focusSearchToggle) mobileSearchToggle?.focus();
      else if (focusMenuToggle) mobileMenuToggle?.focus();
    }
  });
  document.addEventListener('click', function (event) {
    var header = document.querySelector('.mobile-header');
    if (header && !header.contains(event.target)) closeMobilePanels();
  });
  window.addEventListener('resize', function () {
    if (window.innerWidth >= 641) closeMobilePanels();
  });

  function isCompactReactionPicker() {
    return window.matchMedia('(max-width: 640px), (hover: none)').matches;
  }

  function closeAllReactionPickers(exceptWrap) {
    document.querySelectorAll('.like-picker-wrap.is-open').forEach(function (openWrap) {
      if (exceptWrap && openWrap === exceptWrap) return;
      openWrap.classList.remove('is-open');
      openWrap.querySelector('.like-action-primary')?.setAttribute('aria-expanded', 'false');
      openWrap.querySelector('.reaction-picker-toggle')?.setAttribute('aria-expanded', 'false');
      var pop = openWrap.querySelector('.like-picker-popover');
      if (pop) {
        pop.style.left = '';
        pop.style.right = '';
        pop.style.transform = '';
      }
    });
  }

  function positionReactionPicker(wrap) {
    var pop = wrap && wrap.querySelector('.like-picker-popover');
    if (!pop) return;
    pop.style.left = '50%';
    pop.style.right = 'auto';
    pop.style.transform = 'translateX(-50%)';
    var rect = pop.getBoundingClientRect();
    var margin = 8;
    var vw = window.innerWidth;
    var shift = 0;
    if (rect.left < margin) {
      shift = margin - rect.left;
    } else if (rect.right > vw - margin) {
      shift = (vw - margin) - rect.right;
    }
    if (shift !== 0) {
      pop.style.transform = 'translateX(calc(-50% + ' + Math.round(shift) + 'px))';
    }
  }

  document.addEventListener('click', function (event) {
    var likeButton = event.target.closest('.like-action-primary');
    if (!likeButton || !isCompactReactionPicker()) return;
    var reactionWrap = likeButton.closest('.like-picker-wrap');
    if (!reactionWrap) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    var willOpen = !reactionWrap.classList.contains('is-open');
    closeAllReactionPickers(reactionWrap);
    if (willOpen) {
      reactionWrap.classList.add('is-open');
      likeButton.setAttribute('aria-expanded', 'true');
      reactionWrap.querySelector('.reaction-picker-toggle')?.setAttribute('aria-expanded', 'true');
      positionReactionPicker(reactionWrap);
    } else {
      closeAllReactionPickers();
    }
  }, true);

  document.addEventListener('click', function (event) {
    var reactionToggle = event.target.closest('.reaction-picker-toggle');
    var likeAction = event.target.closest('.like-action-primary');
    var selectedReaction = event.target.closest('.picker-emoji-btn');
    if (reactionToggle) {
      var reactionWrap = reactionToggle.closest('.like-picker-wrap');
      var willOpen = reactionWrap && !reactionWrap.classList.contains('is-open');
      closeAllReactionPickers();
      if (reactionWrap && willOpen) {
        reactionWrap.classList.add('is-open');
        reactionWrap.querySelector('.like-action-primary')?.setAttribute('aria-expanded', 'true');
        reactionToggle.setAttribute('aria-expanded', 'true');
        positionReactionPicker(reactionWrap);
      }
      return;
    }
    if (selectedReaction || (!likeAction && !event.target.closest('.like-picker-wrap'))) {
      closeAllReactionPickers();
    }
  });

  window.addEventListener('resize', function () {
    document.querySelectorAll('.like-picker-wrap.is-open').forEach(positionReactionPicker);
  });

  window.toggleFilterMenu = function () {
    var m = document.getElementById('filter-menu');
    if (m) m.hidden = !m.hidden;
  };

  window.markRowRead = function (btn) {
    var row = btn.closest('.thread-row');
    if (!row) return;
    row.classList.remove('is-unread');
    row.classList.add('is-read');
    btn.textContent = 'Read';
  };

  // Collapsible long quotes
  function initCollapsibleQuotes(scope) {
    (scope || document).querySelectorAll('.nf-quote-body').forEach(function (body) {
      if (body.dataset.expandBound) return;
      body.dataset.expandBound = '1';
      if (body.scrollHeight > 165) {
        body.classList.add('is-collapsed');
        var btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'nf-quote-expand';
        btn.textContent = document.body.dataset.quoteExpandLabel || 'Show more';
        btn.setAttribute('aria-expanded', 'false');
        btn.addEventListener('click', function () {
          body.classList.remove('is-collapsed');
          btn.remove();
        });
        body.parentElement.appendChild(btn);
      }
    });
  }
  initCollapsibleQuotes(document);
  document.body.addEventListener('htmx:afterSwap', function (e) {
    initCollapsibleQuotes(e.target);
  });

  // Desktop hover preview for thread titles
  var popover = document.getElementById('hover-preview-popover');
  var hoverTimer = null;
  var previewCache = {};

  if (popover && window.matchMedia('(pointer: fine)').matches) {
    document.addEventListener('mouseover', function (e) {
      var link = e.target.closest('[data-preview-id]');
      if (!link) return;
      clearTimeout(hoverTimer);
      var id = link.getAttribute('data-preview-id');
      hoverTimer = setTimeout(function () {
        var show = function (html) {
          popover.innerHTML = html;
          popover.hidden = false;
          var rect = link.getBoundingClientRect();
          var top = window.scrollY + rect.bottom + 8;
          var left = Math.min(window.scrollX + rect.left, window.innerWidth - 400);
          if (window.innerWidth < 1024) {
            var previewWidth = popover.getBoundingClientRect().width;
            var previewHeight = popover.getBoundingClientRect().height;
            left = Math.max(window.scrollX + 12, Math.min(window.scrollX + rect.left, window.scrollX + window.innerWidth - previewWidth - 12));
            if (rect.bottom + previewHeight + 8 > window.innerHeight - 12 && rect.top - previewHeight - 8 >= 12) {
              top = window.scrollY + rect.top - previewHeight - 8;
            } else {
              top = Math.min(top, window.scrollY + window.innerHeight - previewHeight - 12);
            }
          }
          popover.style.top = top + 'px';
          popover.style.left = Math.max(12, left) + 'px';
        };
        if (previewCache[id]) {
          show(previewCache[id]);
          return;
        }
        fetch(basePath + '/threads/' + id + '/preview')
          .then(function (r) { return r.ok ? r.text() : ''; })
          .then(function (html) {
            if (html) {
              previewCache[id] = html;
              show(html);
            }
          })
          .catch(function () {});
      }, 340);
    });

    document.addEventListener('mouseout', function (e) {
      if (e.target.closest('[data-preview-id]')) {
        clearTimeout(hoverTimer);
        popover.hidden = true;
      }
    });
  }

  // Quote post helper for thread Quick Reply
  window.selectedPostQuotes = new Map();
  var quoteForm = document.querySelector('.quick-reply-form');
  var quoteStorageKey = quoteForm ? ('neoForumMultiQuote:' + quoteForm.dataset.threadId + ':' + encodeURIComponent(quoteForm.dataset.quoteOwner)) : null;
  var loadStoredQuotes = function () {
    if (!quoteStorageKey) return;
    try {
      var stored = JSON.parse(localStorage.getItem(quoteStorageKey) || '[]');
      window.selectedPostQuotes = new Map(stored.map(function (entry) { return [entry.id, entry]; }));
    } catch (_) { window.selectedPostQuotes = new Map(); }
  };
  var getPostQuoteText = function (postId, fallback) {
    var post = document.getElementById('post-' + postId);
    var body = post && post.querySelector('.post-body');
    if (!body) return fallback || '';
    var copy = body.cloneNode(true);
    copy.querySelectorAll('.nf-quote-expand').forEach(function (button) { button.remove(); });
    var blockTags = /^(ADDRESS|ARTICLE|BLOCKQUOTE|DIV|H[1-6]|LI|OL|P|PRE|TABLE|TR|UL)$/;
    var extractText = function (node) {
      if (node.nodeType === Node.TEXT_NODE) return node.nodeValue;
      if (node.nodeType !== Node.ELEMENT_NODE) return '';
      if (node.tagName === 'BR') return '\n';
      if (node.tagName === 'IMG') return node.getAttribute('alt') || '';
      var text = Array.from(node.childNodes).map(extractText).join('');
      return blockTags.test(node.tagName) ? '\n' + text + '\n' : text;
    };
    var text = extractText(copy).replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
    return text || fallback || '';
  };
  var syncQuoteButtons = function () {
    document.querySelectorAll('.post-quote-button').forEach(function (btn) {
      var selected = window.selectedPostQuotes.has(btn.dataset.postId);
      btn.classList.toggle('is-quoted', selected);
      btn.setAttribute('aria-pressed', String(selected));
      btn.querySelector('.post-quote-label').textContent = selected ? document.body.dataset.quoteSelectedLabel : btn.dataset.quoteLabel;
      btn.querySelector('.plus-glyph').textContent = selected ? '✓' : '+';
    });
    window.updateQuoteQueueUI();
  };
  var persistSelectedQuotes = function () {
    if (!quoteStorageKey) return;
    try {
      if (window.selectedPostQuotes.size) localStorage.setItem(quoteStorageKey, JSON.stringify(Array.from(window.selectedPostQuotes.values())));
      else localStorage.removeItem(quoteStorageKey);
    } catch (_) {}
  };
  loadStoredQuotes();
  window.updateQuoteQueueUI = function () {
    var controls = document.getElementById('quote-queue-controls');
    var status = document.getElementById('quote-queue-status');
    if (!controls || !status) return;
    var count = window.selectedPostQuotes.size;
    controls.hidden = count === 0;
    status.textContent = status.dataset.countLabel.replace('{count}', count);
  };
  window.togglePostQuote = function (btn) {
    var postId = btn.getAttribute('data-post-id');
    var entry = {
      id: postId,
      author: btn.getAttribute('data-author') || 'Member',
      text: getPostQuoteText(postId, btn.getAttribute('data-quote'))
    };
    if (window.selectedPostQuotes.has(postId)) {
      window.selectedPostQuotes.delete(postId);
      btn.classList.remove('is-quoted');
      btn.setAttribute('aria-pressed', 'false');
      btn.querySelector('.post-quote-label').textContent = btn.dataset.quoteLabel;
      btn.querySelector('.plus-glyph').textContent = '+';
    } else {
      window.selectedPostQuotes.set(postId, entry);
      btn.classList.add('is-quoted');
      btn.setAttribute('aria-pressed', 'true');
      btn.querySelector('.post-quote-label').textContent = document.body.dataset.quoteSelectedLabel;
      btn.querySelector('.plus-glyph').textContent = '✓';
    }
    persistSelectedQuotes();
    window.updateQuoteQueueUI();
  };
  window.appendQuoteEntries = function (entries) {
    if (!document.getElementById('reply-editor') || !entries.length || !window.insertReplyQuoteEntries) return;
    var attribution = document.body.dataset.quoteAttribution || '{author} said:';
    window.insertReplyQuoteEntries(entries, attribution);
  };
  window.insertSelectedQuotes = function () {
    var entries = Array.from(window.selectedPostQuotes.values()).map(function (entry) {
      return Object.assign({}, entry, { text: getPostQuoteText(entry.id, entry.text) });
    });
    if (!entries.length) return;
    window.appendQuoteEntries(entries);
    window.clearSelectedPostQuotes();
  };
  window.clearSelectedPostQuotes = function () {
    window.selectedPostQuotes.clear();
    persistSelectedQuotes();
    document.querySelectorAll('.post-quote-button.is-quoted').forEach(function (quoteBtn) {
      quoteBtn.classList.remove('is-quoted');
      quoteBtn.setAttribute('aria-pressed', 'false');
      quoteBtn.querySelector('.post-quote-label').textContent = quoteBtn.dataset.quoteLabel;
      quoteBtn.querySelector('.plus-glyph').textContent = '+';
    });
    window.updateQuoteQueueUI();
  };
  syncQuoteButtons();
  window.addEventListener('storage', function (event) {
    if (!quoteStorageKey || event.key !== quoteStorageKey) return;
    loadStoredQuotes();
    syncQuoteButtons();
  });
  window.quotePost = function (btn) {
    var postId = btn.getAttribute('data-post-id');
    window.appendQuoteEntries([{
      id: postId,
      author: btn.getAttribute('data-author') || 'Member',
      text: getPostQuoteText(postId, btn.getAttribute('data-quote'))
    }]);
  };

  window.toggleBookmark = function (btn) {
    var active = btn.classList.toggle('is-bookmarked');
    btn.setAttribute('aria-pressed', active ? 'true' : 'false');
  };

  window.reportPost = function (btn) {
    var span = btn.querySelector('span');
    if (!span) return;
    span.textContent = document.body.dataset.reportedLabel;
    btn.disabled = true;
  };

  window.copyPostLink = function (hash, btn) {
    var url = hash && hash.charAt(0) === '/'
      ? (window.location.origin + hash)
      : (window.location.origin + window.location.pathname + (hash || ''));
    var notify = function () {
      if (!btn) return;
      btn.classList.add('is-copied');
      if (btn._copiedTimer) clearTimeout(btn._copiedTimer);
      btn._copiedTimer = setTimeout(function () {
        btn.classList.remove('is-copied');
        btn._copiedTimer = null;
      }, 1600);
    };
    var legacyCopy = function (text) {
      var area = document.createElement('textarea');
      area.value = text;
      area.setAttribute('readonly', '');
      area.style.position = 'fixed';
      area.style.top = '-1000px';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      var ok = false;
      try { ok = document.execCommand('copy'); } catch (_) { ok = false; }
      document.body.removeChild(area);
      if (ok) notify();
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(url).then(notify).catch(function () { legacyCopy(url); });
    } else {
      legacyCopy(url);
    }
  };

  window.sharePost = function (btn) {
    var hash = btn.getAttribute('data-post-url') || '';
    var url = hash && hash.charAt(0) === '/'
      ? (window.location.origin + hash)
      : (hash || window.location.href);
    var title = btn.getAttribute('data-share-title') || document.title;
    if (navigator.share) {
      navigator.share({ title: title, url: url }).catch(function (error) {
        if (error && error.name === 'AbortError') return;
        window.copyPostLink(hash, btn);
      });
      return;
    }
    window.copyPostLink(hash, btn);
  };

  document.addEventListener('htmx:afterSwap', function (event) {
    var target = event.target;
    if (target && target.hasAttribute && target.hasAttribute('data-notif-badge-source')) {
      document.querySelectorAll('[data-notif-badge-mirror]').forEach(function (mirror) {
        mirror.innerHTML = target.innerHTML;
      });
    }
  });

  window.copyPageLink = function (btn) {
    if (!navigator.clipboard) return;
    navigator.clipboard.writeText(window.location.href).then(function () {
      var span = btn.querySelector('span');
      var original = btn.dataset.tooltip || btn.getAttribute('aria-label') || btn.getAttribute('title') || '';
      var copiedLabel = btn.dataset.copiedLabel || 'Copied';
      if (btn._copiedTimer) clearTimeout(btn._copiedTimer);
      if (btn.dataset.tooltip !== undefined) btn.dataset.tooltip = copiedLabel;
      btn.setAttribute('aria-label', copiedLabel);
      btn.classList.add('is-copied');
      if (span) span.textContent = copiedLabel;
      btn._copiedTimer = setTimeout(function () {
        if (btn.dataset.tooltip !== undefined) btn.dataset.tooltip = original;
        btn.setAttribute('aria-label', original);
        btn.classList.remove('is-copied');
        if (span) span.textContent = original;
        btn._copiedTimer = null;
      }, 1600);
    }).catch(function () {});
  };

  // Auto-dismiss success banners and strip flash query params from URL
  (function () {
    var banners = document.querySelectorAll('.account-banner');
    if (!banners.length) return;
    try {
      var url = new URL(window.location.href);
      if (url.searchParams.has('notice') || url.searchParams.has('err')) {
        url.searchParams.delete('notice');
        url.searchParams.delete('err');
        window.history.replaceState(null, '', url.pathname + url.search + url.hash);
      }
    } catch (e) {}
    banners.forEach(function (banner) {
      var dismiss = function () {
        if (banner.dataset.dismissed) return;
        banner.dataset.dismissed = '1';
        banner.classList.add('is-hiding');
        setTimeout(function () { banner.remove(); }, 260);
      };
      var btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'account-banner-close';
      btn.setAttribute('aria-label', 'Close');
      btn.innerHTML = '&times;';
      btn.addEventListener('click', dismiss);
      banner.appendChild(btn);
      if (banner.classList.contains('is-ok')) {
        var timer = setTimeout(dismiss, 4500);
        banner.addEventListener('mouseenter', function () { clearTimeout(timer); });
        banner.addEventListener('mouseleave', function () { timer = setTimeout(dismiss, 2000); });
      }
    });
  })();
})();
