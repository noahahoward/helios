// Helios' own reader. It runs inside the page in a world of its own: it sees the same page, but nothing the page has changed in
// JavaScript, and the page does not see it. It only looks. What models write never gets here as code, only as data.
globalThis.helios = (doc => {
  const CONTROLS = 'a[href],button,input:not([type=hidden]),textarea,select,summary,[contenteditable=""],[contenteditable=true],[onclick],' +
    '[role=button],[role=link],[role=tab],[role=checkbox],[role=switch],[role=radio],[role=menuitem],[role=option],[role=textbox],[role=searchbox]';
  const plain = (text, most = 2000) => String(text ?? '').replace(/\s+/g, ' ').trim().slice(0, most);
  const attribute = (el, name) => plain(el.getAttribute?.(name));
  const isSeen = el => el.getClientRects().length > 0 && el.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const ids = new Map(), known = new WeakMap();
  const idOf = el => {
    if (!known.has(el)) { const id = `e${doc}_${ids.size + 1}`; known.set(el, id); ids.set(id, el); }
    return known.get(el);
  };

  // What a page says about itself is believed only where that makes the rules stricter: nothing becomes a mere row or heading.
  const kind = el => {
    const tag = el.tagName, type = tag === 'INPUT' ? el.type : '', says = attribute(el, 'role');
    if (type === 'password' || /password|cc-|one-time-code/.test(attribute(el, 'autocomplete'))) return 'secure';
    if (['button', 'submit', 'reset', 'image', 'file', 'color'].includes(type) || tag === 'BUTTON' || says === 'button') return 'button';
    if (type === 'checkbox' || says === 'checkbox' || says === 'switch') return 'checkbox';
    if (type === 'radio' || says === 'radio') return 'radio';
    if (type === 'range') return 'slider';
    if (tag === 'TEXTAREA' || el.isContentEditable) return 'area';
    if (tag === 'INPUT') return 'field';
    if (tag === 'SELECT') return 'popup';
    if (says === 'tab') return 'tab';
    if (says === 'menuitem') return 'menuitem';
    return tag === 'A' && el.href ? 'link' : 'other';
  };
  const names = el => {
    const by = attribute(el, 'aria-labelledby').split(' ').filter(Boolean).map(id => plain(document.getElementById(id)?.textContent)).join(' ');
    const labels = [...(el.labels ?? [])].map(label => plain(label.textContent)).join(' ');
    const isWritten = ['field', 'secure', 'area', 'popup'].includes(kind(el));
    const face = isWritten ? '' : el.tagName === 'INPUT' ? plain(['checkbox', 'radio'].includes(el.type) ? '' : el.value) : plain(el.innerText);
    const hidden = isWritten ? '' : plain(el.textContent);
    const pictures = [...el.querySelectorAll('img[alt],[aria-label],[title]')].slice(0, 20).flatMap(one => ['alt', 'aria-label', 'title'].map(name => attribute(one, name)));
    const all = [by, attribute(el, 'aria-label'), labels, face, attribute(el, 'title'), attribute(el, 'alt'), attribute(el, 'placeholder'), ...pictures, hidden];
    return [...new Set(all.filter(Boolean))];
  };
  const value = el => 'value' in el && el.tagName !== 'BUTTON' ? String(el.value) : el.isContentEditable ? el.innerText : '';
  const parents = el => { const all = []; for (let up = el.parentElement; up && all.length < 30; up = up.parentElement) all.push(up); return all; };
  const describe = el => {
    const [label = '', ...others] = names(el), up = parents(el);
    let near = '';
    for (const one of up) { const text = plain(one.innerText, 400); if (text.length > 300) break; near = text; }
    const button = el.form?.querySelector('button:not([type=button]):not([type=reset]),input[type=submit],input[type=image]');
    return {
      kind: kind(el), label, names: others, value: value(el).slice(0, 4000), identifier: el.id || attribute(el, 'name'), near,
      around: up.map(one => plain(attribute(one, 'role') + ' ' + attribute(one, 'aria-label'), 100)).filter(Boolean).join(' '),
      search: el.type === 'search' || attribute(el, 'role') === 'searchbox' || !!el.closest('[role=search],search'),
      link: el.closest('a[href]')?.href ?? '', button: button ? names(button)[0] ?? '' : null,
      dialog: !!el.closest('dialog,[role=dialog],[role=alertdialog],[aria-modal=true]'), disabled: el.matches(':disabled,[aria-disabled=true]'),
    };
  };
  const here = () => {
    let at = document.activeElement;
    while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
    const isNothing = !at || at === document.body || at === document.documentElement;
    return { address: location.href, english: /^en\b/i.test(document.documentElement.lang), unsure: at?.tagName === 'IFRAME' || at?.tagName === 'FRAME', focus: isNothing ? null : describe(at) };
  };

  // [text of every element], or the cells of a grid by where things are drawn.
  const drawn = ({ drawn, grid, inside }) => {
    const all = [...document.querySelectorAll(drawn)];
    if (!grid) return all.slice(0, 10000).map(el => plain(el.innerText ?? el.textContent));
    const box = document.querySelector(inside)?.getBoundingClientRect(), [rows, columns] = grid, cells = Array(rows * columns).fill('');
    for (const el of box ? all : []) {
      const at = el.getBoundingClientRect(), text = plain(el.innerText ?? el.textContent);
      const column = Math.floor((at.x + at.width / 2 - box.x) / box.width * columns), row = Math.floor((at.y + at.height / 2 - box.y) / box.height * rows);
      if (row >= 0 && row < rows && column >= 0 && column < columns && !(+cells[row * columns + column] > +text)) cells[row * columns + column] = text;
    }
    return cells;
  };
  const stored = ({ stored, path }) => {
    const text = localStorage.getItem(stored) ?? sessionStorage.getItem(stored);
    try { return helios_walk(JSON.parse(text), path); } catch { return [text]; }
  };
  const page = () => ({
    title: plain(document.title, 200), address: location.href, text: (document.body?.innerText ?? '').slice(0, 20000),
    controls: [...document.querySelectorAll(CONTROLS)].filter(isSeen).slice(0, 500).map(el => {
      const what = kind(el), state = el.checked ?? attribute(el, 'aria-checked');
      const one = { id: idOf(el), kind: what, name: plain(names(el)[0], 200) };
      if (['field', 'area', 'popup', 'slider'].includes(what)) one.value = value(el).slice(0, 1000);
      if (what === 'checkbox' || what === 'radio') one.on = state === true || state === 'true';
      return one;
    }),
  });

  const same = (a, b) => a.toLowerCase() === b.toLowerCase();
  // By its id, or the n-th one of this name.
  const get = ({ id, name, nth }) => {
    if (id) return ids.get(id)?.isConnected ? ids.get(id) : null;
    return [...document.querySelectorAll(CONTROLS)].filter(el => isSeen(el) && names(el).some(one => same(one, name)))[nth] ?? null;
  };
  return {
    look: what => ({ here: here(), value: what.drawn ? drawn(what) : what.stored ? stored(what) : what.page ? page() : null }),
    find: which => {
      const el = get(which);
      if (!el || !isSeen(el)) return null;
      el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      const at = el.getBoundingClientRect(), x = at.x + at.width / 2, y = at.y + at.height / 2, hit = document.elementFromPoint(x, y);
      return { here: here(), target: describe(el), id: idOf(el), x, y, free: !!hit && (hit.closest(CONTROLS) === el || hit === el) };
    },
    // The keyboard goes to this field, and all that stands in it is selected.
    take: id => {
      const el = get({ id });
      if (!el) return false;
      el.focus({ preventScroll: true });
      if (document.activeElement !== el) return false;
      if (el.select) el.select(); else getSelection().selectAllChildren(el);
      return true;
    },
    value: id => { const el = get({ id }); return el ? value(el).slice(0, 4000) : null; },
  };
})
