// The generator window's page script: it only wires the page's events to messages for the
// extension, and swaps in the form the extension posts back. Every decision (what an edit sends,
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

  main.addEventListener('focusin', event => {
    if (event.target.dataset && event.target.dataset.input !== undefined) post({ focus: event.target.dataset.input });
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

  // swap puts the new form in, then the focus back where it was. What the person is typing in
  // the focused text box is kept, caret and all: the reply may answer an earlier keystroke, and
  // the edit of the latest one is on its way.
  const swap = (html, focus) => {
    const active = document.activeElement;
    const key = keyOf(active);
    const typing = key && active.tagName === 'INPUT' ? { value: active.value, start: active.selectionStart, end: active.selectionEnd } : undefined;
    main.innerHTML = html;
    const field = (key && fieldOf(key)) || (focus !== undefined && fieldOf(`input:${focus}`)) || fieldOf('filter');
    if (!field) return;
    field.focus();
    if (typing && keyOf(field) === key) {
      field.value = typing.value;
      field.setSelectionRange(typing.start, typing.end);
    }
  };

  window.addEventListener('message', event => {
    const message = event.data;
    if (message && typeof message.form === 'string') swap(message.form, message.focus);
  });

  // on load (the first draw, and each time the panel is shown again): the focus the extension kept
  const first = fieldOf(`input:${main.dataset.focus}`) || fieldOf('filter') || main.querySelector('[data-input]');
  if (first) first.focus();
})();
