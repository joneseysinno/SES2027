// The drawing view (ADR 0020): clicks and grip drags on the plan, turned
// into messages for Rust. The plan SVG is in paper inches; its root says how
// to get back to world feet (data-ox, data-oy, data-bx0, data-by1,
// data-scale). Listeners sit on the document so they survive re-renders.
(function () {
  if (window.sesDraw && window.sesDraw.installed) return;
  var D = (window.sesDraw = window.sesDraw || {});
  D.installed = true;
  D.send = D.send || function () {};

  function host() { return document.getElementById('draw-host'); }
  function svg() { var h = host(); return h && h.querySelector('svg.ses-draw'); }
  // Client px to world ft.
  function world(cx, cy) {
    var s = svg();
    var pt = s.createSVGPoint();
    pt.x = cx; pt.y = cy;
    var p = pt.matrixTransform(s.getScreenCTM().inverse());
    var n = function (k) { return parseFloat(s.getAttribute(k)); };
    return [n('data-bx0') + (p.x - n('data-ox')) * n('data-scale'),
            n('data-by1') - (p.y - n('data-oy')) * n('data-scale'), p.x, p.y];
  }
  function ftIn(ft) {
    var inch = Math.round(ft * 12 * 2) / 2;
    var f = Math.floor(inch / 12), i = inch - f * 12;
    return f + "'-" + (i % 1 ? i.toFixed(1) : i) + '"';
  }

  // Pan and zoom by the viewBox; kept across re-renders of the same storey.
  D.vb = null;
  D.vbKey = '';
  function keyOf(s) { return s.getAttribute('data-bx0') + '/' + s.getAttribute('data-by1'); }
  function apply() {
    var s = svg();
    if (!s) return;
    var k = keyOf(s);
    if (!s.hasAttribute('data-vb0')) s.setAttribute('data-vb0', s.getAttribute('viewBox'));
    if (D.vb && D.vbKey === k) s.setAttribute('viewBox', D.vb.join(' '));
    else { D.vb = s.getAttribute('viewBox').split(/\s+/).map(Number); D.vbKey = k; }
  }
  var watched = null;
  setInterval(function () {
    var h = host();
    if (h && h !== watched) { watched = h; new MutationObserver(apply).observe(h, { childList: true }); apply(); }
  }, 300);
  D.home = function () {
    var s = svg();
    if (!s) return;
    s.setAttribute('viewBox', s.getAttribute('data-vb0'));
    D.vb = s.getAttribute('viewBox').split(/\s+/).map(Number);
  };
  document.addEventListener('dblclick', function (e) {
    var h = host();
    if (h && h.contains(e.target) && !e.target.closest('[data-node]')) D.home();
  });
  document.addEventListener('wheel', function (e) {
    var h = host(); var s = svg();
    if (!h || !s || !h.contains(e.target)) return;
    e.preventDefault();
    var w = world(e.clientX, e.clientY);
    var f = Math.exp(e.deltaY * 0.0015);
    var vb = D.vb;
    var nw = Math.min(Math.max(vb[2] * f, 1), 400), nh = vb[3] * (nw / vb[2]);
    vb[0] = w[2] - (w[2] - vb[0]) * (nw / vb[2]);
    vb[1] = w[3] - (w[3] - vb[1]) * (nh / vb[3]);
    vb[2] = nw; vb[3] = nh;
    s.setAttribute('viewBox', vb.join(' '));
  }, { passive: false });

  // The node under the pointer, or the nearest within a few pixels (lines
  // are thin).
  function nodeNear(cx, cy) {
    var at = function (x, y) {
      var el = document.elementFromPoint(x, y);
      var g = el && host().contains(el) && el.closest('[data-node]');
      return g ? g.getAttribute('data-node') : '';
    };
    // Rings outwards: dashed lines have gaps, so look in two dimensions.
    var hit = at(cx, cy);
    for (var r = 1; !hit && r <= 10; r++) {
      for (var d = -r; !hit && d <= r; d += 2) {
        hit = at(cx + d, cy - r) || at(cx + d, cy + r) || at(cx - r, cy + d) || at(cx + r, cy + d);
      }
    }
    return hit;
  }

  D.nodeNear = nodeNear;
  var drag = null;
  var pan = null;
  document.addEventListener('pointerdown', function (e) {
    var h = host();
    if (!h || !h.contains(e.target)) return;
    var g = e.target.closest('.grip');
    if (!g) {
      // Drag on the paper pans (any button); a click still selects.
      pan = { sx: e.clientX, sy: e.clientY, vb: D.vb ? D.vb.slice() : null, moved: false };
      return;
    }
    if (e.button !== 0) return;
    var label = document.createElementNS('http://www.w3.org/2000/svg', 'text');
    label.setAttribute('font-size', '0.16');
    label.setAttribute('fill', '#2b6cb0');
    svg().appendChild(label);
    drag = { el: g, axis: +g.getAttribute('data-axis'), origin: +g.getAttribute('data-origin'),
             part: g.getAttribute('data-part'), key: g.getAttribute('data-key'), label: label, value: null };
    e.preventDefault();
  });
  document.addEventListener('pointermove', function (e) {
    if (pan && pan.vb) {
      var s = svg();
      var dx = e.clientX - pan.sx, dy = e.clientY - pan.sy;
      if (!pan.moved && Math.abs(dx) + Math.abs(dy) < 5) return;
      pan.moved = true;
      var m = s.getScreenCTM();
      D.vb[0] = pan.vb[0] - dx / m.a;
      D.vb[1] = pan.vb[1] - dy / m.d;
      s.setAttribute('viewBox', D.vb.join(' '));
      return;
    }
    if (!drag) return;
    var w = world(e.clientX, e.clientY);
    var v = Math.round((w[drag.axis] - drag.origin) * 24) / 24; // to the half inch
    drag.value = v;
    if (drag.axis === 0) drag.el.setAttribute('cx', w[2]); else drag.el.setAttribute('cy', w[3]);
    drag.label.setAttribute('x', w[2] + 0.15);
    drag.label.setAttribute('y', w[3] - 0.15);
    drag.label.textContent = drag.key + ' ' + ftIn(v);
  });
  document.addEventListener('pointerup', function () {
    if (pan) {
      if (pan.moved) { D.justDragged = true; setTimeout(function () { D.justDragged = false; }, 50); }
      pan = null;
    }
    if (!drag) return;
    var d = drag;
    drag = null;
    d.label.remove();
    if (d.value !== null && d.value > 0) D.send({ t: 'grip', part: d.part, key: d.key, value: d.value });
    D.justDragged = true;
    setTimeout(function () { D.justDragged = false; }, 50);
  });
  document.addEventListener('click', function (e) {
    var h = host();
    if (!h || !h.contains(e.target) || D.justDragged) return;
    if (e.target.closest('.grip')) return;
    var w = world(e.clientX, e.clientY);
    D.send({ t: 'click', id: nodeNear(e.clientX, e.clientY), x: w[0], y: w[1] });
  });
})();
