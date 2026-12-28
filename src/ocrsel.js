"use strict";
/* Text window (ocr.html): which words of the picture are selected, and where
 * they are in the text on the right, which the user may have corrected by
 * then. No DOM in here; `node tools/ocrsel_test.js` tests it.
 *
 * Every character of the recognised text has a number (its place in
 * `page.text`). `src` holds, for each character of the text as it is now, the
 * number of the recognised character it came from, or -1 if it was added. */
(function (g) {
  /* The recognised page → its text, and the words in reading order with the
   * characters `[a, b)` they take up and their box. */
  function build(p) {
    let text = "";
    const words = [], lines = [];
    (p.lines || []).forEach((ws, line) => {
      if (line) text += "\n";
      const first = words.length, from = text.length;
      ws.forEach((w) => {
        if (w.sp) text += " ";
        const [x, y, W, H] = w.r;
        words.push({ line, a: text.length, b: text.length + w.t.length, x, y, w: W, h: H });
        text += w.t;
      });
      const mine = words.slice(first);
      const x0 = Math.min(...mine.map((w) => w.x)), y0 = Math.min(...mine.map((w) => w.y));
      const x1 = Math.max(...mine.map((w) => w.x + w.w)), y1 = Math.max(...mine.map((w) => w.y + w.h));
      lines.push({ a: from, b: text.length, first, last: words.length - 1, x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
    });
    return { text, words, lines };
  }

  const identity = (text) => Array.from({ length: text.length }, (_, i) => i);

  /* How far a point is from a box, across and down. */
  const off = (v, a, len) => (v < a ? a - v : v > a + len ? v - a - len : 0);

  /* The word at a point, or the closest one: first the line, then along it.
   * `near` = only if the point is on it, or almost. */
  function wordAt(page, x, y, near) {
    let best = -1, d = Infinity;
    page.lines.forEach((l, i) => {
      const dy = off(y, l.y, l.h), dx = off(x, l.x, l.w), v = dy * dy * 25 + dx * dx; // level with a line counts most
      if (v < d) { d = v; best = i; }
    });
    if (best < 0) return -1;
    const l = page.lines[best];
    let w = l.first, dw = Infinity;
    for (let i = l.first; i <= l.last; i++) {
      const v = off(x, page.words[i].x, page.words[i].w);
      if (v < dw) { dw = v; w = i; }
    }
    if (near && (off(y, l.y, l.h) > l.h * 0.35 || dw > l.h)) return -1;
    return w;
  }

  /* Words `i` to `j` (either order) → characters. */
  function range(page, i, j) {
    const p = page.words[Math.min(i, j)], q = page.words[Math.max(i, j)];
    return [p.a, q.b];
  }

  /* Double click: the whole word around word `i`. Windows returns Chinese one
   * character at a time; the browser knows which of them belong together. */
  function wholeWord(page, i) {
    const w = page.words[i], l = page.lines[w.line];
    let a = w.a, b = w.b;
    if (typeof Intl !== "undefined" && Intl.Segmenter && b - a <= 2) {
      const s = page.text.slice(l.a, l.b);
      for (const t of new Intl.Segmenter("zh", { granularity: "word" }).segment(s)) {
        const ta = l.a + t.index, tb = ta + t.segment.length;
        if (ta <= w.a && w.a < tb) { a = Math.min(a, ta); b = Math.max(b, tb); break; }
      }
    }
    return [a, b];
  }

  /* Highlight boxes for characters `[a, b)`, one per line. */
  function boxes(page, a, b) {
    const by = new Map();
    page.words.forEach((w) => {
      if (w.b <= a || w.a >= b) return;
      const l = page.lines[w.line], r = by.get(w.line);
      if (!r) by.set(w.line, { x: w.x, y: l.y, x1: w.x + w.w, h: l.h });
      else { r.x = Math.min(r.x, w.x); r.x1 = Math.max(r.x1, w.x + w.w); }
    });
    return [...by.values()].map((r) => ({ x: r.x, y: r.y, w: r.x1 - r.x, h: r.h }));
  }

  /* The text was edited: carry the numbers over. What replaces a character
   * stands for it; what is only added stands for nothing. `caret` = where the
   * caret is now: nothing after it has changed, which settles where a
   * repeated character went in. */
  function carry(old, src, now, caret) {
    let p = 0, q = 0;
    const n = Math.min(old.length, now.length), after = caret === undefined ? 0 : now.length - caret;
    if (after <= n && old.slice(old.length - after) === now.slice(now.length - after)) q = after;
    while (p < n - q && old[p] === now[p]) p++;
    while (q < n - p && old[old.length - 1 - q] === now[now.length - 1 - q]) q++;
    const gone = src.slice(p, src.length - q), added = now.length - p - q, mid = [];
    for (let i = 0; i < added; i++) mid.push(gone.length ? gone[Math.min(i, gone.length - 1)] : -1);
    // Fewer characters than before: the last one stands for the rest as well,
    // so that a selection ending there still finds it.
    if (added && gone.length > added) mid[added - 1] = gone[gone.length - 1];
    return src.slice(0, p).concat(mid, src.slice(src.length - q));
  }

  /* Recognised characters `[a, b)` → where they are in the text now, or null
   * if none of them is left. What was typed right after them belongs to them:
   * a word is usually corrected by typing over it, letter by letter. */
  function locate(src, a, b, text) {
    let i = -1, j = -1;
    src.forEach((s, k) => { if (s >= a && s < b) { if (i < 0) i = k; j = k; } });
    if (i < 0) return null;
    while (text && src[j + 1] === -1 && text[j + 1] !== "\n") j++;
    return [i, j + 1];
  }

  /* The caret in the text → the recognised character it is at (-1: none
   * nearby on that line). */
  function origin(text, src, at) {
    for (let k = at - 1; k >= 0 && text[k] !== "\n"; k--) if (src[k] >= 0) return src[k];
    for (let k = at; k < text.length && text[k] !== "\n"; k++) if (src[k] >= 0) return src[k];
    return -1;
  }

  const CJK = /[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef\u3000-\u303f“”‘’…—]/;
  /* Lines that start something new: list numbers, headings, bullets. */
  const HEAD = /^\s*(?:[（(]?(?:\d{1,3}|[一二三四五六七八九十]{1,3})[）)、.．]|第[一二三四五六七八九十百\d]+[条章节项]|[①-⑳•·●○◆■▪–—-]\s*)/;

  /* Lines that were only broken to fit the page become paragraphs again. A
   * break stays when the line above ends well short of the widest one, when
   * the next one is indented or starts a list item, when the line above is a
   * centred title, and when the user made it. */
  function join(page, text, src) {
    const right = Math.max(0, ...page.lines.map((l) => l.x + l.w)), left = Math.min(...page.lines.map((l) => l.x));
    let out = "", from = [];
    const put = (c, s) => { out += c; from.push(s); };
    for (let i = 0; i < text.length; i++) {
      if (text[i] !== "\n") { put(text[i], src[i]); continue; }
      const above = page.lines.findIndex((l) => l.b === src[i]), next = page.lines[above + 1];
      const prev = text[i - 1], after = text[i + 1];
      const l = page.lines[above];
      const keep = above < 0 || !next || !prev || !after || prev === "\n" || after === "\n"
        || l.x + l.w < right - l.h * 2.5 || next.x > left + next.h * 1.2 && next.x > l.x + next.h * 0.8
        || l.x > left + l.h * 3 && next.x < l.x - l.h
        || HEAD.test(text.slice(i + 1, i + 12));
      if (keep) put("\n", src[i]);
      else if (!CJK.test(prev) && !CJK.test(after) && !/\s/.test(prev)) put(" ", src[i]);
    }
    return { text: out, src: from };
  }

  const API = { build, identity, wordAt, range, wholeWord, boxes, carry, locate, origin, join };
  g.OCRSEL = API;
  if (typeof module !== "undefined" && module.exports) module.exports = API;
})(typeof window !== "undefined" ? window : globalThis);
