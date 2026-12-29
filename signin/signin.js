/*
 * A sign-in page with a remote: the arrows go between what can be pressed, OK presses it, and a box to type in brings up
 * letters. It runs beside the page's own scripts, which cannot reach it. What is typed goes into the page and nowhere else.
 */
(() => {
  'use strict';
  // A page within the page can be started twice.
  if (globalThis.noctoriumHere) return;
  globalThis.noctoriumHere = true;
  // A page within the page, such as a question about cookies: it has the remote while it has the focus, and hands it back.
  const whole = window === window.top;
  const russian = /^ru/i.test(navigator.language);
  const words = russian
    ? { hint: 'Стрелки — перемещение, OK — выбор, «Назад» — назад', leave: 'Вернуться в Noctorium', space: 'Пробел', done: 'Готово', clear: 'Стереть всё' }
    : { hint: 'Arrows move, OK chooses, Back goes back', leave: 'Back to Noctorium', space: 'Space', done: 'Done', clear: 'Clear' };
  const OWN = 'a[href],button,input:not([type=hidden]),select,textarea,summary,[role=button],[role=link],[role=option],[role=menuitem],[role=checkbox],[role=radio],[role=tab],[contenteditable=true],iframe';
  const PRESSED = `${OWN},[tabindex]:not([tabindex="-1"])`;
  const LETTERS = { small: ['1234567890', 'qwertyuiop', 'asdfghjkl@', 'zxcvbnm.-_'], large: ['1234567890', 'QWERTYUIOP', 'ASDFGHJKL@', 'ZXCVBNM.-_'], signs: ['!"#$%&\'()*', '+,/:;<=>?[', ']\\^`{|}~@.', '€£§°№«»…·-'] };

  // What moves a sign-in on, in the languages Noctorium speaks: where Done goes.
  const ONWARDS = /^(next|continue|sign in|log in|submit|далее|продолжить|войти)$/i;

  let host, bar, ring, keys, leaveButton;
  let at = null;
  /** What the page itself had focused, to notice when it moves that. */
  let had = null;
  let leaving = 0;
  /** Whether a key was pressed here yet. Until then the start moves along with what the page still brings in. */
  let used = false;
  let page = 'small';
  let row = 1, column = 0;
  let typing = false;
  /** The last letter came from a real keyboard, whose Enter sends what it typed. */
  let byHand = false;

  const make = (tag, style, text) => {
    const el = document.createElement(tag);
    el.style.cssText = style;
    if (text) el.textContent = text;
    return el;
  };

  function draw() {
    if (host?.isConnected || !document.documentElement) return;
    host = make('div', 'all:initial;position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647');
    const root = host.attachShadow({ mode: 'closed' });
    const font = 'font:500 1.55vw/1.3 Inter,"Noto Sans",sans-serif;';
    bar = make('div', `${font}position:fixed;left:0;right:0;bottom:0;display:flex;align-items:center;gap:2vw;padding:.9vw 2vw;background:#16141f;color:#fff`);
    if (whole) leaveButton = make('div', 'padding:.6vw 1.6vw;border-radius:3vw;background:#2c2838;white-space:nowrap', words.leave);
    // Where the password is going is always in sight.
    if (whole) bar.append(make('b', 'white-space:nowrap;color:#b79bff', location.host), make('span', 'flex:1;color:#b4afc4', words.hint), leaveButton);
    ring = make('div', 'position:fixed;display:none;border:.28vw solid #9d7bff;border-radius:.7vw;box-shadow:0 0 0 .14vw #fff,0 0 1.4vw #9d7bff;pointer-events:none');
    keys = make('div', `${font}position:fixed;left:0;right:0;bottom:0;display:none;padding:1.4vw 0 1.6vw;background:#16141f;color:#fff;text-align:center`);
    root.append(...(whole ? [bar] : []), ring, keys);
    host.popover = 'manual';
    document.documentElement.append(host);
    // Over all of the page, whatever number it gives its own boxes.
    host.showPopover();
  }

  const rows = () => [...LETTERS[page].map((line) => [...line]), [page === 'small' ? 'ABC' : 'abc', '!?#', words.space, '⌫', words.clear, words.done]];

  function drawKeys() {
    keys.style.display = typing ? 'block' : 'none';
    if (!typing) return;
    keys.replaceChildren(...rows().map((line, y) => {
      const el = make('div', 'display:flex;justify-content:center;gap:.5vw;margin-top:.5vw');
      el.append(...line.map((label, x) => make('span', `min-width:${y === 4 ? 7 : 4.6}vw;padding:.75vw 1vw;box-sizing:border-box;border-radius:.6vw;background:${y === row && x === column ? '#fff;color:#000' : '#2c2838'}`, label)));
      return el;
    }));
    // The box being typed in stays above the letters.
    const box = at.getBoundingClientRect();
    if (box.bottom > keys.getBoundingClientRect().top - 20 || box.top < 0) at.scrollIntoView({ block: 'start' });
    if (at.getBoundingClientRect().bottom > keys.getBoundingClientRect().top) window.scrollBy(0, at.getBoundingClientRect().top - 60);
  }

  const inside = (root, found = []) => {
    for (const el of root.querySelectorAll('*')) {
      if (el.matches(PRESSED)) found.push(el);
      if (el.shadowRoot) inside(el.shadowRoot, found);
    }
    return found;
  };
  function seen(el) {
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') return false;
    const r = el.getBoundingClientRect();
    if (r.width < 4 || r.height < 4 || r.right < 0 || r.left > innerWidth) return false;
    if (el.matches('iframe') && (r.width < 200 || r.height < 60)) return false;
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    // What lies under something the page has put over it cannot be pressed.
    const over = el.getRootNode().elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return !over || over === host || over.contains(el) || el.contains(over);
  }
  /** What the page has put over its middle and keeps there: a question to answer first, said to be one or not. */
  function covering() {
    let el = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    while (el && getComputedStyle(el).position !== 'fixed') el = el.parentElement;
    return el === host ? null : el;
  }
  const within = (box, el) => {
    while (el && el !== box) el = el.parentNode ?? el.host;
    return !!el;
  };
  /** Without the boxes that only hold what can be pressed, and without a link within a button. */
  const pressable = () => {
    const all = inside(document).filter(seen);
    const real = all.filter((el) => el.matches(OWN) || !all.some((other) => other !== el && el.contains(other)));
    const single = real.filter((el) => !real.some((other) => other !== el && other.contains(el)));
    // A question over the page, such as the one about cookies, comes first.
    const asked = [...document.querySelectorAll('[role=dialog],[role=alertdialog],[aria-modal=true],dialog[open]'), covering()].reverse();
    for (const box of asked.filter(Boolean)) {
      const inIt = single.filter((el) => within(box, el));
      if (inIt.length) return inIt;
    }
    return single;
  };
  const looks = (el) => /search/i.test(`${el.type} ${el.name} ${el.placeholder} ${el.role}`);
  const first = (all) => all.find((el) => writes(el) && !looks(el)) ?? all.find((el) => el.matches('button,[role=button],input') && !looks(el)) ?? all[0];
  const writes = (el) => el.matches('textarea,[contenteditable=true]') || (el.matches('input') && !/^(checkbox|radio|submit|button|image|file|range|color|reset)$/.test(el.type));

  function go(el) {
    at = el;
    if (el !== leaveButton) {
      el.focus({ preventScroll: true });
      const r = el.getBoundingClientRect();
      if (r.top < 40 || r.bottom > innerHeight - bar.offsetHeight - 40) el.scrollIntoView({ block: 'center' });
    } else document.activeElement?.blur?.();
  }

  /** Into a page within the page, also where it was left from. */
  const enter = () => { at.blur(); at.focus(); };

  function move(way) {
    const from = (at?.isConnected ? at : null)?.getBoundingClientRect();
    const all = [...pressable(), leaveButton].filter(Boolean);
    if (all.length && (!from || (!from.width && !from.height))) return go(all[0]);
    const across = way === 'left' || way === 'right';
    let best, least = Infinity;
    for (const el of all) {
      if (el === at) continue;
      const to = el.getBoundingClientRect();
      const ahead = { left: from.left - to.right, right: to.left - from.right, up: from.top - to.bottom, down: to.top - from.bottom }[way];
      if (ahead < -8) continue;
      const apart = across ? Math.max(0, to.top - from.bottom, from.top - to.bottom) : Math.max(0, to.left - from.right, from.left - to.right);
      // The way out is in sight all the time, so it is the last to go to and not the nearest.
      const cost = Math.max(0, ahead) + apart * 3 + (el === leaveButton ? 1e6 : 0);
      if (cost < least) [least, best] = [cost, el];
    }
    if (best) go(best);
    else if (at?.matches?.('iframe')) enter();
    else if (!whole && !across) { at = null; window.parent.focus(); }
  }

  function put(text) {
    at.focus({ preventScroll: true });
    // As if typed, so the page hears of it; a page that refuses that gets it written.
    if (document.execCommand('insertText', false, text)) return;
    at.value += text;
    at.dispatchEvent(new InputEvent('input', { bubbles: true, data: text }));
  }

  const onwards = () => pressable().find((el) => ONWARDS.test((el.innerText || el.value || '').trim()));

  function letter() {
    const key = rows()[row][column];
    if (row < 4) put(key);
    else if (column === 0) page = page === 'small' ? 'large' : 'small';
    else if (column === 1) page = 'signs';
    else if (column === 2) put(' ');
    else if (column === 3) document.execCommand('delete');
    else if (column === 4) { at.select?.(); document.execCommand('delete'); }
    else {
      typing = false;
      const next = onwards();
      if (next) go(next);
    }
    drawKeys();
  }

  function press() {
    if (at === leaveButton) return noctoriumLeave();
    if (!at?.isConnected) return move('down');
    if (at.matches('iframe')) return enter();
    if (writes(at)) {
      if (byHand) return (onwards() ?? at).click();
      typing = true;
      page = 'small';
      [row, column] = [1, 0];
      return drawKeys();
    }
    if (at.matches('select')) {
      at.selectedIndex = (at.selectedIndex + 1) % at.options.length;
      return at.dispatchEvent(new Event('change', { bubbles: true }));
    }
    // This browser makes no click of the key by itself.
    at.click();
  }

  function back() {
    if (typing) { typing = false; drawKeys(); } else if (history.length > 1) history.back(); else noctoriumLeave();
  }

  const WAYS = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };
  window.addEventListener('keydown', (e) => {
    draw();
    used = true;
    const way = WAYS[e.key];
    let handled = true;
    if (typing && way) {
      const last = rows().length - 1;
      if (way === 'up') row = Math.max(0, row - 1);
      if (way === 'down') row = Math.min(last, row + 1);
      if (way === 'left') column--;
      if (way === 'right') column++;
      const many = rows()[row].length;
      column = way === 'left' || way === 'right' ? (column + many) % many : Math.min(column, many - 1);
      drawKeys();
    } else if (way) { byHand = false; move(way); }
    else if (e.key === 'Enter' || e.key === 'Select') {
      if (typing) letter();
      else press();
    } else if (['Escape', 'BrowserBack', 'GoBack', 'XF86Back'].includes(e.key) || e.keyCode === 461) back();
    else if (e.key.length === 1 && at === leaveButton) handled = true;
    else {
      // A real keyboard types for itself.
      if (e.key.length === 1) byHand = true;
      if (typing && byHand) { typing = false; drawKeys(); }
      handled = false;
    }
    if (handled) { e.preventDefault(); e.stopImmediatePropagation(); }
  }, true);

  setInterval(() => {
    if (!whole && !document.hasFocus()) {
      if (ring) ring.style.display = 'none';
      return;
    }
    draw();
    if (!bar) return;
    const now = document.activeElement;
    if (at?.isConnected && at !== leaveButton && !typing && !seen(at)) at = null;
    // A site that goes to its search box by itself is not followed there.
    if (now && !looks(now) && now !== document.body && now !== document.documentElement && at !== leaveButton) {
      const deeper = now.shadowRoot?.activeElement ?? now;
      if (deeper !== had && deeper !== at) {
        // A page that opens a menu or a question puts the focus on the whole of it: on to the first thing in it.
        const all = pressable();
        at = all.includes(deeper) ? deeper : first(all.filter((el) => deeper.contains(el))) ?? deeper;
        if (at !== deeper) go(at);
      }
      had = deeper;
    }
    // Somewhere to be from the start: the first box to type in, or the first button.
    if ((!used || !at?.isConnected) && document.readyState !== 'loading' && at !== leaveButton) {
      const all = pressable();
      if (all.length && first(all) !== at) go(first(all));
    }
    if (typing && !at?.isConnected) { typing = false; drawKeys(); }
    // A question that has come up over what was being done.
    const over = covering();
    if (over && !typing && at !== leaveButton && !within(over, at)) {
      const all = pressable();
      if (all.length && !all.includes(at)) go(first(all));
    }
    const r = at?.isConnected || at === leaveButton ? at.getBoundingClientRect() : null;
    // Noctorium's own page after a sign-in, which has nothing more to do.
    if (whole && location.hostname === '127.0.0.1' && document.readyState === 'complete' && !leaving) leaving = setTimeout(noctoriumLeave, 2500);
    ring.style.display = r && r.width ? 'block' : 'none';
    if (r) Object.assign(ring.style, { left: `${r.left - 6}px`, top: `${r.top - 6}px`, width: `${r.width + 4}px`, height: `${r.height + 4}px` });
  }, 120);
})();
