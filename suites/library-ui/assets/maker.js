// The board a symbol is drawn on. `sheet.js` paints it, so it looks here as
// it will on a sheet. Every place is in points from the symbol's anchor;
// what a drag does to the definition is Rust's (maker.rs).
window.sesMaker = (() => {
  const NS = 'http://www.w3.org/2000/svg';
  let host, svg, send = () => {}, now = null, z = 1, cx = 0, cy = 0, drag = null, latest = 0, fitted = false;
  const el = (n, a, p) => { const e = document.createElementNS(NS, n); for (const k in a) e.setAttribute(k, a[k]); p.appendChild(e); return e; };
  const at = (e) => { const b = host.getBoundingClientRect(); return [(e.clientX - b.left - b.width / 2) / z + cx, (e.clientY - b.top - b.height / 2) / z + cy]; };
  // To whole points of paper, or whole inches of building.
  const snap = (v, by) => Math.round(v / by) * by;
  // The part of a mark that a view has to show.
  function reach(m) {
    // Room for a few feet at 1/4" while there is nothing to go by.
    const o = m.sketch && m.sketch.parts.length ? 20 : 70;
    let b = [-o, -o, o, o];
    const take = (x, y) => { b = [Math.min(b[0], x), Math.min(b[1], y), Math.max(b[2], x), Math.max(b[3], y)]; };
    for (const q of m.points) take(...q);
    for (const p of m.sketch ? m.sketch.parts : []) {
      if (p.line) p.line.points.forEach((q) => take(...q));
      if (p.circle) { const { at: [x, y], r } = p.circle; take(x - r, y - r); take(x + r, y + r); }
      if (p.words) { const { at: [x, y], rows, size } = p.words, w = Math.max(0, ...rows.map((r) => r.length)) * size * 0.32; take(x - w, y - size * rows.length); take(x + w, y + size * rows.length); }
    }
    return b;
  }
  function fit() {
    if (!now || !host.clientWidth) return;
    const b = reach(now.mark);
    z = Math.min(6, host.clientWidth / (b[2] - b[0]) * 0.7, host.clientHeight / (b[3] - b[1]) * 0.7);
    cx = (b[0] + b[2]) / 2; cy = (b[1] + b[3]) / 2; fitted = true;
  }
  function draw() {
    if (!now || !host.clientWidth) return;
    if (!fitted) fit();
    svg.replaceChildren();
    const w = host.clientWidth / z, h = host.clientHeight / z, l = cx - w / 2, t = cy - h / 2;
    svg.setAttribute('viewBox', `${l} ${t} ${w} ${h}`);
    // One square is a foot, or as many as can be told apart.
    let step = now.ft; while (step * z < 9) step *= 5;
    let d = '';
    for (let x = Math.ceil(l / step) * step; x < l + w; x += step) d += `M${x} ${t}V${t + h}`;
    for (let y = Math.ceil(t / step) * step; y < t + h; y += step) d += `M${l} ${y}H${l + w}`;
    el('path', { d, stroke: '#2f6fed', 'stroke-opacity': 0.14, 'stroke-width': 1 / z }, svg);
    el('path', { d: `M${-9 / z} 0H${9 / z}M0 ${-9 / z}V${9 / z}`, stroke: '#2f6fed', 'stroke-width': 1.5 / z }, svg);
    const n = window.sesSheet.sample(svg, now.mark, z);
    const box = n.querySelector(`[data-part="${now.part}"]`);
    if (box) { const b = box.getBBox(), o = 5 / z; el('rect', { x: b.x - o, y: b.y - o, width: b.width + 2 * o, height: b.height + 2 * o, class: 'sh-picked', 'stroke-width': 1.5 / z, 'stroke-dasharray': `${5 / z} ${3 / z}` }, svg); }
    if (now.tip) el('circle', { cx: now.tip, cy: 0, r: 5 / z, fill: 'none', stroke: '#7c3aed', 'stroke-width': 1.5 / z }, svg);
    if (now.tool === 'select') for (const q of now.grips) el('circle', { cx: q.at[0], cy: q.at[1], r: 5 / z, class: 'sh-grip', 'stroke-width': 1.5 / z, 'data-point': q.point }, svg);
    if (drag && drag.to) {
      const [a, b] = [drag.from, drag.to], ink = { fill: 'none', stroke: '#2f6fed', 'stroke-width': 1.5 / z };
      if (now.tool === 'box') el('rect', { ...ink, x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), width: Math.abs(a[0] - b[0]), height: Math.abs(a[1] - b[1]) }, svg);
      else if (now.tool === 'circle') el('circle', { ...ink, cx: a[0], cy: a[1], r: Math.hypot(a[0] - b[0], a[1] - b[1]) }, svg);
      else el('path', { ...ink, d: `M${a[0]} ${a[1]}L${b[0]} ${b[1]}` }, svg);
    }
  }
  const near = (e) => at(e).map((v) => snap(v, now.snap));
  function down(e) {
    if (!now || drag || e.button !== 0) return;
    e.preventDefault(); host.focus({ preventScroll: true });
    if (now.tool !== 'select') { drag = { id: e.pointerId, from: near(e) }; return; }
    const point = e.target.getAttribute('data-point'), n = e.target.closest('[data-part]');
    if (point !== null) drag = { id: e.pointerId, part: now.part, point: +point, from: at(e) };
    else {
      const part = n ? +n.getAttribute('data-part') : null;
      send({ t: 'pick', part });
      if (n) drag = { id: e.pointerId, part, point: null, from: at(e) };
    }
  }
  function moved(e) {
    if (!drag || e.pointerId !== drag.id) return;
    e.preventDefault();
    if (drag.part === undefined) { drag.to = near(e); return draw(); }
    const p = at(e), by = [snap(p[0] - drag.from[0], now.snap), snap(p[1] - drag.from[1], now.snap)];
    if (drag.by ? by[0] === drag.by[0] && by[1] === drag.by[1] : !by[0] && !by[1]) return;
    drag.by = by; send({ t: 'drag', part: drag.part, point: drag.point, by });
  }
  function up(e) {
    if (!drag || e.pointerId !== drag.id) return;
    const d = drag; drag = null;
    if (d.part !== undefined) send({ t: 'drop' });
    else if (e.type !== 'pointercancel' && (d.to && Math.hypot(d.to[0] - d.from[0], d.to[1] - d.from[1]) > 0 || now.tool === 'words')) send({ t: 'new', tool: now.tool, from: d.from, to: d.to || d.from });
    draw();
  }
  return {
    open(id, to) {
      host = document.getElementById(id); send = to; now = null; drag = null; latest = 0; fitted = false;
      host.replaceChildren(); svg = document.createElementNS(NS, 'svg'); svg.setAttribute('class', 'sh-over'); host.appendChild(svg);
      host.addEventListener('pointerdown', down);
      const here = host, on = (n, f) => { const h = (e) => { if (!here.isConnected) return window.removeEventListener(n, h, true); f(e); }; window.addEventListener(n, h, true); };
      on('pointermove', moved); on('pointerup', up); on('pointercancel', up);
      host.addEventListener('keydown', (e) => { if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); send({ t: 'remove' }); } });
      new ResizeObserver(() => draw()).observe(host);
      send({ t: 'ready' });
    },
    show(turn, state) { if (turn < latest) return; latest = turn; if (now && now.ft !== state.ft) fitted = false; now = state; draw(); },
    fit() { fitted = false; draw(); },
    // The same symbol on two sheets, at one zoom: what is paper size matches.
    prints(id, marks) {
      const all = marks.map((m, i) => [document.getElementById(id + '-' + i), reach(m), m]);
      if (all.some(([h]) => !h)) return;
      const k = Math.min(1.33, ...all.map(([h, b]) => Math.min(h.clientWidth / (b[2] - b[0]), h.clientHeight / (b[3] - b[1])) * 0.9));
      for (const [h, b, m] of all) {
        const s = document.createElementNS(NS, 'svg'), w = h.clientWidth, t = h.clientHeight;
        h.replaceChildren(s);
        for (const [n, v] of Object.entries({ viewBox: `${(b[0] + b[2] - w / k) / 2} ${(b[1] + b[3] - t / k) / 2} ${w / k} ${t / k}`, width: w, height: t })) s.setAttribute(n, v);
        window.sesSheet.sample(s, m, k);
      }
    },
  };
})();
