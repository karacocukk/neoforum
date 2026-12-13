(() => {
  // Thread actions & overflow formatting menu close behavior
  document.addEventListener('click', (event) => {
    document.querySelectorAll('.thread-menu[open], .reply-more-tools[open]').forEach((menu) => {
      if (!menu.contains(event.target)) menu.open = false;
    });
  });
  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    const openMenus = Array.from(document.querySelectorAll('.thread-menu[open], .reply-more-tools[open]'));
    openMenus.forEach((menu) => { menu.open = false; });
    if (openMenus.length) openMenus[openMenus.length - 1].querySelector('summary')?.focus();
  });

  // Native thread share helper
  window.shareThread = async function (button) {
    const data = { title: button.dataset.shareTitle, url: button.dataset.shareUrl };
    if (navigator.share) {
      try { await navigator.share(data); } catch (_) {}
    } else if (window.copyPageLink) {
      window.copyPageLink(button);
    }
  };

  // Emoji category horizontal scroll arrows
  (() => {
    const strip = document.getElementById('emoji-categories');
    const left = document.getElementById('emoji-cat-left');
    const right = document.getElementById('emoji-cat-right');
    if (!strip || !left || !right) return;
    const update = () => {
      const max = strip.scrollWidth - strip.clientWidth;
      left.hidden = max <= 2 || strip.scrollLeft <= 2;
      right.hidden = max <= 2 || strip.scrollLeft >= max - 2;
    };
    const step = () => Math.max(80, Math.round(strip.clientWidth * 0.6));
    left.addEventListener('click', () => strip.scrollBy({ left: -step(), behavior: 'smooth' }));
    right.addEventListener('click', () => strip.scrollBy({ left: step(), behavior: 'smooth' }));
    strip.addEventListener('scroll', update, { passive: true });
    window.addEventListener('resize', update);
    if (window.ResizeObserver) new ResizeObserver(update).observe(strip);
    update();
  })();

  // Rich editor shared by the reply box, the new-thread form and the edit form.
  const composer = document.querySelector('.reply-composer');
  if (!composer) return;
  const form = composer.closest('form') || composer;

  const cfg = composer.dataset;
  const editor = composer.querySelector('textarea[name="body"]') || composer.querySelector('textarea');
  const richEditor = document.getElementById('reply-editor');
  let savedRange = null;

  const serializeNode = (node) => {
    if (node.nodeType === Node.TEXT_NODE) return node.nodeValue;
    if (node.nodeType !== Node.ELEMENT_NODE) return '';
    if (node.classList.contains('reply-editor-quote')) return node.dataset.markdown;
    if (node.tagName === 'BR') return '';
    return Array.from(node.childNodes).map(serializeNode).join('');
  };
  const editorValue = () => Array.from(richEditor.childNodes).map(serializeNode).join('\n');
  const makeEditableLine = (text) => {
    const line = document.createElement('div');
    line.className = 'reply-editor-line';
    if (text) line.textContent = text;
    else line.append(document.createElement('br'));
    return line;
  };
  const setCaretInLine = (line, atEnd = false) => {
    const range = document.createRange();
    if (line.childNodes.length === 1 && line.firstChild.nodeName === 'BR') {
      range.setStart(line, 0);
      range.collapse(true);
    } else {
      range.selectNodeContents(line);
      range.collapse(!atEnd);
    }
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    savedRange = range.cloneRange();
  };
  const nodeIsQuote = (node) => {
    const element = node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
    return Boolean(element?.closest('.reply-editor-quote'));
  };
  const makeQuoteCard = (author, body, markdown) => {
    const quote = document.createElement('div');
    quote.className = 'reply-editor-quote';
    quote.contentEditable = 'false';
    quote.dataset.markdown = markdown;
    const quoteHeader = document.createElement('div');
    quoteHeader.className = 'reply-editor-quote-header';
    quoteHeader.textContent = author;
    const quoteBody = document.createElement('div');
    quoteBody.className = 'reply-editor-quote-body';
    quoteBody.textContent = body;
    quote.append(quoteHeader, quoteBody);
    return quote;
  };
  const autoGrowEditor = () => {
    const style = getComputedStyle(richEditor);
    const minimumHeight = parseFloat(style.minHeight) || 0;
    const lineHeight = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.55;
    const borders = parseFloat(style.borderTopWidth) + parseFloat(style.borderBottomWidth);
    richEditor.style.minHeight = '0px';
    richEditor.style.height = 'auto';
    const contentHeight = richEditor.scrollHeight;
    richEditor.style.minHeight = '';
    richEditor.style.height = `${Math.max(minimumHeight, contentHeight + (lineHeight * 2) + borders)}px`;
  };
  const renderEditorValue = (value) => {
    richEditor.replaceChildren();
    const lines = value.split('\n');
    for (let i = 0; i < lines.length;) {
      const header = lines[i].match(/^> \*\*(.+)\*\*$/);
      if (header) {
        const quoteLines = [lines[i++]];
        const bodyLines = [];
        while (i < lines.length && lines[i].startsWith('>')) {
          quoteLines.push(lines[i]);
          bodyLines.push(lines[i].replace(/^> ?/, ''));
          i += 1;
        }
        richEditor.append(makeQuoteCard(header[1], bodyLines.join('\n'), quoteLines.join('\n')));
      } else {
        richEditor.append(makeEditableLine(lines[i]));
        i += 1;
      }
    }
    editor.value = value;
    autoGrowEditor();
  };
  const syncEditorField = () => {
    editor.value = editorValue();
    autoGrowEditor();
  };
  const selectionInsideEditor = () => {
    const selection = window.getSelection();
    return selection && selection.rangeCount && !nodeIsQuote(selection.anchorNode) && !nodeIsQuote(selection.focusNode) &&
      (selection.anchorNode === richEditor || richEditor.contains(selection.anchorNode));
  };
  const rememberSelection = () => {
    if (!selectionInsideEditor()) {
      if (nodeIsQuote(window.getSelection()?.anchorNode)) savedRange = null;
      return;
    }
    savedRange = window.getSelection().getRangeAt(0).cloneRange();
  };
  const restoreSelection = () => {
    richEditor.focus();
    const selection = window.getSelection();
    selection.removeAllRanges();
    if (savedRange && !nodeIsQuote(savedRange.startContainer) && (savedRange.startContainer === richEditor || richEditor.contains(savedRange.startContainer))) selection.addRange(savedRange);
    else {
      const lines = richEditor.querySelectorAll('.reply-editor-line');
      if (lines.length) setCaretInLine(lines[lines.length - 1], true);
      else {
        const range = document.createRange();
        range.selectNodeContents(richEditor);
        range.collapse(false);
        selection.addRange(range);
        savedRange = range.cloneRange();
      }
    }
  };
  const selectedText = () => {
    const range = selectionInsideEditor() ? window.getSelection().getRangeAt(0) : savedRange;
    if (!range || (range.startContainer !== richEditor && !richEditor.contains(range.startContainer))) return '';
    const contents = range.cloneContents();
    if (contents.querySelector?.('.reply-editor-quote')) return '';
    return Array.from(contents.childNodes).map(serializeNode).join('\n');
  };
  const insertAtCursor = (text, selectStart = null, selectEnd = null) => {
    restoreSelection();
    const selection = window.getSelection();
    const range = selection.getRangeAt(0);
    if (range.cloneContents().querySelector?.('.reply-editor-quote')) return;
    const startElement = range.startContainer.nodeType === Node.ELEMENT_NODE ? range.startContainer : range.startContainer.parentElement;
    const emptyLine = startElement?.closest('.reply-editor-line');
    if (range.collapsed && emptyLine?.childNodes.length === 1 && emptyLine.firstChild.nodeName === 'BR') {
      emptyLine.replaceChildren();
      range.setStart(emptyLine, 0);
      range.collapse(true);
    }
    range.deleteContents();
    const textNode = document.createTextNode(text);
    range.insertNode(textNode);
    const cursor = document.createRange();
    const wantsSelection =
      typeof selectStart === 'number' && typeof selectEnd === 'number' && selectEnd > selectStart;
    if (wantsSelection) {
      cursor.setStart(textNode, Math.max(0, Math.min(selectStart, text.length)));
      cursor.setEnd(textNode, Math.max(0, Math.min(selectEnd, text.length)));
    } else {
      cursor.setStart(textNode, text.length);
      cursor.collapse(true);
    }
    selection.removeAllRanges();
    selection.addRange(cursor);
    savedRange = cursor.cloneRange();
    syncEditorField();
    richEditor.dispatchEvent(new Event('input', { bubbles: true }));
  };
  const insertLineBreak = () => {
    const selection = window.getSelection();
    const range = selection?.rangeCount ? selection.getRangeAt(0) : null;
    const container = range?.startContainer;
    const element = container?.nodeType === Node.ELEMENT_NODE ? container : container?.parentElement;
    const line = element?.closest('.reply-editor-line');
    if (!range || !line || !richEditor.contains(line) || (range.endContainer !== line && !line.contains(range.endContainer))) {
      insertAtCursor('\n');
      return;
    }
    const offsetInLine = (node, offset) => {
      const prefix = document.createRange();
      prefix.selectNodeContents(line);
      prefix.setEnd(node, offset);
      return prefix.toString().length;
    };
    const start = offsetInLine(range.startContainer, range.startOffset);
    const end = offsetInLine(range.endContainer, range.endOffset);
    const value = serializeNode(line);
    const nextValue = value.slice(end);
    const currentValue = value.slice(0, start);
    const currentLine = makeEditableLine(currentValue);
    line.replaceWith(currentLine);
    const nextLine = makeEditableLine(nextValue);
    currentLine.after(nextLine);
    setCaretInLine(nextLine);
    syncEditorField();
    richEditor.dispatchEvent(new Event('input', { bubbles: true }));
  };

  const draftStatus = document.getElementById('draft-status');
  const draftUrl = cfg.draftUrl || '';
  const attachmentsUrl = cfg.attachmentsUrl || '';
  const previewUrl = cfg.previewUrl || '';
  const csrfValue = form.querySelector('[name=csrf_token]')?.value || '';
  let replySubmitted = false;
  let draftTimer;

  window.insertReplyQuoteEntries = (entries, attribution) => {
    const quotes = entries.map((entry) => {
      const label = attribution.replace('{author}', entry.author);
      const body = entry.text.trim().replace(/\n/g, '\n> ');
      return `> **${label}**\n> ${body}`;
    }).join('\n\n');
    const current = editorValue().trimEnd();
    renderEditorValue(current ? `${current}\n\n${quotes}\n\n` : `${quotes}\n\n`);
    const lines = richEditor.querySelectorAll('.reply-editor-line');
    if (lines.length) setCaretInLine(lines[lines.length - 1], true);
    richEditor.focus();
    richEditor.dispatchEvent(new Event('input', { bubbles: true }));
    richEditor.scrollIntoView({ behavior: 'smooth', block: 'center' });
  };

  form.addEventListener('submit', (event) => {
    syncEditorField();
    if (!editor.value.trim()) {
      event.preventDefault();
      event.stopImmediatePropagation();
      richEditor.focus();
    }
  });
  richEditor.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      insertLineBreak();
    }
  });
  richEditor.addEventListener('pointerdown', (event) => {
    const quote = event.target.closest('.reply-editor-quote');
    if (!quote) return;
    event.preventDefault();
    richEditor.focus();
    const isEmptyLine = (candidate) => candidate?.classList.contains('reply-editor-line') && serializeNode(candidate) === '';
    let line = quote.nextElementSibling?.classList.contains('reply-editor-line') ? quote.nextElementSibling : null;
    if (!isEmptyLine(line)) {
      const separator = makeEditableLine('');
      const target = makeEditableLine('');
      if (line) line.before(separator);
      else quote.after(separator);
      separator.after(target);
      line = target;
    } else {
      const following = line.nextElementSibling?.classList.contains('reply-editor-line') ? line.nextElementSibling : null;
      if (isEmptyLine(following)) {
        line = following;
      } else {
        const target = makeEditableLine('');
        line.after(target);
        line = target;
      }
    }
    setCaretInLine(line);
  });
  richEditor.addEventListener('beforeinput', (event) => {
    if (event.inputType === 'insertParagraph' || event.inputType === 'insertLineBreak') {
      event.preventDefault();
      insertLineBreak();
    }
  });
  richEditor.addEventListener('paste', (event) => {
    event.preventDefault();
    insertAtCursor(event.clipboardData.getData('text/plain'));
  });
  document.addEventListener('selectionchange', rememberSelection);
  window.addEventListener('resize', autoGrowEditor);
  richEditor.addEventListener('keyup', rememberSelection);
  richEditor.addEventListener('mouseup', rememberSelection);
  form.querySelectorAll('[data-format-wrap], [data-format-line], [data-format-code-block], [data-format-insert], #reply-emoji-toggle, #reply-preview-toggle, .reply-tool-more').forEach((control) => {
    control.addEventListener('mousedown', (event) => event.preventDefault());
  });

  richEditor.addEventListener('input', () => {
    syncEditorField();
    if (editor.value.trim()) replySubmitted = false;
    if (!draftUrl || !draftStatus) return;
    clearTimeout(draftTimer);
    draftStatus.textContent = cfg.draftSaving || '';
    draftTimer = setTimeout(async () => {
      const payload = new URLSearchParams({ body: editor.value, csrf_token: csrfValue });
      const response = await fetch(draftUrl, { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: payload });
      draftStatus.textContent = response.ok ? (cfg.draftSaved || '') : (cfg.draftSaveFailed || '');
    }, 700);
  });
  if (editor.value.trim()) renderEditorValue(editor.value);
  if (draftUrl) {
    fetch(draftUrl).then((r) => r.ok ? r.json() : null).then((draft) => {
      if (draft && draft.body && !editor.value && !replySubmitted) {
        renderEditorValue(draft.body);
      }
    }).catch(() => {});
  }

  const attachmentInput = document.getElementById('reply-image-input');
  const attachmentStatus = document.getElementById('attachment-status');
  const attachmentMaxBytes = Math.max(64, Number(cfg.attachmentMaxKb) || 2048) * 1024;
  let attachmentStatusTimer;
  const clearAttachmentStatus = () => {
    attachmentStatus.textContent = '';
    attachmentStatus.dataset.state = '';
  };
  const setAttachmentStatus = (message, state = '') => {
    clearTimeout(attachmentStatusTimer);
    attachmentStatus.textContent = message;
    attachmentStatus.dataset.state = state;
    if (message && (state === 'success' || state === 'error')) {
      // Success fades quickly; errors linger a little longer so they stay readable.
      attachmentStatusTimer = setTimeout(clearAttachmentStatus, state === 'success' ? 3000 : 6000);
    }
  };

  const emojiPicker = document.getElementById('reply-emoji-picker');
  const emojiToggle = document.getElementById('reply-emoji-toggle');
  const emojiSearch = document.getElementById('reply-emoji-search');
  const emojiGrid = document.getElementById('reply-emoji-grid');
  const emojiEmpty = document.getElementById('reply-emoji-empty');

  const clearResponsivePopover = (popover) => {
    popover.classList.remove('is-viewport-positioned');
    popover.style.removeProperty('left');
    popover.style.removeProperty('top');
  };
  const positionResponsivePopover = (popover, anchor) => {
    if (!popover || !anchor || popover.hidden) return;
    if (window.innerWidth >= 1024) {
      clearResponsivePopover(popover);
      return;
    }
    popover.classList.add('is-viewport-positioned');
    const anchorRect = anchor.getBoundingClientRect();
    const maxWidth = Math.max(0, window.innerWidth - 24);
    const popupWidth = Math.min(popover.getBoundingClientRect().width, maxWidth);
    const popupHeight = Math.min(popover.scrollHeight, Math.max(0, window.innerHeight - 24));
    const left = Math.max(12, Math.min(anchorRect.left, window.innerWidth - popupWidth - 12));
    let top = anchorRect.bottom + 8;
    if (top + popupHeight > window.innerHeight - 12 && anchorRect.top - popupHeight - 8 >= 12) {
      top = anchorRect.top - popupHeight - 8;
    } else {
      top = Math.min(top, window.innerHeight - popupHeight - 12);
    }
    popover.style.left = `${left}px`;
    popover.style.top = `${Math.max(12, top)}px`;
  };
  const repositionOpenPopovers = () => {
    if (!emojiPicker.hidden) positionResponsivePopover(emojiPicker, emojiToggle);
    document.querySelectorAll('.reply-more-tools[open]').forEach((details) => {
      positionResponsivePopover(details.querySelector('.reply-more-tools-panel'), details.querySelector('summary'));
    });
  };
  document.querySelectorAll('.reply-more-tools').forEach((details) => {
    details.addEventListener('toggle', () => {
      const panel = details.querySelector('.reply-more-tools-panel');
      if (details.open) positionResponsivePopover(panel, details.querySelector('summary'));
      else if (panel) clearResponsivePopover(panel);
    });
  });
  window.addEventListener('resize', repositionOpenPopovers);
  window.addEventListener('scroll', repositionOpenPopovers, { capture: true, passive: true });

  const emojiData = [
    ['😀','grinning face','faces','happy smile sırıtma gülümseme'],['😃','big smile','faces','happy gülümseme'],['😄','smiling eyes','faces','happy gülümseme'],['😁','beaming','faces','happy sırıtma'],['😆','laughing','faces','laugh gülme'],['😅','sweat smile','faces','nervous terli gülümseme'],['😂','tears of joy','faces','laugh funny gülme kahkaha'],['🤣','rofl','faces','laugh funny yerde gülme'],['🙂','slight smile','faces','smile gülümseme'],['🙃','upside down','faces','silly ters'],['😉','wink','faces','göz kırpma'],['😊','blush','faces','smile utangaç'],['😇','halo','faces','angel melek'],['🥰','hearts','faces','love aşk sevgi'],['😍','heart eyes','faces','love aşk'],['🤩','star struck','faces','wow yıldız'],['😘','kiss','faces','love öpücük'],['😋','savoring','faces','yum lezzet'],['😎','sunglasses','faces','cool güneş gözlüğü'],['🤔','thinking','faces','think düşünme'],['🤨','raised eyebrow','faces','skeptical kaş'],['😐','neutral','faces','meh düz'],['🙄','rolling eyes','faces','eyes göz devirmek'],['😏','smirk','faces','smug sırıtma'],['😴','sleeping','faces','sleep uyku'],['😮','open mouth','faces','surprised şaşkın'],['😲','astonished','faces','wow şaşkın'],['🥺','pleading','faces','please yalvaran'],['😢','crying','faces','sad üzgün ağlama'],['😭','loud crying','faces','sad ağlama'],['😤','triumph','faces','angry kızgın'],['😡','angry','faces','mad kızgın'],['🤯','mind blown','faces','shocked şok'],['🥳','partying','faces','party kutlama'],['🫠','melting','faces','hot erime'],
    ['👋','waving hand','people','hello bye el sallama'],['👏','clapping hands','people','clap alkış'],['🙌','raising hands','people','celebrate kutlama'],['🫶','heart hands','people','love kalp'],['🙏','folded hands','people','thanks pray teşekkür dua'],['💪','flexed biceps','people','strong güç'],['🤝','handshake','people','deal anlaşma'],['👍','thumbs up','people','yes good evet beğen'],['👎','thumbs down','people','no kötü hayır'],['✌️','victory hand','people','peace zafer'],['🤞','crossed fingers','people','luck şans'],['🤟','love you gesture','people','love sevgi'],['🤘','sign of horns','people','rock'],['👀','eyes','people','look bakış'],['🧠','brain','people','think beyin'],['🦾','mechanical arm','people','robot kol'],['🧑‍💻','technologist','people','developer yazılımcı'],['🧑‍🔧','mechanic','people','repair tamir'],['🧑‍🚀','astronaut','people','space uzay'],['💃','dancer','people','dance dans'],
    ['🐶','dog face','animals','dog köpek'],['🐱','cat face','animals','cat kedi'],['🐭','mouse face','animals','mouse fare'],['🐹','hamster','animals','pet'],['🐰','rabbit','animals','bunny tavşan'],['🦊','fox','animals','tilki'],['🐻','bear','animals','ayı'],['🐼','panda','animals','panda'],['🐨','koala','animals','koala'],['🐸','frog','animals','kurbağa'],['🦋','butterfly','animals','kelebek'],['🐢','turtle','animals','kaplumbağa'],['🐬','dolphin','animals','yunus'],['🦉','owl','animals','baykuş'],['🐝','bee','animals','arı'],['🦄','unicorn','animals','tek boynuz'],['🌱','seedling','animals','plant filiz'],['🌷','tulip','animals','flower çiçek'],['🌞','sun face','animals','sun güneş'],['🌈','rainbow','animals','gökkuşağı'],['🔥','fire','animals','ateş'],['🌊','wave','animals','deniz dalga'],
    ['🍎','red apple','food','elma fruit meyve'],['🍓','strawberry','food','çilek'],['🍉','watermelon','food','karpuz'],['🍋','lemon','food','limon'],['🥑','avocado','food','avokado'],['🍕','pizza','food','pizza'],['🍔','burger','food','hamburger'],['🍟','fries','food','patates'],['🌮','taco','food','taco'],['🍣','sushi','food','suşi'],['🍰','cake','food','pasta'],['🍩','doughnut','food','donut'],['☕','coffee','food','kahve'],['🧋','bubble tea','food','çay tea'],['🍺','beer','food','bira'],['🥤','drink','food','içecek'],
    ['⚽','soccer ball','activities','football futbol'],['🏀','basketball','activities','basketbol'],['🏆','trophy','activities','award kupa'],['🎯','bullseye','activities','target hedef'],['🎮','video game','activities','gaming oyun'],['🎸','guitar','activities','music gitar müzik'],['🎧','headphones','activities','music kulaklık'],['🎤','microphone','activities','mic mikrofon'],['🎨','artist palette','activities','art sanat'],['🎉','party popper','activities','celebrate kutlama'],['🎊','confetti ball','activities','party konfeti'],['🎬','clapper board','activities','film movie'],['🎹','musical keyboard','activities','piano müzik'],['🎲','game die','activities','dice zar'],
    ['🚀','rocket','travel','space uzay'],['🚗','car','travel','auto araba'],['🚲','bicycle','travel','bike bisiklet'],['✈️','airplane','travel','uçak travel'],['🚂','locomotive','travel','train tren'],['🚇','metro','travel','subway'],['⛵','sailboat','travel','boat yelken'],['🏠','house','travel','home ev'],['🏕️','camping','travel','kamp'],['🗺️','world map','travel','map harita'],['🌍','globe europe africa','travel','earth dünya'],['🏖️','beach','travel','sahil'],
    ['💻','laptop','objects','computer mac bilgisayar'],['🖥️','desktop computer','objects','monitor ekran'],['📱','mobile phone','objects','phone telefon'],['⌚','watch','objects','saat'],['📷','camera','objects','fotoğraf'],['🔋','battery','objects','pil'],['💡','light bulb','objects','idea fikir'],['🔦','flashlight','objects','fener'],['📚','books','objects','kitap'],['📌','pushpin','objects','pin iğne'],['✏️','pencil','objects','kalem'],['🔒','locked','objects','lock kilit'],['🔑','key','objects','anahtar'],['🧰','toolbox','objects','alet'],
    ['❤️','red heart','symbols','love kalp aşk'],['🧡','orange heart','symbols','kalp'],['💛','yellow heart','symbols','kalp'],['💚','green heart','symbols','kalp'],['💙','blue heart','symbols','kalp'],['💜','purple heart','symbols','kalp'],['🖤','black heart','symbols','kalp'],['🤍','white heart','symbols','kalp'],['💔','broken heart','symbols','heart kırık kalp'],['✨','sparkles','symbols','shine parıltı'],['⭐','star','symbols','yıldız'],['💯','hundred points','symbols','100 perfect'],['✅','check mark','symbols','done tamam'],['❌','cross mark','symbols','no hayır'],['⚠️','warning','symbols','uyarı dikkat'],['❓','question mark','symbols','soru'],['💬','speech balloon','symbols','chat mesaj'],['♻️','recycling symbol','symbols','recycle geri dönüşüm'],['🔔','bell','symbols','notification bildirim'],['🔗','link','symbols','bağlantı']
  ];
  let activeEmojiCategory = 'all';
  const renderEmojis = () => {
    const query = emojiSearch.value.trim().toLocaleLowerCase();
    const matches = emojiData.filter(([emoji, name, category, keywords]) => {
      const categoryMatches = activeEmojiCategory === 'all' || category === activeEmojiCategory;
      const searchMatches = !query || `${emoji} ${name} ${keywords}`.toLocaleLowerCase().includes(query);
      return categoryMatches && searchMatches;
    });
    emojiGrid.replaceChildren();
    matches.forEach(([emoji, name]) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'emoji-picker-item';
      button.textContent = emoji;
      button.title = name;
      button.setAttribute('aria-label', name);
      button.addEventListener('click', () => {
        insertAtCursor(emoji);
        closeEmojiPicker();
      });
      emojiGrid.append(button);
    });
    emojiEmpty.hidden = matches.length > 0;
  };
  const closeEmojiPicker = () => {
    emojiPicker.hidden = true;
    clearResponsivePopover(emojiPicker);
    emojiToggle.setAttribute('aria-expanded', 'false');
  };
  emojiToggle.addEventListener('click', () => {
    const open = emojiPicker.hidden;
    emojiPicker.hidden = !open;
    emojiToggle.setAttribute('aria-expanded', String(open));
    if (open) {
      renderEmojis();
      requestAnimationFrame(() => positionResponsivePopover(emojiPicker, emojiToggle));
      emojiSearch.focus();
    } else clearResponsivePopover(emojiPicker);
  });
  document.getElementById('reply-emoji-close').addEventListener('click', closeEmojiPicker);
  emojiSearch.addEventListener('input', renderEmojis);
  document.querySelectorAll('[data-emoji-category]').forEach((button) => button.addEventListener('click', (event) => {
    activeEmojiCategory = button.dataset.emojiCategory;
    document.querySelectorAll('[data-emoji-category]').forEach((tab) => tab.setAttribute('aria-pressed', String(tab === button)));
    renderEmojis();
    if (event.detail > 0) button.blur();
  }));
  document.addEventListener('click', (event) => {
    if (!emojiPicker.hidden && !emojiPicker.contains(event.target) && !emojiToggle.contains(event.target)) closeEmojiPicker();
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !emojiPicker.hidden) {
      closeEmojiPicker();
      emojiToggle.focus();
    }
  });

  const uploadImages = async (files) => {
    const images = Array.from(files).filter((file) => ['image/png', 'image/jpeg', 'image/webp'].includes(file.type));
    let hasErrors = images.length !== files.length;
    if (!images.length) {
      if (files.length) setAttachmentStatus(cfg.attachmentUnsupported || '', 'error');
      return;
    }
    if (hasErrors) setAttachmentStatus(cfg.attachmentUnsupported || '', 'error');
    attachmentInput.disabled = true;
    const successful = [];
    for (const file of images) {
      if (file.size > attachmentMaxBytes) {
        hasErrors = true;
        setAttachmentStatus(cfg.attachmentTooLarge || '', 'error');
        continue;
      }
      setAttachmentStatus(cfg.attachmentUploading || '', 'uploading');
      try {
        const dataUrl = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result);
          reader.onerror = reject;
          reader.readAsDataURL(file);
        });
        await new Promise((resolve, reject) => {
          const image = new Image();
          image.onload = resolve;
          image.onerror = () => reject(new Error('invalid image'));
          image.src = dataUrl;
        });
        const threadScope = (cfg.threadId || '').trim();
        const categorySelect = form.querySelector('select[name="category_id"]');
        const categoryScope = threadScope ? '' : (categorySelect?.value || '');
        if (!threadScope && !categoryScope) {
          hasErrors = true;
          setAttachmentStatus(cfg.attachmentUploadFailed || '', 'error');
          continue;
        }
        const uploadScope = threadScope
          ? { thread_id: threadScope }
          : { category_id: categoryScope };
        const payload = new URLSearchParams(Object.assign({ data_url: dataUrl, csrf_token: csrfValue }, uploadScope));
        const response = await fetch(attachmentsUrl, {
          method: 'POST',
          headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
          body: payload
        });
        if (!response.ok) throw new Error('upload failed');
        const result = await response.json();
        const alt = file.name.replace(/[\r\n\[\]\\]/g, '').slice(0, 100);
        insertAtCursor(`\n![${alt}](${result.url})\n`);
        successful.push(file.name);
      } catch (_) {
        hasErrors = true;
        setAttachmentStatus(cfg.attachmentUploadFailed || '', 'error');
      }
    }
    if (successful.length) {
      const message = successful.length === 1
        ? (cfg.attachmentUploaded || '')
        : (cfg.attachmentsUploaded || '').replace('{count}', successful.length);
      setAttachmentStatus(hasErrors ? (cfg.attachmentUploadFailed || '') : message, hasErrors ? 'error' : 'success');
    }
    attachmentInput.disabled = false;
    attachmentInput.value = '';
  };
  attachmentInput.addEventListener('change', () => uploadImages(attachmentInput.files));
  form.addEventListener('dragover', (event) => {
    if (Array.from(event.dataTransfer.types).includes('Files')) {
      event.preventDefault();
      form.classList.add('is-dragging-files');
    }
  });
  form.addEventListener('dragleave', (event) => {
    if (!form.contains(event.relatedTarget)) form.classList.remove('is-dragging-files');
  });
  form.addEventListener('drop', (event) => {
    const files = Array.from(event.dataTransfer.files);
    if (!files.length) return;
    event.preventDefault();
    form.classList.remove('is-dragging-files');
    uploadImages(files);
  });

  form.querySelectorAll('[data-format-wrap]').forEach((button) => button.addEventListener('click', () => {
    const selected = selectedText();
    const prefix = button.dataset.formatWrap;
    const suffix = button.dataset.formatSuffix ?? prefix;
    const placeholder = selected || button.dataset.formatPlaceholder || 'text';
    insertAtCursor(prefix + placeholder + suffix, prefix.length, prefix.length + placeholder.length);
    const menu = button.closest('.reply-more-tools');
    if (menu) menu.open = false;
  }));
  form.querySelectorAll('[data-format-line]').forEach((button) => button.addEventListener('click', () => {
    const selected = selectedText() || button.dataset.formatPlaceholder || 'text';
    const formatted = selected.split('\n').map((line) => button.dataset.formatLine + line).join('\n');
    insertAtCursor(formatted, button.dataset.formatLine.length, formatted.length);
    const menu = button.closest('.reply-more-tools');
    if (menu) menu.open = false;
  }));
  form.querySelectorAll('[data-format-code-block]').forEach((button) => button.addEventListener('click', () => {
    const selected = selectedText() || cfg.placeholderText || 'text';
    const block = `\n\`\`\`\n${selected}\n\`\`\`\n`;
    insertAtCursor(block, 5, 5 + selected.length);
    button.closest('.reply-more-tools').open = false;
  }));
  form.querySelectorAll('[data-format-insert="table"]').forEach((button) => button.addEventListener('click', () => {
    const col = cfg.tableColumn || 'Column';
    const cell = cfg.tableCell || 'Cell';
    insertAtCursor(`\n| ${col} 1 | ${col} 2 |\n| --- | --- |\n| ${cell} | ${cell} |\n`);
    button.closest('.reply-more-tools').open = false;
  }));

  const toggle = document.getElementById('reply-preview-toggle');
  const preview = document.getElementById('reply-preview');
  const fetchPreview = async () => {
    if (!previewUrl) return;
    const params = new URLSearchParams();
    params.set('body', editor.value);
    params.set('csrf_token', csrfValue);
    const response = await fetch(previewUrl, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded;charset=UTF-8' },
      body: params.toString(),
    });
    if (response.ok) preview.innerHTML = await response.text();
  };
  toggle.addEventListener('click', async () => {
    const show = preview.hidden;
    preview.hidden = !show;
    toggle.setAttribute('aria-expanded', String(show));
    if (show && editor.value.trim()) {
      await fetchPreview();
    }
  });
  let previewTimer;
  form.addEventListener('input', () => {
    if (!preview.hidden) {
      clearTimeout(previewTimer);
      previewTimer = setTimeout(fetchPreview, 180);
    }
  });

  form.addEventListener('htmx:afterRequest', (event) => {
    if (!event.detail.successful) return;
    replySubmitted = true;
    clearTimeout(draftTimer);
    renderEditorValue('');
    savedRange = null;
    richEditor.dispatchEvent(new Event('input', { bubbles: true }));
    if (window.clearSelectedPostQuotes) window.clearSelectedPostQuotes();
    requestAnimationFrame(() => {
      const last = document.querySelector('#posts-list article:last-child');
      if (last) {
        last.scrollIntoView({ behavior: 'smooth', block: 'center' });
        last.classList.add('reply-arrived');
        setTimeout(() => last.classList.remove('reply-arrived'), 1800);
      }
    });
  });
})();
