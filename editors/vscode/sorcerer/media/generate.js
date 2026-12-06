// The generator window's page script: it only wires the page's events to messages for the
// extension, and patches the form the extension posts back into the page. Every decision (what an edit sends,
// which reply counts, what is drawn) is the extension's (src/spellbook/generateModel.ts).
//
// What it posts: { edit } from a control's `data-edit` with its value (`text` for a text box or a
// menu, `on` for a tick box; a button's edit as it is), { pick }, { filter }, { focus },
// { cell }, { typeNew }, { apply: true }, { showFile }, { change: true } and { close: true }.
// What it is sent: { form: <the inside of main>, focus: <input name>, cell: <the focused
// control's data-key> }.
(function () {
  const vscode = acquireVsCodeApi();
  const main = document.getElementById('generate');
  const post = message => vscode.postMessage(message);

  // the key a focusable field is found again by after a swap: its input's name, or the filter
  const keyOf = element => {
    if (!element || !element.dataset) return undefined;
    if (element.dataset.input !== undefined) return `input:${element.dataset.input}`;
    if (element.dataset.filter !== undefined) return 'filter';
    return undefined;
  };
  const cellOf = key => key ? [...main.querySelectorAll('[data-key]')].find(element => element.dataset.key === key && element.dataset.input !== undefined) : undefined;
  const fieldOf = key => [...main.querySelectorAll('[data-input], [data-filter]')].find(element => keyOf(element) === key);

  const isTickBox = element => element.tagName === 'INPUT' && element.type === 'checkbox';
  const isTextBox = element => element.tagName === 'INPUT' && !isTickBox(element);

  // a control's edit, with the value it holds now
  const editOf = (element, text) => ({ edit: { ...JSON.parse(element.dataset.edit), text } });

  main.addEventListener('input', event => {
    const target = event.target;
    if (target.dataset.filter !== undefined) post({ filter: target.value });
    else if (isTextBox(target) && target.dataset.edit) post(editOf(target, target.value));
  });

  main.addEventListener('change', event => {
    const target = event.target;
    if (isTickBox(target) && target.dataset.edit) {
      post({ edit: { ...JSON.parse(target.dataset.edit), on: target.checked } });
      return;
    }
    if (target.tagName !== 'SELECT' || !target.dataset.edit) return;
    const option = target.options[target.selectedIndex];
    if (option && option.dataset.typeNew !== undefined) post({ typeNew: target.dataset.input });
    else post(editOf(target, target.value));
  });

  // The person's moves of the focus are told; a focus the script gives itself (on load, or after
  // a draw replaced the control) is not, or each draw would ask for the next one without end.
  let focusingQuietly = false;
  const focusQuietly = element => {
    focusingQuietly = true;
    try { element.focus(); } finally { focusingQuietly = false; }
  };
  main.addEventListener('focusin', event => {
    if (focusingQuietly || !event.target.dataset || event.target.dataset.input === undefined) return;
    post({ focus: event.target.dataset.input });
    if (event.target.dataset.key !== undefined) post({ cell: event.target.dataset.key });
  });

  main.addEventListener('click', event => {
    const button = event.target.closest && event.target.closest('button');
    if (!button) return;
    if (button.dataset.edit !== undefined) post({ edit: JSON.parse(button.dataset.edit) });
    else if (button.dataset.pick !== undefined) post({ pick: button.dataset.pick });
    else if (button.dataset.showFile !== undefined) post({ showFile: button.dataset.showFile });
    else if (button.dataset.apply !== undefined) post({ apply: true });
    else if (button.dataset.change !== undefined) post({ change: true });
  });

  // Esc closes the window. An open <select> list takes its own Esc (the browser does not pass
  // it to the page), so the list closes and the window stays; so does an input method's Esc,
  // which cancels what is being composed. ctrl+s is not handled here: the page passes it on,
  // and the workbench's key binding applies.
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) post({ close: true });
    else if (event.key === 'Enter' && event.target.dataset && event.target.dataset.filter !== undefined) {
      const first = main.querySelector('[data-pick]');
      if (first) first.click();
    }
  });

  // patch turns the page's node into the new one in place and answers the node to keep: the
  // same node when it is of the same kind (and, for a field, of the same input), with only its
  // attributes, text and children changed; else the new one. So the control a person is using
  // is never replaced (a menu stays open, a composition goes on). The focused field keeps what
  // the person is typing: the draw may answer an earlier keystroke, and the edit of the latest
  // one is on its way.
  const patch = (node, fresh) => {
    if (node.nodeType !== fresh.nodeType || node.nodeName !== fresh.nodeName || keyOf(node) !== keyOf(fresh)) return fresh;
    if (node.nodeType === Node.TEXT_NODE) {
      if (node.nodeValue !== fresh.nodeValue) node.nodeValue = fresh.nodeValue;
      return node;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return node;
    // a menu's value is read before its options are patched: patching moves options out of `fresh`
    const menu = node.tagName === 'SELECT' ? { held: node.value, server: fresh.value } : undefined;
    // a text box's `value` and a menu's selection are set below as what the control shows
    const drawn = name => name !== 'selected' && name !== 'checked' && !(name === 'value' && node.tagName === 'INPUT');
    for (const { name } of [...node.attributes]) if (drawn(name) && !fresh.hasAttribute(name)) node.removeAttribute(name);
    for (const { name, value } of [...fresh.attributes]) if (drawn(name) && node.getAttribute(name) !== value) node.setAttribute(name, value);
    patchChildren(node, fresh);
    // a tick box shows the server's state, even while it is the one in use (it holds no typing)
    if (node.tagName === 'INPUT' && node.type === 'checkbox') {
      if (node.checked !== fresh.hasAttribute('checked')) node.checked = fresh.hasAttribute('checked');
      return node;
    }
    // a control drawn disabled is not in use, whatever the browser says of its focus: the edits
    // typed in it were refused (the rows are being shifted), so it shows what the server has
    const inUse = element => element === document.activeElement && !element.matches(':disabled');
    // a menu in use keeps the value the person holds in it while it is still offered (its options
    // are matched by place, so they may have moved under it); any other menu shows the server's
    if (menu) {
      const stillOffered = [...node.options].some(option => option.value === menu.held);
      const value = inUse(node) && stillOffered ? menu.held : menu.server;
      if (node.value !== value) node.value = value;
      return node;
    }
    if (inUse(node)) return node;
    if (node.tagName === 'INPUT' && node.value !== (fresh.getAttribute('value') || '')) node.value = fresh.getAttribute('value') || '';
    return node;
  };

  // patchChildren matches the new children to those on screen by key, not by place: a line that
  // comes or goes above the focused field leaves the field where it is. A child with no match is
  // added, one no longer wanted is removed, and only nodes that are out of place are moved.
  const patchChildren = (node, fresh) => {
    const onScreen = new Map();
    const seen = new Map();
    for (const child of [...node.childNodes]) onScreen.set(partKey(child, seen), child);
    const seenFresh = new Map();
    const wanted = [...fresh.childNodes].map(child => {
      const key = partKey(child, seenFresh);
      const kept = onScreen.get(key);
      if (!kept) return child;
      onScreen.delete(key);
      const result = patch(kept, child);
      if (result !== kept) kept.remove();
      return result;
    });
    for (const gone of onScreen.values()) gone.remove();
    let place = node.firstChild;
    for (const child of wanted) {
      if (child === place) place = place.nextSibling;
      else node.insertBefore(child, place);
    }
  };

  // partKey is how a child is matched across draws: its `data-key` (an input's row, the stop and
  // help lines, a planned file, a generator), else its field's key, else its kind and class with
  // how many such came before it among its siblings.
  const partKey = (child, seen) => {
    const own = child.nodeType === Node.ELEMENT_NODE && (child.dataset.key || keyOf(child));
    if (own) return own;
    const kind = child.nodeType === Node.ELEMENT_NODE ? `${child.tagName}.${child.className}` : `#${child.nodeType}`;
    const count = seen.get(kind) || 0;
    seen.set(kind, count + 1);
    return `${kind}#${count}`;
  };

  // draw patches the new form in; when that replaced the focused field (a menu that became a
  // text box), the focus goes to the field of the same input, else to the one the extension holds.
  const draw = (html, focus, cell) => {
    const fresh = document.createElement('main');
    fresh.innerHTML = html;
    patchChildren(main, fresh);
    if (main.contains(document.activeElement)) return;
    const field = cellOf(cell) || fieldOf(`input:${focus}`) || fieldOf('filter');
    if (field) focusQuietly(field);
  };

  window.addEventListener('message', event => {
    const message = event.data;
    if (message && typeof message.form === 'string') draw(message.form, message.focus, message.cell);
  });

  // On load (the first draw, and each time the panel is shown again) the focus goes where the
  // extension kept it; when it held none, the field focused is told once.
  const first = cellOf(main.dataset.focusCell) || fieldOf(`input:${main.dataset.focus}`) || fieldOf('filter') || main.querySelector('[data-input]');
  if (first) focusQuietly(first);
  if (first && first.dataset.input !== undefined && first.dataset.input !== main.dataset.focus) post({ focus: first.dataset.input });
})();
