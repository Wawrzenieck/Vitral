
// ---- Página do celular ----
(function () {
  'use strict';
  var $ = function (id) { return document.getElementById(id); };
  var T = VI.T;

  // A chave vem no endereço (#...) pelo QR Code; fica guardada só neste celular.
  var secretText = location.hash.slice(1) || localStorage.getItem('vitral-chave') || '';
  if (location.hash.length > 1) {
    localStorage.setItem('vitral-chave', location.hash.slice(1));
    history.replaceState(null, '', location.pathname);
  }
  var secret = VC.fromB64url(secretText);
  if (!secret || secret.length !== 32) { $('lock').className = 'on'; return; }
  var K = VC.keys(secret);
  var offset = 0; // relógio do PC − relógio do celular

  function pack(obj, bytes) {
    var j = VC.utf8(JSON.stringify(obj));
    var out = new Uint8Array(4 + j.length + (bytes ? bytes.length : 0));
    new DataView(out.buffer).setUint32(0, j.length, true);
    out.set(j, 4);
    if (bytes) out.set(bytes, 4 + j.length);
    return out;
  }

  function setState(ok, text) {
    $('dot').className = ok ? 'dot on' : 'dot';
    $('state').textContent = text;
  }

  // Um pedido cifrado. Devolve {json, bytes}.
  function api(obj, bytes) {
    obj.t = Date.now() + offset;
    var body = K.seal(pack(obj, bytes));
    return fetch('/api', { method: 'POST', body: body, cache: 'no-store' }).then(function (r) {
      if (r.status === 403) throw new Error('chave');
      if (!r.ok) throw new Error('rede');
      return r.arrayBuffer();
    }).then(function (buf) {
      var plain = K.open(new Uint8Array(buf));
      if (!plain) throw new Error('chave');
      var n = new DataView(plain.buffer, plain.byteOffset).getUint32(0, true);
      var json = JSON.parse(new TextDecoder().decode(plain.subarray(4, 4 + n)));
      setState(true, T('conectado'));
      return { json: json, bytes: plain.subarray(4 + n) };
    }).catch(function (e) {
      if (e.message === 'chave') {
        localStorage.removeItem('vitral-chave');
        $('lockmsg').textContent = T('A chave mudou no computador. Leia o QR Code de novo.');
        $('lock').className = 'on';
      } else {
        setState(false, T('sem conexão'));
      }
      throw e;
    });
  }

  // Nome curto do aparelho, para a lista do PC.
  function devName() {
    var ua = navigator.userAgent, m = ua.match(/Android [\d.]+; ([^;)]+)/);
    if (/iPhone/.test(ua)) return 'iPhone';
    if (/iPad/.test(ua)) return 'iPad';
    if (m && m[1].trim() !== 'K') return 'Android · ' + m[1].replace(/ Build.*/, '').trim();
    if (/Android/.test(ua)) return 'Android';
    return T('Celular');
  }

  function hello() {
    var t0 = Date.now();
    api({ op: 'hello', dev: devName() }).then(function (r) {
      offset = r.json.time - Math.round((t0 + Date.now()) / 2);
      $('title').textContent = r.json.name || 'Vitral';
    }).catch(function () { setTimeout(hello, 3000); });
  }
  hello();

  // Abas.
  var tabs = document.querySelectorAll('nav button');
  tabs.forEach(function (b) {
    b.onclick = function () {
      tabs.forEach(function (x) { x.className = x === b ? 'on' : ''; });
      document.querySelectorAll('section').forEach(function (s) { s.className = s.id === b.dataset.t ? 'on' : ''; });
      if (b.dataset.t === 't-files') loadFiles();
    };
  });

  // Botões de tecla e de clique.
  document.querySelectorAll('[data-k]').forEach(function (b) {
    b.onclick = function () { if (navigator.vibrate) navigator.vibrate(8); api({ op: 'key', k: b.dataset.k }).catch(function () {}); };
  });
  document.querySelectorAll('[data-c]').forEach(function (b) {
    b.onclick = function () { api({ op: 'click', b: b.dataset.c }).catch(function () {}); };
  });
  $('send-type').onclick = function () {
    var s = $('typed').value;
    if (!s) return;
    api({ op: 'type', s: s }).then(function () { $('typed').value = ''; }).catch(function () {});
  };
  $('typed').onkeydown = function (e) { if (e.key === 'Enter') $('send-type').onclick(); };

  // Touchpad: junta os movimentos e manda um pedido por vez.
  var pad = $('pad'), acc = { x: 0, y: 0, s: 0 }, busy = false, last = null, start = 0, moved = 0, fingers = 0;
  function flush() {
    if (busy) return;
    var op = null;
    if (acc.s && Math.abs(acc.s) >= 4) { op = { op: 'scroll', dy: Math.round(acc.s) }; acc.s = 0; }
    else if (Math.abs(acc.x) >= 1 || Math.abs(acc.y) >= 1) {
      op = { op: 'move', dx: Math.round(acc.x), dy: Math.round(acc.y) };
      acc.x -= op.dx; acc.y -= op.dy;
    }
    if (!op) return;
    busy = true;
    api(op).catch(function () {}).then(function () { busy = false; flush(); });
  }
  function center(t) {
    var x = 0, y = 0;
    for (var i = 0; i < t.length; i++) { x += t[i].clientX; y += t[i].clientY; }
    return { x: x / t.length, y: y / t.length };
  }
  pad.addEventListener('touchstart', function (e) {
    e.preventDefault();
    fingers = Math.max(fingers, e.touches.length);
    last = center(e.touches);
    if (e.touches.length === 1) { start = Date.now(); moved = 0; fingers = 1; }
  }, { passive: false });
  pad.addEventListener('touchmove', function (e) {
    e.preventDefault();
    var c = center(e.touches);
    var dx = c.x - last.x, dy = c.y - last.y;
    last = c;
    moved += Math.abs(dx) + Math.abs(dy);
    if (e.touches.length >= 2) acc.s += dy;
    else {
      // Aceleração: movimento rápido anda mais.
      var k = 1.4 + Math.min(2.2, Math.hypot(dx, dy) / 10);
      acc.x += dx * k; acc.y += dy * k;
    }
    flush();
  }, { passive: false });
  pad.addEventListener('touchend', function (e) {
    e.preventDefault();
    if (e.touches.length > 0) { last = center(e.touches); return; }
    if (Date.now() - start < 250 && moved < 12) api({ op: 'click', b: fingers >= 2 ? 'r' : 'l' }).catch(function () {});
    fingers = 0;
  }, { passive: false });

  // Arquivos do PC.
  function size(n) {
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(0) + ' KB';
    if (n < 1073741824) return (n / 1048576).toFixed(1) + ' MB';
    return (n / 1073741824).toFixed(2) + ' GB';
  }
  function loadFiles() {
    api({ op: 'files' }).then(function (r) {
      var list = $('list');
      list.textContent = '';
      if (!r.json.files.length) {
        list.innerHTML = '<div class="msg"></div>';
        list.firstChild.textContent = T('A prateleira está vazia. No PC, solte arquivos na ilha para eles aparecerem aqui.');
        return;
      }
      r.json.files.forEach(function (f) {
        var row = document.createElement('div'); row.className = 'file';
        var name = document.createElement('div'); name.className = 'name'; name.textContent = f.name;
        var sz = document.createElement('div'); sz.className = 'size'; sz.textContent = size(f.size);
        var b = document.createElement('button'); b.textContent = T('Baixar');
        b.onclick = function () { download(f); };
        row.appendChild(name); row.appendChild(sz); row.appendChild(b);
        list.appendChild(row);
      });
    }).catch(function () {});
  }
  $('refresh').onclick = loadFiles;

  function progress(bar, done, total) {
    bar.style.display = 'block';
    bar.firstChild.style.width = (total ? Math.round(done * 100 / total) : 100) + '%';
  }

  function download(f) {
    var parts = [], off = 0, bar = $('dbar'), msg = $('dmsg');
    msg.className = 'msg'; msg.textContent = T('Baixando {0}…', f.name);
    function next() {
      return api({ op: 'get', i: f.i, off: off }).then(function (r) {
        if (r.bytes.length) { parts.push(r.bytes.slice()); off += r.bytes.length; }
        progress(bar, off, f.size);
        if (off < f.size && r.bytes.length) return next();
      });
    }
    next().then(function () {
      var url = URL.createObjectURL(new Blob(parts));
      var a = document.createElement('a'); a.href = url; a.download = f.name;
      document.body.appendChild(a); a.click(); a.remove();
      setTimeout(function () { URL.revokeObjectURL(url); }, 60000);
      msg.textContent = T('Pronto: {0}', f.name);
    }).catch(function () { msg.className = 'msg bad'; msg.textContent = T('Não deu para baixar {0}.', f.name); });
  }

  // Enviar arquivos ao PC, em pedaços de 1 MB.
  $('send-files').onclick = function () { $('pick').click(); };
  $('pick').onchange = function () {
    var files = Array.prototype.slice.call(this.files), bar = $('ubar'), msg = $('umsg');
    this.value = '';
    var total = files.reduce(function (s, f) { return s + f.size; }, 0), sent = 0;
    msg.className = 'msg';
    function one(i) {
      if (i >= files.length) { msg.textContent = files.length === 1 ? T('Enviado: {0}', files[0].name) : T('{0} arquivos enviados.', files.length); return Promise.resolve(); }
      var f = files[i], id = Date.now().toString(36) + Math.random().toString(36).slice(2, 8), off = 0;
      msg.textContent = T('Enviando {0}…', f.name);
      function chunk() {
        var end = Math.min(f.size, off + 1048576);
        return f.slice(off, end).arrayBuffer().then(function (buf) {
          return api({ op: 'put', id: id, name: f.name, off: off, total: f.size }, new Uint8Array(buf));
        }).then(function (r) {
          if (!r.json.ok) throw new Error('recusado');
          sent += end - off; off = end;
          progress(bar, sent, total);
          if (off < f.size) return chunk();
        });
      }
      return chunk().then(function () { return one(i + 1); });
    }
    one(0).catch(function () { msg.className = 'msg bad'; msg.textContent = T('O envio parou. Tente de novo.'); });
  };

  // Área de transferência.
  $('to-pc').onclick = function () {
    api({ op: 'setclip', s: $('clip').value }).then(function (r) {
      $('cmsg').textContent = r.json.ok ? T('Copiado no computador.') : T('O computador não deixou copiar agora.');
    }).catch(function () {});
  };
  $('from-pc').onclick = function () {
    $('cmsg').textContent = T('Esperando a permissão no computador…');
    api({ op: 'getclip' }).then(function (r) {
      if (r.json.denied) { $('cmsg').textContent = T('O computador não permitiu.'); return; }
      var t = $('clip');
      t.value = r.json.s || '';
      t.focus(); t.select();
      var copied = false;
      try { copied = document.execCommand('copy'); } catch (e) {}
      $('cmsg').textContent = r.json.s ? (copied ? T('Texto do PC copiado também no celular.') : T('Texto do PC acima (toque e segure para copiar).')) : T('A área de transferência do PC não tem texto.');
    }).catch(function () {});
  };

  // Abrir link no navegador do PC.
  $('open-link').onclick = function () {
    var u = $('link').value.trim();
    if (u && !/^https?:\/\//i.test(u)) u = 'https://' + u;
    if (!u) return;
    api({ op: 'link', u: u }).then(function (r) {
      $('lmsg').textContent = r.json.ok ? T('Aberto no computador.') : T('Esse endereço não parece um link.');
      if (r.json.ok) $('link').value = '';
    }).catch(function () {});
  };

  // Textos que o PC mandou (confere a cada 3 s enquanto a página está aberta).
  function addInbox(s) {
    var box = $('inbox');
    if (box.firstChild && box.firstChild.className === 'msg') box.textContent = '';
    var row = document.createElement('div'); row.className = 'file';
    var name = document.createElement('div'); name.className = 'name'; name.textContent = s;
    var b = document.createElement('button');
    if (/^https?:\/\/\S+$/i.test(s)) {
      b.textContent = T('Abrir');
      b.onclick = function () { window.open(s, '_blank'); };
    } else {
      b.textContent = T('Copiar');
      b.onclick = function () {
        var t = $('clip'); t.value = s; t.select();
        try { document.execCommand('copy'); b.textContent = T('Copiado'); } catch (e) {}
      };
    }
    row.appendChild(name); row.appendChild(b);
    box.insertBefore(row, box.firstChild);
  }
  function poll() {
    if (document.hidden) return;
    api({ op: 'inbox' }).then(function (r) {
      var items = r.json.items || [];
      if (items.length && navigator.vibrate) navigator.vibrate(30);
      items.forEach(addInbox);
    }).catch(function () {});
  }
  setInterval(poll, 3000);

  document.addEventListener('visibilitychange', function () { if (!document.hidden) hello(); });
})();
