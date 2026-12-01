// The drafting suite's field view: point clouds sampled from the signed
// distance fields, drawn with plain WebGL (no library, works offline), and
// sections drawn as distance heat maps with offset contours.
//
// Rust talks to it through window.sesDraft:
//   setView(canvasId, view)       draw a ViewDto
//   highlight(canvasId, marks, patch)  focus some solids; patch = [[x,y,z],...]
//   drawSlice(canvasId, slice, focus)  draw a SliceDto on a 2D canvas
//   onPick = function(mark) {}    set by Rust; called when a solid is clicked
(function () {
  if (window.sesDraft) return;

  var PALETTE = {
    web: [0.18, 0.44, 0.93], cheek: [0.80, 0.33, 0.20], doubler: [0.92, 0.62, 0.16],
    stiffener: [0.30, 0.62, 0.42], tee: [0.47, 0.36, 0.78], flange: [0.47, 0.36, 0.78],
    fillet: [0.85, 0.10, 0.10], keep_out: [0.95, 0.20, 0.55], clear: [0.10, 0.70, 0.85],
    keep_in: [0.40, 0.75, 0.20]
  };
  var FALLBACK = [[0.36, 0.42, 0.55], [0.55, 0.45, 0.35], [0.35, 0.55, 0.55], [0.55, 0.40, 0.60]];

  function colorFor(solid, i) {
    var role = (solid.role || '').toLowerCase();
    for (var k in PALETTE) { if (role.indexOf(k) >= 0) return PALETTE[k]; }
    return FALLBACK[i % FALLBACK.length];
  }

  function b64(s) {
    var bin = atob(s), out = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  // --- tiny matrix helpers (column-major, like WebGL) ----------------------
  function persp(fov, aspect, near, far) {
    var f = 1 / Math.tan(fov / 2), nf = 1 / (near - far);
    return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0];
  }
  function mul(a, b) {
    var o = new Array(16);
    for (var c = 0; c < 4; c++) for (var r = 0; r < 4; r++) {
      var s = 0;
      for (var k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
      o[c * 4 + r] = s;
    }
    return o;
  }
  function lookAt(eye, at, up) {
    var z = norm(sub(eye, at)), x = norm(cross(up, z)), y = cross(z, x);
    return [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0,
      -dot(x, eye), -dot(y, eye), -dot(z, eye), 1];
  }
  function sub(a, b) { return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]; }
  function add(a, b) { return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]; }
  function scl(a, s) { return [a[0] * s, a[1] * s, a[2] * s]; }
  function dot(a, b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
  function cross(a, b) { return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]; }
  function norm(a) { var l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l]; }

  var VS = 'attribute vec3 p; attribute vec3 n; attribute vec3 c; attribute float f;' +
    'uniform mat4 m; uniform vec3 eye; uniform float size; uniform float dim; uniform float world;' +
    'varying vec3 vc; varying float va;' +
    'void main(){ gl_Position = m * vec4(p,1.0);' +
    ' vec3 l = normalize(eye - p); float d = abs(dot(normalize(n), l));' +
    ' float lit = 0.35 + 0.65 * d; float on = mix(dim, 1.0, f);' +
    ' vc = mix(vec3(0.86,0.88,0.92), c * lit, on); va = mix(0.18, 1.0, on);' +
    // Points cover their share of the surface at any zoom: a world-size
    // splat, never smaller than `size` pixels.
    // Ghosted (unfocused) points stay small and sit behind everything, so
    // they give context without hiding what was picked.
    ' if (on < 0.5) { gl_Position.z = gl_Position.w * 0.9999; gl_PointSize = size * 0.5; }' +
    ' else { gl_PointSize = clamp(world / gl_Position.w, size, 48.0); } }';
  var FS = 'precision mediump float; varying vec3 vc; varying float va;' +
    'void main(){ vec2 q = gl_PointCoord - 0.5; if (dot(q,q) > 0.25) discard; gl_FragColor = vec4(vc, va); }';

  function shader(gl, type, src) {
    var s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    return s;
  }

  var views = {};

  function setup(canvas) {
    var gl = canvas.getContext('webgl', { antialias: true, preserveDrawingBuffer: true });
    if (!gl) return null;
    var prog = gl.createProgram();
    gl.attachShader(prog, shader(gl, gl.VERTEX_SHADER, VS));
    gl.attachShader(prog, shader(gl, gl.FRAGMENT_SHADER, FS));
    gl.linkProgram(prog);
    var st = {
      canvas: canvas, gl: gl, prog: prog,
      buf: { p: gl.createBuffer(), n: gl.createBuffer(), c: gl.createBuffer(), f: gl.createBuffer() },
      patch: gl.createBuffer(), patchCount: 0,
      yaw: -0.6, pitch: 0.35, dist: 100, target: [0, 0, 0], count: 0,
      solids: [], ranges: [], pos: null, focus: null
    };
    bind(st);
    return st;
  }

  function bind(st) {
    var c = st.canvas, drag = null;
    c.addEventListener('contextmenu', function (e) { e.preventDefault(); });
    c.addEventListener('mousedown', function (e) {
      drag = { x: e.clientX, y: e.clientY, pan: e.button !== 0 || e.shiftKey, moved: false };
    });
    window.addEventListener('mouseup', function (e) {
      if (drag && !drag.moved && e.target === c) pick(st, e);
      drag = null;
    });
    window.addEventListener('mousemove', function (e) {
      if (!drag) return;
      var dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 2) drag.moved = true;
      drag.x = e.clientX; drag.y = e.clientY;
      if (drag.pan) {
        var b = basis(st), k = st.dist / c.clientHeight;
        st.target = add(st.target, add(scl(b.x, -dx * k), scl(b.y, dy * k)));
      } else {
        st.yaw -= dx * 0.008;
        st.pitch = Math.max(-1.5, Math.min(1.5, st.pitch + dy * 0.008));
      }
      draw(st);
    });
    c.addEventListener('wheel', function (e) {
      e.preventDefault();
      st.dist *= Math.exp(e.deltaY * 0.001);
      draw(st);
    }, { passive: false });
    if (window.ResizeObserver) new ResizeObserver(function () { draw(st); }).observe(c);
  }

  function basis(st) {
    // Z is up in the model (the bar's lift holes are at the top).
    var f = [Math.cos(st.pitch) * Math.cos(st.yaw), Math.cos(st.pitch) * Math.sin(st.yaw), Math.sin(st.pitch)];
    var x = norm(cross([0, 0, 1], f));
    var y = cross(f, x);
    return { f: f, x: x, y: y, eye: add(st.target, scl(f, st.dist)) };
  }

  function matrix(st) {
    var c = st.canvas, b = basis(st);
    var view = lookAt(b.eye, st.target, [0, 0, 1]);
    var proj = persp(0.7, Math.max(c.clientWidth, 1) / Math.max(c.clientHeight, 1), st.dist * 0.01, st.dist * 10);
    return { m: mul(proj, view), eye: b.eye };
  }

  function draw(st) {
    var gl = st.gl, c = st.canvas, dpr = window.devicePixelRatio || 1;
    var w = Math.round(c.clientWidth * dpr), h = Math.round(c.clientHeight * dpr);
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.97, 0.98, 0.99, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!st.count) return;
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(st.prog);
    var mt = matrix(st);
    gl.uniformMatrix4fv(gl.getUniformLocation(st.prog, 'm'), false, mt.m);
    gl.uniform3fv(gl.getUniformLocation(st.prog, 'eye'), mt.eye);
    gl.uniform1f(gl.getUniformLocation(st.prog, 'size'), 3.0 * dpr);
    gl.uniform1f(gl.getUniformLocation(st.prog, 'dim'), st.focus ? 0.0 : 1.0);
    // Splat size: spacing in model units times pixels per unit at depth 1.
    gl.uniform1f(gl.getUniformLocation(st.prog, 'world'), (st.spacing || 0) * 1.2 * h / (2 * Math.tan(0.35)));
    attr(st, 'p', st.buf.p, 3, gl.FLOAT, false);
    attr(st, 'n', st.buf.n, 3, gl.BYTE, true);
    attr(st, 'c', st.buf.c, 3, gl.FLOAT, false);
    attr(st, 'f', st.buf.f, 1, gl.FLOAT, false);
    gl.drawArrays(gl.POINTS, 0, st.count);
    if (st.patchCount) {
      // Contact patch on top, bright, big and not depth-tested.
      gl.disable(gl.DEPTH_TEST);
      attr(st, 'p', st.patch, 3, gl.FLOAT, false);
      gl.disableVertexAttribArray(gl.getAttribLocation(st.prog, 'n'));
      gl.vertexAttrib3f(gl.getAttribLocation(st.prog, 'n'), 0, 0, 1);
      gl.disableVertexAttribArray(gl.getAttribLocation(st.prog, 'c'));
      gl.vertexAttrib3f(gl.getAttribLocation(st.prog, 'c'), 1.0, 0.85, 0.0);
      gl.disableVertexAttribArray(gl.getAttribLocation(st.prog, 'f'));
      gl.vertexAttrib1f(gl.getAttribLocation(st.prog, 'f'), 1.0);
      gl.uniform1f(gl.getUniformLocation(st.prog, 'size'), 4.0 * dpr);
      gl.uniform1f(gl.getUniformLocation(st.prog, 'world'), 0.0);
      gl.drawArrays(gl.POINTS, 0, st.patchCount);
    }
  }

  function attr(st, name, buf, size, type, normalized) {
    var gl = st.gl, loc = gl.getAttribLocation(st.prog, name);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, size, type, normalized, 0, 0);
  }

  function upload(st, view) {
    var gl = st.gl, total = 0;
    view.solids.forEach(function (s) { total += s.count; });
    var pos = new Float32Array(total * 3), nrm = new Int8Array(total * 3), col = new Float32Array(total * 3);
    var ranges = [], at = 0;
    view.solids.forEach(function (s, i) {
      var raw = b64(s.points), q = new Int16Array(raw.buffer, 0, s.count * 3);
      var nr = new Int8Array(b64(s.normals).buffer, 0, s.count * 3);
      var c = colorFor(s, i);
      for (var k = 0; k < s.count * 3; k++) {
        pos[at * 3 + k] = q[k] * view.quantum;
        nrm[at * 3 + k] = nr[k];
        col[at * 3 + k] = c[k % 3];
      }
      ranges.push([at, s.count]);
      at += s.count;
    });
    gl.bindBuffer(gl.ARRAY_BUFFER, st.buf.p); gl.bufferData(gl.ARRAY_BUFFER, pos, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, st.buf.n); gl.bufferData(gl.ARRAY_BUFFER, nrm, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, st.buf.c); gl.bufferData(gl.ARRAY_BUFFER, col, gl.STATIC_DRAW);
    st.count = total; st.pos = pos; st.ranges = ranges;
    st.solids = view.solids.map(function (s) { return s.mark; });
    setFocus(st, st.focus);
  }

  function setFocus(st, marks) {
    st.focus = marks && marks.length ? marks : null;
    var f = new Float32Array(st.count);
    st.solids.forEach(function (m, i) {
      var on = !st.focus || st.focus.indexOf(m) >= 0;
      var r = st.ranges[i];
      if (on) for (var k = r[0]; k < r[0] + r[1]; k++) f[k] = 1;
    });
    st.gl.bindBuffer(st.gl.ARRAY_BUFFER, st.buf.f);
    st.gl.bufferData(st.gl.ARRAY_BUFFER, f, st.gl.STATIC_DRAW);
  }

  function pick(st, e) {
    if (!st.count) return;
    var r = st.canvas.getBoundingClientRect();
    var mx = e.clientX - r.left, my = e.clientY - r.top, w = r.width, h = r.height;
    var m = matrix(st).m, best = 64, bestZ = Infinity, hit = -1, p = st.pos;
    for (var i = 0; i < st.count; i++) {
      var x = p[i * 3], y = p[i * 3 + 1], z = p[i * 3 + 2];
      var cw = m[3] * x + m[7] * y + m[11] * z + m[15];
      if (cw <= 0) continue;
      var sx = ((m[0] * x + m[4] * y + m[8] * z + m[12]) / cw * 0.5 + 0.5) * w;
      var sy = (0.5 - (m[1] * x + m[5] * y + m[9] * z + m[13]) / cw * 0.5) * h;
      var d = (sx - mx) * (sx - mx) + (sy - my) * (sy - my);
      // Nearest to the cursor within 8 px; among those, nearest the eye.
      if (d < 64 && (cw < bestZ - 0.5 || (Math.abs(cw - bestZ) <= 0.5 && d < best))) {
        best = d; bestZ = cw; hit = i;
      }
    }
    if (hit < 0) return;
    for (var s = 0; s < st.ranges.length; s++) {
      var rg = st.ranges[s];
      if (hit >= rg[0] && hit < rg[0] + rg[1]) {
        if (window.sesDraft.onPick) window.sesDraft.onPick(st.solids[s]);
        return;
      }
    }
  }

  function boundsOf(p, from, count) {
    if (!count) return null;
    var lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    for (var i = from; i < from + count; i++) for (var k = 0; k < 3; k++) {
      var v = p[i * 3 + k]; if (v < lo[k]) lo[k] = v; if (v > hi[k]) hi[k] = v;
    }
    return { center: scl(add(lo, hi), 0.5), size: Math.hypot(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) };
  }

  function frame(st, view) {
    var c = [(view.min[0] + view.max[0]) / 2, (view.min[1] + view.max[1]) / 2, (view.min[2] + view.max[2]) / 2];
    var size = Math.hypot(view.max[0] - view.min[0], view.max[1] - view.min[1], view.max[2] - view.min[2]);
    st.target = c;
    st.dist = size * 1.0 || 10;
  }

  function whenReady(id, fn, tries) {
    var el = document.getElementById(id);
    if (el) { fn(el); return; }
    if ((tries || 0) > 120) return;
    requestAnimationFrame(function () { whenReady(id, fn, (tries || 0) + 1); });
  }

  // --- sections ------------------------------------------------------------
  function drawSlice(id, s, focus) {
    whenReady(id, function (canvas) {
      var dist = new Float32Array(b64(s.dist).buffer);
      var owner = new Uint16Array(b64(s.owner).buffer);
      var nu = s.nu, nv = s.nv;
      var W = canvas.clientWidth || 600, H = canvas.clientHeight || 300;
      var dpr = window.devicePixelRatio || 1;
      canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
      var g = canvas.getContext('2d');
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.fillStyle = '#fafbfd'; g.fillRect(0, 0, W, H);
      var k = Math.min((W - 20) / nu, (H - 20) / nv);
      var ox = (W - nu * k) / 2, oy = (H - nv * k) / 2;
      var img = g.createImageData(nu, nv);
      var band = s.step * 4;
      for (var j = 0; j < nv; j++) for (var i = 0; i < nu; i++) {
        var at = j * nu + i, d = dist[at];
        var px = ((nv - 1 - j) * nu + i) * 4;
        var o = owner[at], mark = s.owners[o] || '';
        var focused = !focus || !focus.length || focus.indexOf(mark) >= 0;
        var r, gg, b;
        if (d <= 0) {
          // Inside: the solid, coloured by which part it is.
          var hue = (o * 47) % 360, sat = focused ? 55 : 10, lum = focused ? 52 : 80;
          var rgb = hsl(hue, sat, lum); r = rgb[0]; gg = rgb[1]; b = rgb[2];
        } else {
          // Outside: distance as a fading blue, with an offset contour every
          // `band` (the clearances the field gives for free).
          var t = Math.min(d / (band * 8), 1);
          r = 220 + 30 * t; gg = 232 + 20 * t; b = 250;
          var m = d % band;
          if (m < s.step * 0.6) { r -= 40; gg -= 30; b -= 10; }
        }
        img.data[px] = r; img.data[px + 1] = gg; img.data[px + 2] = b; img.data[px + 3] = 255;
      }
      var tmp = document.createElement('canvas'); tmp.width = nu; tmp.height = nv;
      tmp.getContext('2d').putImageData(img, 0, 0);
      g.imageSmoothingEnabled = false;
      g.drawImage(tmp, ox, oy, nu * k, nv * k);
      g.strokeStyle = '#98a2b3'; g.strokeRect(ox, oy, nu * k, nv * k);
      g.fillStyle = '#475467'; g.font = '12px system-ui, sans-serif';
      g.fillText((s.name || 'Section') + '  ·  ' + ((nu - 1) * s.step).toFixed(1) + ' × ' + ((nv - 1) * s.step).toFixed(1), ox + 4, oy - 4 > 10 ? oy - 4 : 12);
    });
  }

  function hsl(h, s, l) {
    s /= 100; l /= 100;
    var c = (1 - Math.abs(2 * l - 1)) * s, x = c * (1 - Math.abs((h / 60) % 2 - 1)), m = l - c / 2;
    var rgb = h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
    return [(rgb[0] + m) * 255, (rgb[1] + m) * 255, (rgb[2] + m) * 255];
  }

  window.sesDraft = {
    onPick: null,
    setView: function (id, view) {
      whenReady(id, function (canvas) {
        var st = views[id];
        // A new canvas (or the first view) is framed to fit; a new revision
        // of the same assembly keeps the camera where the drafter left it.
        if (!st || st.canvas !== canvas) { st = setup(canvas); if (!st) return; views[id] = st; frame(st, view); }
        st.bounds = { min: view.min, max: view.max };
        st.spacing = view.spacing;
        upload(st, view);
        draw(st);
      });
    },
    highlight: function (id, marks, patch) {
      whenReady(id, function () {
        var st = views[id];
        if (!st) return;
        setFocus(st, marks);
        var pts = new Float32Array((patch || []).length * 3);
        (patch || []).forEach(function (p, i) { pts[i * 3] = p[0]; pts[i * 3 + 1] = p[1]; pts[i * 3 + 2] = p[2]; });
        st.gl.bindBuffer(st.gl.ARRAY_BUFFER, st.patch);
        st.gl.bufferData(st.gl.ARRAY_BUFFER, pts, st.gl.STATIC_DRAW);
        st.patchCount = (patch || []).length;
        // Fly to what was picked: the contact patch if there is one, else
        // the smallest focused solid (picking a stiffener should not frame
        // the whole web it sits on).
        var box = null;
        if (st.patchCount) box = boundsOf(pts, 0, st.patchCount);
        else if (st.focus) {
          st.solids.forEach(function (m, i) {
            if (st.focus.indexOf(m) < 0) return;
            var b = boundsOf(st.pos, st.ranges[i][0], st.ranges[i][1]);
            if (b && (!box || b.size < box.size)) box = b;
          });
        }
        if (box) {
          st.target = box.center;
          st.dist = Math.max(box.size * 2.5, 12);
        }
        draw(st);
      });
    },
    reset: function (id) {
      var st = views[id];
      if (!st || !st.bounds) return;
      st.yaw = -0.6; st.pitch = 0.35;
      frame(st, st.bounds);
      draw(st);
    },
    drawSlice: drawSlice
  };
})();
