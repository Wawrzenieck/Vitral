// Criptografia do lado do celular: o mesmo esquema de crypto.rs (ChaCha20 + HMAC-SHA256),
// porque em http:// o navegador não oferece a WebCrypto.
var VC = (function () {
  'use strict';
  var K = new Uint32Array([
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
  ]);

  function ror(x, n) { return (x >>> n) | (x << (32 - n)); }

  // SHA-256 de várias partes (Uint8Array), como se estivessem juntas.
  function sha256(parts) {
    var total = 0, i;
    for (i = 0; i < parts.length; i++) total += parts[i].length;
    var padded = new Uint8Array(Math.ceil((total + 9) / 64) * 64);
    var off = 0;
    for (i = 0; i < parts.length; i++) { padded.set(parts[i], off); off += parts[i].length; }
    padded[total] = 0x80;
    var dv = new DataView(padded.buffer);
    var bits = total * 8;
    dv.setUint32(padded.length - 8, Math.floor(bits / 4294967296));
    dv.setUint32(padded.length - 4, bits >>> 0);
    var H = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
    var W = new Uint32Array(64);
    for (var p = 0; p < padded.length; p += 64) {
      for (i = 0; i < 16; i++) W[i] = dv.getUint32(p + i * 4);
      for (i = 16; i < 64; i++) {
        var a15 = W[i - 15], a2 = W[i - 2];
        var s0 = ror(a15, 7) ^ ror(a15, 18) ^ (a15 >>> 3);
        var s1 = ror(a2, 17) ^ ror(a2, 19) ^ (a2 >>> 10);
        W[i] = (W[i - 16] + s0 + W[i - 7] + s1) | 0;
      }
      var a = H[0], b = H[1], c = H[2], d = H[3], e = H[4], f = H[5], g = H[6], h = H[7];
      for (i = 0; i < 64; i++) {
        var S1 = ror(e, 6) ^ ror(e, 11) ^ ror(e, 25);
        var ch = (e & f) ^ (~e & g);
        var t1 = (h + S1 + ch + K[i] + W[i]) | 0;
        var S0 = ror(a, 2) ^ ror(a, 13) ^ ror(a, 22);
        var maj = (a & b) ^ (a & c) ^ (b & c);
        var t2 = (S0 + maj) | 0;
        h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
      }
      H[0] += a; H[1] += b; H[2] += c; H[3] += d; H[4] += e; H[5] += f; H[6] += g; H[7] += h;
    }
    var out = new Uint8Array(32), odv = new DataView(out.buffer);
    for (i = 0; i < 8; i++) odv.setUint32(i * 4, H[i]);
    return out;
  }

  function hmac(key, parts) {
    var k = new Uint8Array(64);
    k.set(key.length > 64 ? sha256([key]) : key);
    var ipad = new Uint8Array(64), opad = new Uint8Array(64);
    for (var i = 0; i < 64; i++) { ipad[i] = k[i] ^ 0x36; opad[i] = k[i] ^ 0x5c; }
    return sha256([opad, sha256([ipad].concat(parts))]);
  }

  // ChaCha20 (RFC 8439) no lugar.
  function chacha20(key, nonce, counter, data) {
    var kd = new DataView(key.buffer, key.byteOffset, 32), nd = new DataView(nonce.buffer, nonce.byteOffset, 12);
    var init = new Uint32Array(16), x = new Uint32Array(16), ks = new Uint8Array(64), kdv = new DataView(ks.buffer);
    init[0] = 0x61707865; init[1] = 0x3320646e; init[2] = 0x79622d32; init[3] = 0x6b206574;
    for (var i = 0; i < 8; i++) init[4 + i] = kd.getUint32(i * 4, true);
    for (i = 0; i < 3; i++) init[13 + i] = nd.getUint32(i * 4, true);
    function q(a, b, c, d) {
      x[a] += x[b]; x[d] ^= x[a]; x[d] = (x[d] << 16) | (x[d] >>> 16);
      x[c] += x[d]; x[b] ^= x[c]; x[b] = (x[b] << 12) | (x[b] >>> 20);
      x[a] += x[b]; x[d] ^= x[a]; x[d] = (x[d] << 8) | (x[d] >>> 24);
      x[c] += x[d]; x[b] ^= x[c]; x[b] = (x[b] << 7) | (x[b] >>> 25);
    }
    for (var pos = 0; pos < data.length; pos += 64) {
      init[12] = counter++;
      x.set(init);
      for (i = 0; i < 10; i++) {
        q(0, 4, 8, 12); q(1, 5, 9, 13); q(2, 6, 10, 14); q(3, 7, 11, 15);
        q(0, 5, 10, 15); q(1, 6, 11, 12); q(2, 7, 8, 13); q(3, 4, 9, 14);
      }
      for (i = 0; i < 16; i++) kdv.setUint32(i * 4, (x[i] + init[i]) >>> 0, true);
      var n = Math.min(64, data.length - pos);
      for (i = 0; i < n; i++) data[pos + i] ^= ks[i];
    }
  }

  function utf8(s) { return new TextEncoder().encode(s); }

  function same(a, b) {
    if (a.length !== b.length) return false;
    var r = 0;
    for (var i = 0; i < a.length; i++) r |= a[i] ^ b[i];
    return r === 0;
  }

  var FROM_PHONE = utf8('celular>pc'), FROM_PC = utf8('pc>celular');

  function keys(secret) {
    var enc = hmac(secret, [utf8('vitral cifra')]), mac = hmac(secret, [utf8('vitral autentica')]);
    return {
      seal: function (plain, nonce) {
        nonce = nonce || crypto.getRandomValues(new Uint8Array(12));
        var body = new Uint8Array(12 + plain.length);
        body.set(nonce); body.set(plain, 12);
        chacha20(enc, nonce, 1, body.subarray(12));
        var tag = hmac(mac, [FROM_PHONE, body]);
        var out = new Uint8Array(body.length + 32);
        out.set(body); out.set(tag, body.length);
        return out;
      },
      open: function (sealed) {
        if (sealed.length < 44) return null;
        var body = sealed.subarray(0, sealed.length - 32), tag = sealed.subarray(sealed.length - 32);
        if (!same(hmac(mac, [FROM_PC, body]), tag)) return null;
        var plain = body.slice(12);
        chacha20(enc, body.subarray(0, 12), 1, plain);
        return plain;
      },
      // Só para os testes: abre como se fosse o PC.
      openAsPc: function (sealed) {
        var body = sealed.subarray(0, sealed.length - 32), tag = sealed.subarray(sealed.length - 32);
        if (!same(hmac(mac, [FROM_PHONE, body]), tag)) return null;
        var plain = body.slice(12);
        chacha20(enc, body.subarray(0, 12), 1, plain);
        return plain;
      }
    };
  }

  function fromB64url(s) {
    var A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
    var out = [], acc = 0, bits = 0;
    for (var i = 0; i < s.length; i++) {
      var v = A.indexOf(s[i]);
      if (v < 0) return null;
      acc = ((acc << 6) | v) & 0xffffff; bits += 6;
      if (bits >= 8) { bits -= 8; out.push((acc >> bits) & 255); }
    }
    return new Uint8Array(out);
  }

  return { sha256: sha256, hmac: hmac, chacha20: chacha20, keys: keys, utf8: utf8, fromB64url: fromB64url };
})();
