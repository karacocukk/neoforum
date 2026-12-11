(function () {
  var picker = document.querySelector('[data-forum-picker]');
  if (!picker) return;

  var nativeSelect = picker.querySelector('select[name="category_id"]');
  var trigger = picker.querySelector('.forum-picker-trigger');
  var valueEl = picker.querySelector('[data-forum-picker-value]');
  var panel = picker.querySelector('[data-forum-picker-panel]');
  var backdrop = picker.querySelector('[data-forum-picker-backdrop]');
  var tree = picker.querySelector('[data-forum-picker-tree]');
  var searchInput = picker.querySelector('[data-forum-picker-search]');
  var emptyEl = picker.querySelector('[data-forum-picker-empty]');
  var closeButton = picker.querySelector('[data-forum-picker-close]');
  if (!nativeSelect || !trigger || !valueEl || !panel || !tree) return;
  if (window.matchMedia && window.matchMedia('(max-width: 640px)').matches) return;

  var nodes = Array.prototype.slice.call(tree.querySelectorAll('[data-node-id]'));
  var nodeMap = {};
  var childrenMap = {};
  var expanded = new Set();
  var searchTerm = '';
  var placeholder = valueEl.textContent;

  nodes.forEach(function (node) {
    var id = node.getAttribute('data-node-id');
    var parent = node.getAttribute('data-parent-id') || '0';
    nodeMap[id] = node;
    if (!childrenMap[parent]) childrenMap[parent] = [];
    childrenMap[parent].push(id);
  });

  function nodeId(node) {
    return node.getAttribute('data-node-id');
  }

  function parentId(node) {
    return node.getAttribute('data-parent-id') || '0';
  }

  function hasChildren(node) {
    return node.getAttribute('data-has-children') === '1';
  }

  function isSelectable(node) {
    return node.getAttribute('data-selectable') === '1';
  }

  function nodeName(node) {
    return node.getAttribute('data-name') || '';
  }

  function pathFor(id) {
    var parts = [];
    var current = nodeMap[id];
    while (current) {
      parts.unshift(nodeName(current));
      var parent = parentId(current);
      if (parent === '0') break;
      current = nodeMap[parent];
    }
    return parts.join(' › ');
  }

  function expandAncestors(id) {
    var current = nodeMap[id];
    while (current) {
      var parent = parentId(current);
      if (parent === '0') break;
      expanded.add(parent);
      current = nodeMap[parent];
    }
  }

  function updateSelected() {
    var selected = String(nativeSelect.value);
    var selectedNode = nodeMap[selected];
    nodes.forEach(function (node) {
      var isSelected = nodeId(node) === selected;
      node.classList.toggle('is-selected', isSelected);
      node.setAttribute('aria-selected', isSelected ? 'true' : 'false');
    });
    valueEl.textContent = selectedNode ? pathFor(selected) : placeholder;
  }

  function expandSelectedBranch() {
    var selectedNode = nodeMap[String(nativeSelect.value)];
    if (!selectedNode) return;
    expandAncestors(nodeId(selectedNode));
    if (hasChildren(selectedNode)) expanded.add(nodeId(selectedNode));
  }

  function closeSiblings(node) {
    var id = nodeId(node);
    (childrenMap[parentId(node)] || []).forEach(function (siblingId) {
      if (siblingId !== id) expanded.delete(siblingId);
    });
  }

  function toggleNode(node) {
    if (!hasChildren(node)) return;
    var id = nodeId(node);
    if (expanded.has(id)) {
      expanded.delete(id);
    } else {
      closeSiblings(node);
      expanded.add(id);
    }
    render();
  }

  function render() {
    var selected = String(nativeSelect.value);
    var visible = {};
    var matches = {};
    var term = searchTerm.toLocaleLowerCase();

    if (term) {
      nodes.forEach(function (node) {
        if (nodeName(node).toLocaleLowerCase().indexOf(term) !== -1) {
          matches[nodeId(node)] = true;
        }
      });
      function markPath(id) {
        var current = id;
        while (current && current !== '0' && nodeMap[current]) {
          visible[current] = true;
          current = parentId(nodeMap[current]);
        }
      }
      function markChildren(id) {
        (childrenMap[id] || []).forEach(function (childId) {
          visible[childId] = true;
          markChildren(childId);
        });
      }
      Object.keys(matches).forEach(function (id) {
        markPath(id);
        markChildren(id);
      });
    } else {
      nodes.forEach(function (node) {
        var parent = parentId(node);
        if (parent === '0' || (expanded.has(parent) && visible[parent])) {
          visible[nodeId(node)] = true;
        }
      });
    }

    var visibleCount = 0;
    nodes.forEach(function (node) {
      var id = nodeId(node);
      var isVisible = !!visible[id];
      if (isVisible) visibleCount += 1;
      node.hidden = !isVisible;
      var open = expanded.has(id);
      if (term && hasChildren(node)) {
        open = (childrenMap[id] || []).some(function (childId) { return !!visible[childId]; });
      }
      node.classList.toggle('is-open', open);
      var caret = node.querySelector('[data-forum-picker-toggle]');
      if (caret) caret.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
    if (emptyEl) emptyEl.hidden = visibleCount !== 0;
  }

  function openPicker() {
    updateSelected();
    render();
    picker.classList.add('is-open');
    trigger.setAttribute('aria-expanded', 'true');
    panel.hidden = false;
    if (backdrop) backdrop.hidden = false;
    document.body.classList.add('forum-picker-open');
    window.setTimeout(function () {
      if (searchInput && window.matchMedia && window.matchMedia('(max-width: 640px)').matches) {
        searchInput.focus();
      } else {
        var selectedRow = nodeMap[String(nativeSelect.value)];
        var focusTarget = selectedRow && selectedRow.querySelector('[data-forum-picker-choose-node]');
        if (focusTarget) focusTarget.focus();
        else if (searchInput) searchInput.focus();
      }
    }, 30);
  }

  function closePicker() {
    picker.classList.remove('is-open');
    trigger.setAttribute('aria-expanded', 'false');
    panel.hidden = true;
    if (backdrop) backdrop.hidden = true;
    document.body.classList.remove('forum-picker-open');
    if (searchInput) {
      searchInput.value = '';
      searchTerm = '';
    }
    trigger.focus();
  }

  trigger.addEventListener('click', function (ev) {
    ev.preventDefault();
    ev.stopPropagation();
    if (panel.hidden) openPicker();
    else closePicker();
  });

  tree.addEventListener('click', function (ev) {
    var node = ev.target.closest('[data-node-id]');
    if (!node) return;
    if (ev.target.closest('[data-forum-picker-toggle]')) {
      toggleNode(node);
      return;
    }
    if (!ev.target.closest('[data-forum-picker-choose-node]')) return;
    if (isSelectable(node)) {
      nativeSelect.value = nodeId(node);
      nativeSelect.dispatchEvent(new Event('change', { bubbles: true }));
      updateSelected();
    }
    if (hasChildren(node)) {
      toggleNode(node);
      return;
    }
    if (isSelectable(node)) closePicker();
  });

  if (searchInput) {
    searchInput.addEventListener('input', function () {
      searchTerm = searchInput.value.trim();
      render();
    });
  }

  if (closeButton) closeButton.addEventListener('click', closePicker);
  if (backdrop) backdrop.addEventListener('click', closePicker);

  document.addEventListener('click', function (ev) {
    if (!panel.hidden && !picker.contains(ev.target)) closePicker();
  });

  document.addEventListener('keydown', function (ev) {
    if (ev.key === 'Escape' && !panel.hidden) {
      ev.preventDefault();
      closePicker();
    }
  });

  nativeSelect.addEventListener('change', updateSelected);

  picker.classList.add('is-enhanced');
  nativeSelect.setAttribute('aria-hidden', 'true');
  nativeSelect.tabIndex = -1;
  var label = document.getElementById('category_id_label');
  if (label) label.setAttribute('for', 'forum-picker-trigger');
  expandSelectedBranch();
  updateSelected();
  render();
})();
