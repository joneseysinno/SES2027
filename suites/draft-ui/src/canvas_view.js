// The node editor canvas (ADR 0019): pan, zoom, drag to move, wire to link,
// double-click / Tab to go in. The SVG is drawn in Rust and replaced on each
// render; this file only turns pointer gestures into messages for Rust.
// Listeners sit on the document, so they survive the SVG being replaced.
(function () {
  if (window.sesNE && window.sesNE.installed) return;
  var NE = (window.sesNE = window.sesNE || {});
  NE.installed = true;
  NE.view = { tx: 20, ty: 20, k: 0.8 };
  NE.lastPick = '';
  NE.send = NE.send || function () {};

  function host() { return document.getElementById('ne-host'); }
  function root() { var h = host(); return h && h.querySelector('#ne-root'); }
  function apply() {
    var r = root();
    if (r) r.setAttribute('transform', 'translate(' + NE.view.tx + ' ' + NE.view.ty + ') scale(' + NE.view.k + ')');
  }
  NE.apply = apply;
  // Client px to canvas units.
  function toCanvas(cx, cy) {
    var h = host().getBoundingClientRect();
    return [(cx - h.left - NE.view.tx) / NE.view.k, (cy - h.top - NE.view.ty) / NE.view.k];
  }
  NE.home = function () {
    var r = root(), h = host();
    if (!r || !h) return;
    // Nodes and regions only: the band lines run far off both sides.
    var b = null;
    r.querySelectorAll('.ne-node, .ne-region').forEach(function (el) {
      var x = el.getBBox();
      if (!b) b = { x: x.x, y: x.y, x2: x.x + x.width, y2: x.y + x.height };
      else { b.x = Math.min(b.x, x.x); b.y = Math.min(b.y, x.y); b.x2 = Math.max(b.x2, x.x + x.width); b.y2 = Math.max(b.y2, x.y + x.height); }
    });
    if (!b) return;
    b.width = b.x2 - b.x; b.height = b.y2 - b.y;
    var W = h.clientWidth, H = h.clientHeight;
    if (b.width < 1 || b.height < 1) return;
    var k = Math.min((W - 40) / b.width, (H - 40) / b.height, 1.4);
    NE.view.k = k;
    NE.view.tx = (W - b.width * k) / 2 - b.x * k;
    NE.view.ty = (H - b.height * k) / 2 - b.y * k;
    apply();
  };

  // Re-apply pan and zoom whenever Rust replaces the SVG.
  var watched = null;
  function watch() {
    var h = host();
    if (h && h !== watched) {
      watched = h;
      new MutationObserver(apply).observe(h, { childList: true });
      apply();
    }
  }
  setInterval(watch, 300);
  watch();

  var drag = null; // {mode: 'pan'|'move'|'wire'|'region', ...}
  var TOL = 4;

  document.addEventListener('pointerdown', function (e) {
    var h = host();
    if (!h || !h.contains(e.target) || e.button !== 0) return;
    h.focus();
    var sock = e.target.closest('.sock');
    var node = e.target.closest('.ne-node');
    var region = e.target.closest('.ne-region');
    if (sock && sock.getAttribute('data-out') === '1') {
      var c = sock.querySelector('circle:last-child');
      var x0 = +c.getAttribute('cx'), y0 = +c.getAttribute('cy');
      var p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      p.setAttribute('fill', 'none');
      p.setAttribute('stroke', '#ffd23f');
      p.setAttribute('stroke-width', '2.4');
      p.setAttribute('stroke-dasharray', '6 4');
      p.setAttribute('pointer-events', 'none');
      root().appendChild(p);
      drag = { mode: 'wire', from: [sock.getAttribute('data-node'), sock.getAttribute('data-sock')], x0: x0, y0: y0, path: p };
    } else if (node) {
      drag = { mode: 'move', id: node.getAttribute('data-node'), el: node, sx: e.clientX, sy: e.clientY, moved: false };
    } else {
      drag = { mode: 'pan', sx: e.clientX, sy: e.clientY, tx: NE.view.tx, ty: NE.view.ty, moved: false,
               region: region ? region.getAttribute('data-region') : null };
    }
    e.preventDefault();
  });

  document.addEventListener('pointermove', function (e) {
    if (!drag) return;
    if (drag.mode === 'wire') {
      var q = toCanvas(e.clientX, e.clientY);
      var dx = Math.max(Math.abs(q[0] - drag.x0) * 0.5, 40);
      drag.path.setAttribute('d', 'M' + drag.x0 + ' ' + drag.y0 + 'C' + (drag.x0 + dx) + ' ' + drag.y0 + ' ' + (q[0] - dx) + ' ' + q[1] + ' ' + q[0] + ' ' + q[1]);
      return;
    }
    var mx = e.clientX - drag.sx, my = e.clientY - drag.sy;
    if (!drag.moved && Math.abs(mx) + Math.abs(my) < TOL) return;
    drag.moved = true;
    if (drag.mode === 'move') {
      drag.el.setAttribute('transform', 'translate(' + mx / NE.view.k + ' ' + my / NE.view.k + ')');
    } else {
      NE.view.tx = drag.tx + mx;
      NE.view.ty = drag.ty + my;
      apply();
    }
  });

  document.addEventListener('pointerup', function (e) {
    if (!drag) return;
    var d = drag;
    drag = null;
    if (d.mode === 'wire') {
      d.path.remove();
      var at = document.elementFromPoint(e.clientX, e.clientY);
      if (!at || !host().contains(at)) return;
      var s = at.closest('.sock'), n = at.closest('.ne-node');
      if (s) NE.send({ t: 'wire', from: d.from, to: [s.getAttribute('data-node'), s.getAttribute('data-sock')] });
      else if (n) NE.send({ t: 'wire', from: d.from, to: [n.getAttribute('data-node'), ''] });
      return;
    }
    if (d.mode === 'move') {
      if (d.moved) {
        NE.send({ t: 'move', id: d.id, dx: (e.clientX - d.sx) / NE.view.k, dy: (e.clientY - d.sy) / NE.view.k });
      } else {
        NE.lastPick = d.id;
        NE.send({ t: 'pick', id: d.id });
      }
      return;
    }
    if (!d.moved && d.region) NE.send({ t: 'region', id: d.region });
  });

  document.addEventListener('dblclick', function (e) {
    var h = host();
    if (!h || !h.contains(e.target)) return;
    var n = e.target.closest('.ne-node');
    if (n) NE.send({ t: 'enter', id: n.getAttribute('data-node') });
  });

  document.addEventListener('keydown', function (e) {
    var h = host();
    if (!h || document.activeElement !== h) return;
    if (e.key === 'Tab') {
      e.preventDefault();
      if (e.shiftKey) NE.send({ t: 'up' });
      else if (NE.lastPick) NE.send({ t: 'enter', id: NE.lastPick });
    } else if (e.key === 'Home' || e.key === 'f') {
      NE.home();
    }
  });

  document.addEventListener('wheel', function (e) {
    var h = host();
    if (!h || !h.contains(e.target)) return;
    e.preventDefault();
    var r = h.getBoundingClientRect();
    var px = e.clientX - r.left, py = e.clientY - r.top;
    var k0 = NE.view.k;
    var k = Math.min(3, Math.max(0.15, k0 * Math.exp(-e.deltaY * 0.0015)));
    NE.view.tx = px - (px - NE.view.tx) * (k / k0);
    NE.view.ty = py - (py - NE.view.ty) * (k / k0);
    NE.view.k = k;
    apply();
  }, { passive: false });
})();
