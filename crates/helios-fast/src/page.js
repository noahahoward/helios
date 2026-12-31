// Helios' own reader. It runs inside the page in a world of its own: it sees the same page, but nothing the page has changed in
// JavaScript, and the page does not see it. It only looks. What models write never gets here as code, only as data.
globalThis.helios = (doc => {
  const CONTROLS = 'a[href],button,input:not([type=hidden]),textarea,select,summary,[contenteditable=""],[contenteditable=true],[onclick],' +
    '[role=button],[role=link],[role=tab],[role=checkbox],[role=switch],[role=radio],[role=menuitem],[role=option],[role=textbox],[role=searchbox]';

  // Fewer letters than WORDS between controls are no question yet, like "or". So much of what a dialog says is read. If there is more, the rules ask.
  const DIALOG = 'dialog,[role=dialog],[role=alertdialog],[aria-modal=true]', LONGEST = 4000, WORDS = 40, UNREAD = 'iframe,frame,object,embed,canvas,video,svg,img';

  // A field called "innerText" takes the place of form.innerText, without any JavaScript. So everything is read the way the
  // browser defines it, and never as a property of the thing itself.
  const get = (type, name) => { const read = Object.getOwnPropertyDescriptor(type.prototype, name).get; return one => read.call(one) };
  const call = (type, name) => { const run = type.prototype[name]; return (one, ...given) => run.apply(one, given) };
  const focused = get(Document, 'activeElement'), whole = get(Document, 'documentElement'), body = get(Document, 'body'), title = get(Document, 'title');
  const byId = call(Document, 'getElementById'), atPoint = call(Document, 'elementFromPoint');
  const tag = get(Element, 'tagName'), shadow = get(Element, 'shadowRoot'), attributeOf = call(Element, 'getAttribute'), closest = call(Element, 'closest');
  const matches = call(Element, 'matches'), rects = call(Element, 'getClientRects'), box = call(Element, 'getBoundingClientRect');
  const visible = call(Element, 'checkVisibility'), scroll = call(Element, 'scrollIntoView'), focus = call(HTMLElement, 'focus');
  const parent = get(Node, 'parentElement'), content = get(Node, 'textContent'), isThere = get(Node, 'isConnected'), rootOf = call(Node, 'getRootNode');
  const shown = get(HTMLElement, 'innerText'), isEditable = get(HTMLElement, 'isContentEditable');
  const all = (root, css) => [...call(root instanceof Document ? Document : root instanceof Element ? Element : DocumentFragment, 'querySelectorAll')(root, css)];

  const plain = (text, most = 2000) => String(text ?? '').replace(/\s+/g, ' ').trim().slice(0, most);
  const attribute = (el, name) => plain(attributeOf(el, name));
  const face = el => el instanceof HTMLElement ? shown(el) : content(el);
  const isSeen = el => rects(el).length > 0 && visible(el, { visibilityProperty: true, opacityProperty: true });
  const isOne = (el, ...types) => types.some(type => el instanceof type);
  /// Where the words are what somebody has written or may choose, and no name.
  const holdsWords = el => isOne(el, HTMLTextAreaElement, HTMLSelectElement) || isOne(el, HTMLInputElement) && !isPressed(el);
  const isPressed = el => ['button', 'submit', 'reset', 'image', 'file', 'color'].includes(el.type);
  const ids = new Map(), known = new WeakMap();
  const idOf = el => {
    if (!known.has(el)) { const id = `e${doc}_${ids.size + 1}`; known.set(el, id); ids.set(id, el); }
    return known.get(el);
  };

  // Only what the browser itself makes of an element counts. What the page merely claims never makes the rules milder: something
  // that says it is a checkbox or a tab is "other", and for that they ask.
  const kind = el => {
    const says = attribute(el, 'role');
    if (isOne(el, HTMLInputElement)) {
      if (el.type === 'password' || /password|cc-|one-time-code/.test(attribute(el, 'autocomplete'))) return 'secure';
      return isPressed(el) || says === 'button' ? 'button' : { checkbox: 'checkbox', radio: 'radio', range: 'slider' }[el.type] ?? 'field';
    }
    if (isOne(el, HTMLButtonElement) || says === 'button') return 'button';
    if (isOne(el, HTMLTextAreaElement)) return 'area';
    if (isOne(el, HTMLSelectElement)) return 'popup';
    if (isOne(el, HTMLElement) && isEditable(el) && attributeOf(el, 'contenteditable') !== null) return 'area';
    return isOne(el, HTMLAnchorElement) && el.href ? 'link' : 'other';
  };
  const names = el => {
    const by = attribute(el, 'aria-labelledby').split(' ').filter(Boolean).map(id => plain(content(byId(document, id) ?? document.createTextNode('')))).join(' ');
    const isField = isOne(el, HTMLInputElement, HTMLTextAreaElement, HTMLSelectElement, HTMLButtonElement);
    const labels = isField ? [...(el.labels ?? [])].map(label => plain(content(label))).join(' ') : '';
    const written = isOne(el, HTMLInputElement) && isPressed(el) ? [plain(el.value)] : holdsWords(el) ? [] : [plain(face(el)), plain(content(el))];
    const pictures = all(el, 'img[alt],[aria-label],[title]').slice(0, 20).flatMap(one => ['alt', 'aria-label', 'title'].map(name => attribute(one, name)));
    const every = [by, attribute(el, 'aria-label'), labels, ...written, attribute(el, 'title'), attribute(el, 'alt'), attribute(el, 'placeholder'), ...pictures];
    return [...new Set(every.filter(Boolean))];
  };
  const value = el => isOne(el, HTMLInputElement, HTMLTextAreaElement, HTMLSelectElement) ? String(el.value) : kind(el) === 'area' ? face(el) : '';
  const parents = el => { const up = []; for (let one = parent(el); one && up.length < 30; one = parent(one)) up.push(one); return up; };
  // The button return presses: the first of the form in the order of the page, also if it lies outside or is a picture.
  const defaultButton = el => {
    const form = isOne(el, HTMLInputElement, HTMLTextAreaElement, HTMLSelectElement, HTMLButtonElement) ? el.form : null;
    return form && all(rootOf(el), 'button,input').find(one => ['submit', 'image'].includes(one.type) && one.form === form);
  };
  const describe = el => {
    const [label = '', ...others] = names(el), up = parents(el), button = defaultButton(el), dialog = closest(el, DIALOG);
    // What the dialog says, and all around the control up to the first text that is more than the names of other controls: a
    // question may stand apart from its buttons.
    const read = one => one ? plain(face(one), LONGEST + 1) : '', letters = one => plain(face(one), Infinity).length;
    const speaks = one => letters(one) - all(one, CONTROLS).reduce((sum, control) => sum + letters(control), 0) > WORDS;
    const last = up.findIndex(speaks), looked = up.slice(0, last < 0 ? up.length : last + 1), texts = [read(dialog), ...looked.map(read)];
    // The question may stand behind other words. So a yes counts as understood only if nothing on the page was left out.
    // Neither is anything read that is drawn, that is a page of its own, or that a part of the page keeps to itself.
    const end = body(document) ?? whole(document);
    const isAll = letters(looked.at(-1) ?? el) >= letters(end) && !all(document, UNREAD).some(isSeen) &&
      !all(document, '*').some(one => shadow(one) || tag(one).includes('-'));
    let near = '';
    for (const one of up) { const text = plain(face(one), 400); if (text.length > 300) break; near = text; }
    return {
      kind: kind(el), label, names: others, value: value(el).slice(0, 4000), identifier: attribute(el, 'id') || attribute(el, 'name'), near,
      around: up.map(one => plain(attribute(one, 'role') + ' ' + attribute(one, 'aria-label'), 100)).filter(Boolean).join(' '),
      search: isOne(el, HTMLInputElement) && (el.type === 'search' || attribute(el, 'role') === 'searchbox' || !!closest(el, '[role=search],search')),
      link: closest(el, 'a[href]')?.href ?? '', button: button ? names(button) : null,
      dialog: !!dialog, says: texts, cut: !isAll || texts.some(text => text.length > LONGEST), disabled: matches(el, ':disabled,[aria-disabled=true]'),
      // What a press on it, or return in it, would press.
      pressed: [el, button].filter(Boolean).map(idOf),
    };
  };
  const here = () => {
    let at = focused(document);
    while (at instanceof Element && shadow(at) && get(ShadowRoot, 'activeElement')(shadow(at))) at = get(ShadowRoot, 'activeElement')(shadow(at));
    const isNothing = at === null || at === whole(document) || at === body(document) && !isEditable(at), isElement = at instanceof Element;
    return {
      address: location.href, english: /^en\b/i.test(attribute(whole(document), 'lang')),
      unsure: !isNothing && (!isElement || ['IFRAME', 'FRAME', 'OBJECT', 'EMBED'].includes(tag(at).toUpperCase().split(':').pop())), focus: isNothing || !isElement ? null : describe(at),
    };
  };

  // [text of every element], or the cells of a grid by where things are drawn.
  const drawn = ({ drawn, grid, inside }) => {
    const found = all(document, drawn);
    if (!grid) return found.slice(0, 10000).map(el => plain(face(el)));
    const [frame] = all(document, inside).slice(0, 1).map(el => box(el)), [rows, columns] = grid, cells = Array(rows * columns).fill('');
    for (const el of frame ? found : []) {
      const at = box(el), text = plain(face(el));
      const column = Math.floor((at.x + at.width / 2 - frame.x) / frame.width * columns), row = Math.floor((at.y + at.height / 2 - frame.y) / frame.height * rows);
      if (row >= 0 && row < rows && column >= 0 && column < columns && !(+cells[row * columns + column] > +text)) cells[row * columns + column] = text;
    }
    return cells;
  };
  const stored = ({ stored, path }) => {
    const text = localStorage.getItem(stored) ?? sessionStorage.getItem(stored);
    try { return helios_walk(JSON.parse(text), path); } catch { return [text]; }
  };
  const page = () => ({
    title: plain(title(document), 200), address: location.href, text: (body(document) ? face(body(document)) : '').slice(0, 20000),
    controls: all(document, CONTROLS).filter(isSeen).slice(0, 500).map(el => {
      const what = kind(el), one = { id: idOf(el), kind: what, name: plain(names(el)[0], 200) };
      if (['field', 'area', 'popup', 'slider'].includes(what)) one.value = value(el).slice(0, 1000);
      if (what === 'checkbox' || what === 'radio') one.on = el.checked;
      else if (attribute(el, 'aria-checked')) one.on = attribute(el, 'aria-checked') === 'true';
      return one;
    }),
  });

  // By its id, or the n-th one of this name.
  const control = ({ id, name, nth }) => {
    if (id) return ids.has(id) && isThere(ids.get(id)) ? ids.get(id) : null;
    return all(document, CONTROLS).filter(el => isSeen(el) && names(el).some(one => one.toLowerCase() === name.toLowerCase()))[nth] ?? null;
  };
  return {
    look: what => ({ here: here(), value: what.drawn ? drawn(what) : what.stored ? stored(what) : what.page ? page() : null }),
    find: which => {
      const el = control(which);
      if (!el || !isSeen(el)) return null;
      scroll(el, { block: 'center', inline: 'center', behavior: 'instant' });
      const at = box(el), x = at.x + at.width / 2, y = at.y + at.height / 2, hit = atPoint(document, x, y);
      return { here: here(), target: describe(el), id: idOf(el), x, y, free: hit instanceof Element && (hit === el || closest(hit, CONTROLS) === el) };
    },
    // The thing itself, for the browser to tell what is inside of it.
    it: id => ids.get(id),
    // The keyboard goes to this field, and all that stands in it is selected.
    take: id => {
      const el = control({ id });
      if (!(el instanceof HTMLElement)) return false;
      focus(el, { preventScroll: true });
      if (focused(document) !== el) return false;
      if (isOne(el, HTMLInputElement, HTMLTextAreaElement)) el.select(); else getSelection().selectAllChildren(el);
      return true;
    },
    value: id => { const el = control({ id }); return el ? value(el).slice(0, 4000) : null; },
  };
})
