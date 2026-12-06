// The generator window's page script: it only wires the page's events to messages for the
// extension, and patches the form the extension posts back into the page. Every decision (what an edit sends,
// which reply counts, what is drawn) is the extension's (src/spellbook/generateModel.ts).
//
// What it posts: { edit: { input, text } } from a control's `data-edit`, { pick }, { filter },
// { focus }, { typeNew }, { apply: true }, { showFile }, { change: true } and { close: true }.
// What it is sent: { form: <the inside of main>, focus: <input name> }.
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
  const fieldOf = key => [...main.querySelectorAll('[data-input], [data-filter]')].find(element => keyOf(element) === key);

  // a control's edit, with the value it holds now
  const editOf = (element, text) => ({ edit: { ...JSON.parse(element.dataset.edit), text } });

  main.addEventListener('input', event => {
    const target = event.target;
    if (target.dataset.filter !== undefined) post({ filter: target.value });
    else if (target.tagName === 'INPUT' && target.dataset.edit) post(editOf(target, target.value));
  });

  main.addEventListener('change', event => {
    const target = event.target;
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
  });

  main.addEventListener('click', event => {
    const button = event.target.closest && event.target.closest('button');
    if (!button) return;
    if (button.dataset.pick !== undefined) post({ pick: button.dataset.pick });
    else if (button.dataset.showFile !== undefined) post({ showFile: button.dataset.showFile });
    else if (button.dataset.apply !== undefined) post({ apply: true });
    else if (button.dataset.change !== undefined) post({ change: true });
  });

  // Esc closes the window. An open <select> list takes its own Esc (the browser does not pass
  // it to the page), so the list closes and the window stays. ctrl+s is not handled here: the
  // page passes it on, and the workbench's key binding applies.
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !event.defaultPrevented) post({ close: true });
    else if (event.key === 'Enter' && event.target.dataset && event.target.dataset.filter !== undefined) {
      const first = main.querySelector('[data-pick]');
      if (first) first.click();
    }
  });

  // patch turns the page's node into the new one in place: a node of the same kind (and, for a
  // field, of the same input) is kept and only its attributes, text and children change, so the
  // control a person is using is never replaced (a menu stays open, a composition goes on). The
  // focused field keeps what the person is typing: the draw may answer an earlier keystroke, and
  // the edit of the latest one is on its way.
  const patch = (node, fresh) => {
    if (node.nodeType !== fresh.nodeType || node.nodeName !== fresh.nodeName || keyOf(node) !== keyOf(fresh)) return void node.replaceWith(fresh);
    if (node.nodeType === Node.TEXT_NODE) {
      if (node.nodeValue !== fresh.nodeValue) node.nodeValue = fresh.nodeValue;
      return;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return;
    // `value` and `selected` are set below as what the control shows, not as attributes
    const drawn = name => name !== 'value' && name !== 'selected';
    for (const { name } of [...node.attributes]) if (drawn(name) && !fresh.hasAttribute(name)) node.removeAttribute(name);
    for (const { name, value } of [...fresh.attributes]) if (drawn(name) && node.getAttribute(name) !== value) node.setAttribute(name, value);
    patchChildren(node, fresh);
    const using = node === document.activeElement || (node.tagName === 'OPTION' && node.parentElement === document.activeElement);
    if (using) return;
    if (node.tagName === 'INPUT' && node.value !== (fresh.getAttribute('value') || '')) node.value = fresh.getAttribute('value') || '';
    if (node.tagName === 'OPTION' && node.selected !== fresh.hasAttribute('selected')) node.selected = fresh.hasAttribute('selected');
  };
  const patchChildren = (node, fresh) => {
    const now = [...node.childNodes];
    const wanted = [...fresh.childNodes];
    wanted.forEach((child, index) => (now[index] ? patch(now[index], child) : node.appendChild(child)));
    now.slice(wanted.length).forEach(child => child.remove());
  };

  // draw patches the new form in; when that replaced the focused field (a menu that became a
  // text box), the focus goes to the field of the same input, else to the one the extension holds.
  const draw = (html, focus) => {
    const fresh = document.createElement('main');
    fresh.innerHTML = html;
    patchChildren(main, fresh);
    if (main.contains(document.activeElement)) return;
    const field = fieldOf(`input:${focus}`) || fieldOf('filter');
    if (field) focusQuietly(field);
  };

  window.addEventListener('message', event => {
    const message = event.data;
    if (message && typeof message.form === 'string') draw(message.form, message.focus);
  });

  // On load (the first draw, and each time the panel is shown again) the focus goes where the
  // extension kept it; when it held none, the field focused is told once.
  const first = fieldOf(`input:${main.dataset.focus}`) || fieldOf('filter') || main.querySelector('[data-input]');
  if (first) focusQuietly(first);
  if (first && first.dataset.input !== undefined && first.dataset.input !== main.dataset.focus) post({ focus: first.dataset.input });
})();
