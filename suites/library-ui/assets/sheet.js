// The sheet: tiles under, marks over, and the pointer. Every place is in
// points from the page's top left; `z` is screen pixels a point. What is
// stored, who may draw and what a length reads are Rust's (sheet.rs).
window.sesSheet = (() => {
  const NS = 'http://www.w3.org/2000/svg', MAX_TILES = 320, ASK = 8, MAX_POINTS = 4000;
  let host, world, svg, g, send = () => {}, sheet = null;
  let z = 1, tx = 0, ty = 0, tool = 'select', color = '#d32f2f', picked = null;
  let marks = [], views = [], known = new Map(), primed = false, given = null, latest = {}, drag = null, draft = null, words = '', sentAt = 0;
  let tiles = new Map(), asked = 0, seen = 0, raf = 0;
  const el = (n, a, p) => { const e = document.createElementNS(NS, n); for (const k in a) e.setAttribute(k, a[k]); if (p) p.appendChild(e); return e; };
  const r2 = (v) => Math.round(v * 100) / 100;
  const at = (e) => { const b = host.getBoundingClientRect(); return [r2((e.clientX - b.left - tx) / z), r2((e.clientY - b.top - ty) / z)]; };
  const far = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);

  // ---- tiles ----
  const level = () => { const want = z * 72 * (window.devicePixelRatio || 1) * 0.85; const i = sheet.dpi.findIndex((d) => d >= want); return i < 0 ? sheet.dpi.length - 1 : i; };
  function wanted(l) {
    const s = sheet.tile * 72 / sheet.dpi[l], out = [];
    const x0 = Math.max(0, Math.floor(-tx / z / s)), y0 = Math.max(0, Math.floor(-ty / z / s));
    const x1 = Math.min(Math.ceil(sheet.w / s) - 1, Math.floor((host.clientWidth - tx) / z / s));
    const y1 = Math.min(Math.ceil(sheet.h / s) - 1, Math.floor((host.clientHeight - ty) / z / s));
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) out.push([l, x, y]);
    const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
    return out.sort((a, b) => Math.hypot(a[1] - cx, a[2] - cy) - Math.hypot(b[1] - cx, b[2] - cy));
  }
  function tileUp() {
    if (!sheet || !host.clientWidth) return;
    const l = level();
    // The coarsest level first: something shows at once and stays under.
    for (const [lv, x, y] of [...wanted(0), ...wanted(l)]) {
      const key = lv + '/' + x + '/' + y, have = tiles.get(key);
      if (have) { have.used = ++seen; continue; }
      if (asked >= ASK) continue;
      asked++;
      tiles.set(key, { used: ++seen });
      send({ t: 'need', page: sheet.page, level: lv, x, y });
    }
    for (const [k, t] of tiles) if (t.img) t.img.style.visibility = k[0] === '0' || +k[0] <= l ? 'visible' : 'hidden';
    if (tiles.size > MAX_TILES) {
      const old = [...tiles].filter(([k, t]) => t.img && k[0] !== '0').sort((a, b) => a[1].used - b[1].used);
      for (const [k, t] of old.slice(0, tiles.size - MAX_TILES)) { t.img.remove(); tiles.delete(k); }
    }
  }
  function tile(page, l, x, y, data) {
    asked = Math.max(0, asked - 1);
    const key = l + '/' + x + '/' + y;
    if (!sheet || page !== sheet.page) return;
    if (!data) { setTimeout(() => { if (sheet && page === sheet.page) { tiles.delete(key); move(); } }, 2000); return; }
    const img = new Image(), dpi = sheet.dpi[l], k = 72 / dpi;
    img.draggable = false;
    img.style.cssText = `left:${x * sheet.tile * k}px;top:${y * sheet.tile * k}px;z-index:${l}`;
    img.onload = () => { img.style.width = img.naturalWidth * k + 'px'; img.style.height = img.naturalHeight * k + 'px'; };
    img.src = 'data:image/png;base64,' + data;
    world.appendChild(img);
    tiles.set(key, { img, used: ++seen });
    move();
  }
  function move() {
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      if (!host) return;
      world.style.transform = `translate(${tx}px,${ty}px) scale(${z})`;
      g.setAttribute('transform', `translate(${tx} ${ty}) scale(${z})`);
      tileUp(); draw();
    });
  }
  function zoom(f, cx, cy) {
    const n = Math.min(40, Math.max(0.05, z * f));
    tx = cx - (cx - tx) * n / z; ty = cy - (cy - ty) * n / z; z = n; move();
  }
  function fit() {
    if (!sheet || !host.clientWidth) return;
    z = Math.min(host.clientWidth / sheet.w, host.clientHeight / sheet.h) * 0.97;
    tx = (host.clientWidth - sheet.w * z) / 2; ty = (host.clientHeight - sheet.h * z) / 2; move();
  }

  // ---- marks ----
  const line = (p) => p.map((q, i) => (i ? 'L' : 'M') + q[0] + ' ' + q[1]).join('');
  const box = (p) => [Math.min(p[0][0], p[1][0]), Math.min(p[0][1], p[1][1]), Math.max(p[0][0], p[1][0]), Math.max(p[0][1], p[1][1])];
  function cloud(p) {
    const [l, t, r, b] = box(p), side = (x0, y0, x1, y1) => {
      const len = Math.hypot(x1 - x0, y1 - y0), n = Math.max(1, Math.round(len / 13)), rad = len / n / 1.7;
      let d = '';
      for (let i = 1; i <= n; i++) d += `A${rad} ${rad} 0 0 1 ${x0 + (x1 - x0) * i / n} ${y0 + (y1 - y0) * i / n}`;
      return d;
    };
    return `M${l} ${t}` + side(l, t, r, t) + side(r, t, r, b) + side(r, b, l, b) + side(l, b, l, t);
  }
  function head(a, b, s) {
    const u = Math.atan2(b[1] - a[1], b[0] - a[0]), w = (o) => (b[0] - s * Math.cos(u + o)) + ' ' + (b[1] - s * Math.sin(u + o));
    return `M${b[0]} ${b[1]}L${w(0.4)}L${w(-0.4)}Z`;
  }
  // On paper 14 points; larger when zoomed out, so words can still be read.
  const type = () => Math.min(42, Math.max(14, 8 / z));
  function label(parent, text, x, y, m, anchor) {
    const size = type(), n = el('g', {}, parent), back = el('rect', { fill: '#fff', 'fill-opacity': 0.9, rx: 2 }, n);
    const rows = text.split('\n').flatMap((r) => r.match(/.{1,48}(\s|$)|\S{48}/g) || ['']);
    rows.forEach((row, i) => { const t = el('text', { x, y: y + size * (1 + i * 1.25), 'font-size': size, fill: m.color, 'text-anchor': anchor, 'font-family': 'Arial, sans-serif', 'font-weight': 600 }, n); t.textContent = row; });
    const wide = Math.max(8, ...[...n.querySelectorAll('text')].map((t) => t.getComputedTextLength())), tall = size * (rows.length * 1.25 + 0.15);
    const left = anchor === 'middle' ? x - wide / 2 : x;
    for (const [k, v] of Object.entries({ x: left - 3, y: y - 2, width: wide + 6, height: tall + 4 })) back.setAttribute(k, v);
    return { n, back, l: left - 3, t: y - 2, r: left + wide + 3, b: y + tall + 2 };
  }
  function paint(m, parent) {
    const n = el('g', { 'data-mark': m.id || '', class: 'sh-mark' }, parent), p = m.points, c = m.color, w = Math.max(m.width, 1.6 / z);
    const stroke = { fill: 'none', stroke: c, 'stroke-width': w, 'stroke-linejoin': 'round', 'stroke-linecap': 'round' };
    let d = '';
    if (m.kind === 'pen') el('path', { ...stroke, d: d = line(p) }, n);
    if (m.kind === 'highlight') el('path', { ...stroke, d: d = line(p), 'stroke-opacity': 0.38, 'stroke-linecap': 'butt' }, n);
    if (m.kind === 'cloud') { el('path', { ...stroke, d: d = cloud(p) }, n); if (m.text) label(n, m.text, box(p)[0], box(p)[3] + 9, m, 'start'); }
    if (m.kind === 'arrow') { d = line(p); el('path', { ...stroke, d }, n); el('path', { d: head(p[0], p[1], 6 + w * 2.5), fill: c }, n); if (m.text) label(n, m.text, p[0][0] + 5, p[0][1] + 5, m, 'start'); }
    if (m.kind === 'dimension') {
      const u = Math.atan2(p[1][1] - p[0][1], p[1][0] - p[0][0]), k = 5, tick = (q) => `M${q[0] - k * Math.cos(u + 0.8)} ${q[1] - k * Math.sin(u + 0.8)}L${q[0] + k * Math.cos(u + 0.8)} ${q[1] + k * Math.sin(u + 0.8)}`;
      d = line(p); el('path', { ...stroke, d: d + tick(p[0]) + tick(p[1]) }, n);
      const says = [m.label, m.text].filter(Boolean).join('  ');
      if (says) label(n, says, (p[0][0] + p[1][0]) / 2, (p[0][1] + p[1][1]) / 2 - type() / 2, m, 'middle');
    }
    if (m.kind === 'text') {
      const b = label(n, m.text || '…', p[0][0], p[0][1], m, 'start');
      for (const [k, v] of Object.entries({ stroke: c, 'stroke-width': w * 0.6 })) b.back.setAttribute(k, v);
      if (p[1]) { const q = p[1], from = [Math.max(b.l, Math.min(b.r, q[0])), Math.max(b.t, Math.min(b.b, q[1]))]; const a = el('g', {}, n); el('path', { ...stroke, d: line([from, q]) }, a); el('path', { d: head(from, q, 6 + w * 2), fill: c }, a); }
    }
    // Easy to catch with the pointer, at any zoom.
    if (d) el('path', { d, fill: 'none', stroke: 'transparent', 'stroke-width': Math.max(w, 12 / z), 'pointer-events': 'stroke' }, n);
    return n;
  }
  function draw() {
    if (!g) return;
    g.replaceChildren();
    if (tool === 'area' || tool === 'line') for (const v of views) {
      const [l, t, r, b] = v.rect;
      el('rect', { x: l, y: t, width: r - l, height: b - t, fill: '#2f6fed', 'fill-opacity': 0.05, stroke: '#2f6fed', 'stroke-width': 1.5 / z, 'stroke-dasharray': `${6 / z} ${4 / z}` }, g);
      const n = el('text', { x: l + 5 / z, y: t + 15 / z, 'font-size': 12 / z, fill: '#2457c5', 'font-family': 'Arial, sans-serif' }, g); n.textContent = v.says;
    }
    const now = Date.now();
    for (let m of marks) {
      if (drag && drag.m && drag.m.id === m.id) m = { ...m, points: drag.points };
      const n = paint(m, g), title = el('title', {}, n);
      title.textContent = m.by;
      const fresh = (known.get(m.id + ':' + m.rev) || 0) - now;
      const frame = (cls) => { const b = n.getBBox(), o = 4 / z; return el('rect', { x: b.x - o, y: b.y - o, width: b.width + 2 * o, height: b.height + 2 * o, class: cls, 'stroke-width': 1.5 / z, 'stroke-dasharray': cls === 'sh-picked' ? `${5 / z} ${3 / z}` : 'none' }, g); };
      if (fresh > 0) {
        frame('sh-new');
        const b = n.getBBox(), t = el('text', { x: b.x, y: b.y - 8 / z, 'font-size': 12 / z, class: 'sh-who' }, g); t.textContent = m.news;
        setTimeout(move, fresh + 30);
      }
      if (m.id === picked) {
        frame('sh-picked');
        if (m.can && !['pen', 'highlight'].includes(m.kind)) m.points.forEach((q, i) => el('circle', { cx: q[0], cy: q[1], r: 5 / z, class: 'sh-grip', 'stroke-width': 1.5 / z, 'data-grip': i }, g));
      }
    }
    if (draft) paint(draft, g);
  }

  // ---- pointer ----
  const kindOf = { pen: 1.5, highlight: 12, cloud: 1.5, arrow: 1.5, text: 1.5, dimension: 1.2 };
  function down(e) {
    if (!sheet || drag) return;
    host.focus({ preventScroll: true });
    if (e.button === 1 || e.button === 2 || (e.button === 0 && e.shiftKey)) return start(e, { pan: [e.clientX - tx, e.clientY - ty] });
    if (e.button !== 0) return;
    const p = at(e);
    if (tool === 'select') {
      const grip = e.target.getAttribute && e.target.getAttribute('data-grip');
      if (grip !== null && grip !== '') { const m = marks.find((m) => m.id === picked); if (m) return start(e, { m, grip: +grip, from: p, points: m.points }); }
      const n = e.target.closest && e.target.closest('[data-mark]'), m = n && marks.find((m) => m.id === n.getAttribute('data-mark'));
      picked = m ? m.id : null; send({ t: 'pick', id: picked }); draw();
      return start(e, m && m.can ? { m, from: p, points: m.points } : { pan: [e.clientX - tx, e.clientY - ty] });
    }
    const free = tool === 'pen' || tool === 'highlight';
    draft = { kind: { area: 'cloud', line: 'dimension' }[tool] || tool, points: free ? [p] : [p, p], text: '', color: tool === 'highlight' ? '#fdd835' : tool === 'area' || tool === 'line' ? '#2f6fed' : color, width: kindOf[tool] || 1.5 };
    start(e, { free, from: p });
  }
  function start(e, d) { drag = d; drag.pid = e.pointerId; e.preventDefault(); host.classList.toggle('panning', !!d.pan); }
  function moved(e) {
    if (!drag || e.pointerId !== drag.pid) return;
    e.preventDefault();
    if (drag.pan) { tx = e.clientX - drag.pan[0]; ty = e.clientY - drag.pan[1]; return move(); }
    const p = at(e);
    if (drag.m) {
      const dx = p[0] - drag.from[0], dy = p[1] - drag.from[1];
      if (!drag.going && Math.hypot(dx, dy) * z < 3) return;
      drag.going = true;
      drag.points = drag.grip === undefined ? drag.m.points.map((q) => [r2(q[0] + dx), r2(q[1] + dy)]) : drag.m.points.map((q, i) => i === drag.grip ? p : q);
      return move();
    }
    if (drag.free) {
      if (far(draft.points[draft.points.length - 1], p) * z >= 1.5 && draft.points.length < MAX_POINTS) draft.points.push(p);
    } else {
      let q = p;
      // Alt lets go of square lines.
      if (['dimension', 'arrow'].includes(draft.kind) && !e.altKey) { const a = drag.from, w = Math.abs(p[0] - a[0]), h = Math.abs(p[1] - a[1]); if (h < w * 0.05) q = [p[0], a[1]]; else if (w < h * 0.05) q = [a[0], p[1]]; }
      draft.points = [drag.from, q];
      if (tool === 'dimension' && Date.now() - sentAt > 40) { sentAt = Date.now(); send({ t: 'measure', points: draft.points }); }
      draft.label = tool === 'dimension' ? words : '';
    }
    move();
  }
  function up(e) {
    if (!drag || e.pointerId !== drag.pid) return;
    const d = drag; host.classList.remove('panning');
    if (d.pan) { drag = null; return; }
    if (e.type === 'pointercancel') { drag = null; draft = null; return draw(); }
    if (d.m) {
      drag = null;
      if (d.going) { marks = marks.map((m) => m.id === d.m.id ? { ...m, points: d.points } : m); send({ t: 'move', page: sheet.page, id: d.m.id, points: d.points }); }
      return draw();
    }
    let p = draft.points; drag = null; draft = null; words = '';
    const long = d.free ? p.length > 1 : far(p[0], p[1]) * z > 5;
    if (tool === 'text') p = long ? [p[1], p[0]] : [p[0]];
    else if (!long) return draw();
    send({ t: 'draw', page: sheet.page, tool, points: p, width: kindOf[tool] || 1.5 });
    draw();
  }
  function key(e) {
    const k = e.key.toLowerCase(), ctrl = e.ctrlKey || e.metaKey;
    const say = ctrl && k === 'z' ? (e.shiftKey ? 'redo' : 'undo') : ctrl && k === 'y' ? 'redo' : k === 'delete' || k === 'backspace' ? 'remove' : k === 'escape' ? 'escape' : null;
    if (say === 'escape') { drag = null; draft = null; draw(); }
    if (say) { e.preventDefault(); e.stopPropagation(); return send({ t: 'key', key: say }); }
    if (!ctrl && k === 'f') fit();
  }

  return {
    // Calls can arrive out of order: one that sets something is dropped
    // when a later one has already set it.
    take(call, turn, args) {
      if (['page', 'marks', 'views', 'tool', 'pick'].includes(call)) { if (turn < (latest[call] || 0)) return; latest[call] = turn; }
      this[call](...args);
    },
    open(id, to) {
      send = to; host = document.getElementById(id); host.replaceChildren();
      tiles = new Map(); asked = 0; sheet = null; marks = []; known = new Map(); picked = null; draft = drag = null; given = null; latest = {};
      world = document.createElement('div'); world.className = 'sh-world'; host.appendChild(world);
      svg = el('svg', { class: 'sh-over' }, host); g = el('g', {}, svg);
      host.addEventListener('pointerdown', down);
      host.addEventListener('keydown', key);
      host.addEventListener('contextmenu', (e) => e.preventDefault());
      host.addEventListener('wheel', (e) => { e.preventDefault(); const b = host.getBoundingClientRect(); zoom(Math.exp(-Math.max(-120, Math.min(120, e.deltaMode ? e.deltaY * 40 : e.deltaY)) * 0.002), e.clientX - b.left, e.clientY - b.top); }, { passive: false });
      // On the window: the webview loses moves over an SVG's children.
      const here = host, on = (n, f) => { const h = (e) => { if (!here.isConnected) return window.removeEventListener(n, h, true); f(e); }; window.addEventListener(n, h, true); };
      on('pointermove', moved); on('pointerup', up); on('pointercancel', up);
      new ResizeObserver(() => move()).observe(host);
      send({ t: 'ready' });
    },
    page(s) { sheet = s; world.replaceChildren(); world.style.width = s.w + 'px'; world.style.height = s.h + 'px'; tiles = new Map(); asked = 0; marks = []; known = new Map(); primed = false; draft = drag = null; if (given) this.marks(...given); fit(); },
    // `loaded`: these are the page's marks, not just this person's own.
    marks(page, list, loaded) {
      given = [page, list, loaded];
      if (!sheet || page !== sheet.page) return;
      const till = Date.now() + 4000, old = known;
      known = new Map(list.map((m) => { const k = m.id + ':' + m.rev; return [k, old.has(k) ? old.get(k) : primed && m.news ? till : 0]; }));
      primed = primed || loaded;
      marks = list; draw();
    },
    views(v) { views = v; draw(); },
    tool(t, c) { tool = t; color = c; host.dataset.tool = t; draw(); },
    pick(id) { picked = id; draw(); },
    says(w) { words = w; if (draft && draft.kind === 'dimension') { draft.label = w; draw(); } },
    show(id) {
      const m = marks.find((m) => m.id === id); if (!m) return;
      const xs = m.points.map((p) => p[0]), ys = m.points.map((p) => p[1]);
      const w = Math.max(...xs) - Math.min(...xs), h = Math.max(...ys) - Math.min(...ys);
      z = Math.min(2.5, Math.max(z, 1), host.clientWidth / (w + 80), host.clientHeight / (h + 80));
      tx = host.clientWidth / 2 - (Math.min(...xs) + w / 2) * z; ty = host.clientHeight / 2 - (Math.min(...ys) + h / 2) * z;
      picked = id; move();
    },
    zoom(f) { zoom(f, host.clientWidth / 2, host.clientHeight / 2); }, fit, tile,
  };
})();
