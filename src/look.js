"use strict";
/* Colours, in one place: the accent, the ropes and the pegs. Every window
 * loads this file in its <head> and gets CSS variables on <html>, so no page
 * keeps a table (or a default) of its own. Only src-tauri/src/main.rs has a
 * second copy of the five accent colours, for the native hint line;
 * tools/look_test.js checks that the two agree.
 *
 * Settings (all strings):
 *   accent  a preset id, or "#rrggbb" picked by the user
 *   theme   the ready-made combination last chosen
 *   rope    "" = the theme's, or an id in ROPES
 *   peg     "" = the theme's, or an id in PEGS
 *
 * Variables:
 *   --clay --clay-rgb   the accent
 *   --clay-soft / -deep / -tint   lighter, darker, a light background
 *   --on-clay           text and icons on the accent (white or dark)
 *   --clay-text         the accent as text on a light (or dark) page
 *   --clay-link         the same, darker: links and small print
 *   --rope --rope-dk --rope-hi --rope-twist
 *   --peg-grad --pin-grad --wood-grad   clip, favourite's clip, notes' clip
 *   --pin-base --pin-hi --pin-dk        the drawing pin on desktop pins */
(function (g) {
  const INK = "#2b2a27";
  /* The presets keep their hand-picked shades. */
  const ACCENTS = {
    terra: { base: "#d97757", soft: "#e3b7a3", deep: "#c05b3b", tint: "#fbeee8" },
    mint: { base: "#58b980", soft: "#a9dcbd", deep: "#3f9463", tint: "#eef8f2" },
    sky: { base: "#5db2fc", soft: "#b3d9fd", deep: "#2f8ad8", tint: "#eef6ff" },
    navy: { base: "#193584", soft: "#8e9bc4", deep: "#0f2260", tint: "#eef1f9" },
    leica: { base: "#d41f26", soft: "#f0a2a5", deep: "#a8121a", tint: "#fdeeee" },
  };
  /* c = the cord, dk = the shade between strands, hi = the light on top,
   * twist = how clearly the strands show. */
  const ROPES = {
    soft: { c: "#c9b79a", dk: "#9c8762", hi: "#eadfca", twist: 0.62 },
    silver: { c: "#9aa0a8", dk: "#6d737c", hi: "#dfe3e8", twist: 0.6 },
    linen: { c: "#b8a07a", dk: "#836b45", hi: "#dccbaa", twist: 0.7 },
    porcelain: { c: "#d7d7db", dk: "#aeaeb6", hi: "#fbfbfd", twist: 0.5 },
    graphite: { c: "#4a4e56", dk: "#24272d", hi: "#858b96", twist: 0.65 },
  };
  /* grad = clip, pin = a favourite's clip, wood = the clip of notes,
   * head = the drawing pin (base, light, dark). `accent` is worked out. */
  const WOOD = ["#d9c7a6", "#b89a6e"];
  const RED = ["#e2604a", "#f6b3a6", "#a93b2a"];
  const PEGS = {
    accent: null,
    terra: { grad: [ACCENTS.terra.soft, ACCENTS.terra.base], pin: [ACCENTS.terra.soft, ACCENTS.terra.deep], wood: WOOD, head: RED },
    silver: { grad: ["#f2f3f5", "#b4b9c0"], pin: ["#eef0f3", "#9aa0a8"], wood: ["#e8eaee", "#aeb4bc"], head: ["#8fa0b3", "#e3e9f0", "#5d6b7b"] },
    linen: { grad: ["#ead8b2", "#c3a570"], pin: ["#efe0bf", "#b08d52"], wood: ["#e2cfa4", "#b89a6e"], head: ["#c99a5b", "#f0d9b4", "#8c6633"] },
    porcelain: { grad: ["#ffffff", "#e4e4e8"], pin: ["#ffffff", "#cfcfd6"], wood: ["#f6f6f8", "#dcdce1"], head: ["#efece6", "#ffffff", "#b3aea5"] },
    graphite: { grad: ["#5c616a", "#2e323a"], pin: ["#6b7079", "#23262c"], wood: ["#53575f", "#2b2e34"], head: ["#4b5059", "#9aa0aa", "#24272d"] },
  };
  /* The ready-made combinations: theme → its peg (the rope has its name). */
  const THEMES = { soft: "accent", silver: "silver", linen: "linen", porcelain: "porcelain", graphite: "graphite" };
  const has = (o, k) => Object.prototype.hasOwnProperty.call(o, k);

  /* ---------- colour arithmetic ---------- */
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const hex = (v) => "#" + v.map((x) => Math.max(0, Math.min(255, Math.round(x))).toString(16).padStart(2, "0")).join("");
  const mix = (a, b, f) => { const x = rgb(a), y = rgb(b); return hex(x.map((v, i) => v + (y[i] - v) * f)); };
  const lum = (h) => { const [r, gr, b] = rgb(h).map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }); return 0.2126 * r + 0.7152 * gr + 0.0722 * b; };
  /* WCAG contrast, 1–21. */
  const contrast = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  /* Step towards `to` until the contrast with `bg` is enough. */
  function until(c, to, bg, want) {
    for (let i = 1; i <= 50 && contrast(c, bg) < want; i++) c = mix(c, to, 0.04);
    return c;
  }

  /* "#abc", "#AABBCC", "aabbcc" → "#aabbcc"; anything else → "". */
  function normHex(s) {
    const m = String(s || "").trim().match(/^#?([0-9a-f]{3}|[0-9a-f]{6})$/i);
    if (!m) return "";
    const h = m[1].toLowerCase();
    return "#" + (h.length === 3 ? h.replace(/./g, "$&$&") : h);
  }

  /* White from 3:1 (the least that is asked of large text and icons), which
   * keeps terracotta as it always was; otherwise the dark ink. */
  const onColor = (c) => (contrast(c, "#ffffff") >= 3 ? "#ffffff" : INK);

  /* An accent id or "#rrggbb" → every shade of it. Of an own colour only
   * the one the user picked is kept; one too pale to tell from the page
   * is taken a little darker (`adjusted`). */
  function accent(id) {
    if (has(ACCENTS, id)) return Object.assign({ id, on: onColor(ACCENTS[id].base), adjusted: false }, ACCENTS[id]);
    const own = /^#[0-9a-f]{6}$/i.test(id || "") ? id.toLowerCase() : "";
    if (!own) return accent("terra");
    const base = until(own, "#000000", "#ffffff", 1.4);
    return {
      id: own, base, on: onColor(base), adjusted: base !== own,
      soft: mix(base, "#ffffff", 0.48), deep: mix(base, "#000000", 0.24), tint: mix(base, "#ffffff", 0.9),
    };
  }
  /* The accent as text: itself while it can be read, else a darker one (on a
   * dark page a lighter one). */
  function textOn(a, dark) {
    if (dark) return until(a.base, "#ffffff", "#2b2e34", 3.2);
    return contrast(a.base, "#ffffff") >= 3 ? a.base : until(a.deep, "#000000", "#ffffff", 4.5);
  }

  const linkOn = (a) => (contrast(a.deep, "#ffffff") >= 3.6 ? a.deep : until(a.deep, "#000000", "#ffffff", 4.5));

  /* ---------- what the settings ask for ---------- */
  const themeOf = (c) => (has(THEMES, (c || {}).theme) ? c.theme : "soft");
  const ropeOf = (c) => (has(ROPES, (c || {}).rope) ? c.rope : themeOf(c));
  const pegOf = (c) => (has(PEGS, (c || {}).peg) ? c.peg : THEMES[themeOf(c)]);
  /* The ready-made combination in use, "" when mixed by hand. */
  const presetOf = (c) => { const r = ropeOf(c); return THEMES[r] === pegOf(c) ? r : ""; };
  /* Settings after choosing a rope and/or a peg: a mix that happens to be a
   * ready-made combination is saved as that. */
  function choose(c, want) {
    const rope = want.rope || ropeOf(c), peg = want.peg || pegOf(c);
    if (THEMES[rope] === peg) return { theme: rope, rope: "", peg: "" };
    return { theme: themeOf(c), rope, peg };
  }
  const isDark = (c) => ropeOf(c) === "graphite";

  function pegColors(id, a) {
    if (id !== "accent") return PEGS[id];
    if (a.id === "terra") return PEGS.terra;
    return { grad: [a.soft, a.base], pin: [a.soft, a.deep], wood: WOOD, head: [a.base, a.soft, mix(a.deep, "#000000", 0.12)] };
  }
  function ropeVars(id) {
    const r = ROPES[id];
    return { "--rope": r.c, "--rope-dk": r.dk, "--rope-hi": r.hi, "--rope-twist": String(r.twist) };
  }
  function pegVars(id, a) {
    const p = pegColors(id, a);
    return {
      "--peg-grad": `linear-gradient(${p.grad[0]}, ${p.grad[1]})`,
      "--pin-grad": `radial-gradient(circle at 50% 35%, ${p.pin[0]}, ${p.pin[1]})`,
      "--wood-grad": `linear-gradient(${p.wood[0]}, ${p.wood[1]})`,
      "--pin-base": p.head[0], "--pin-hi": p.head[1], "--pin-dk": p.head[2],
    };
  }
  function vars(c, dark) {
    const a = accent((c || {}).accent);
    return Object.assign({
      "--clay": a.base, "--clay-rgb": rgb(a.base).join(", "), "--clay-soft": a.soft, "--clay-deep": a.deep, "--clay-tint": a.tint,
      "--on-clay": a.on, "--clay-text": textOn(a, dark), "--clay-link": linkOn(a),
    }, ropeVars(ropeOf(c)), pegVars(pegOf(c), a));
  }
  const setVars = (el, v) => { for (const k in v) el.style.setProperty(k, v[k]); };

  /* The rope as drawn: `at(x)` = its y at x. The strands are short slanted
   * strokes in one path, so the whole rope is a handful of elements. */
  function ropeSvg(W, at, k) {
    const s = k || 1, step = 5.2 * s, half = 1.9 * s, out = [];
    for (let x = step / 2; x < W; x += step) {
      const y = at(x), slope = (at(x + 1) - at(x - 1)) / 2;
      out.push(`M${(x - half).toFixed(1)},${(y + half - half * slope).toFixed(1)}L${(x + half).toFixed(1)},${(y - half + half * slope).toFixed(1)}`);
    }
    return out.join("");
  }

  /* ---------- on a page ---------- */
  function paint(c, opts) {
    const dark = !!(opts && opts.dark) && isDark(c);
    if (!g.document) return;
    const root = g.document.documentElement;
    setVars(root, vars(c, dark));
    if (opts && opts.dark) root.classList.toggle("dark", dark);
  }
  /* For the small windows: paint from the settings now, and again whenever
   * they change. `opts.dark` = the page has a dark version (graphite rope). */
  function follow(opts) {
    const T = g.__TAURI__;
    if (!T) return;
    const go = () => T.core.invoke("get_settings").then((s) => paint(JSON.parse(s || "{}"), opts)).catch(() => {});
    go();
    try { T.event.listen("settings:changed", go).catch(() => {}); } catch (e) {}
  }

  const LOOK = {
    ACCENTS, ROPES, PEGS, THEMES, accent, normHex, contrast, onColor, textOn, ropeOf, pegOf, presetOf, choose, isDark,
    ropeVars, pegVars, vars, setVars, ropeSvg, paint, follow,
  };
  g.LOOK = LOOK;
  if (typeof module !== "undefined" && module.exports) module.exports = LOOK;
  paint({}); // terracotta until the settings are read
})(typeof window !== "undefined" ? window : globalThis);
