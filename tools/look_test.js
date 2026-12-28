"use strict";
/* node tools/look_test.js — the shared colour table (src/look.js). */
const fs = require("fs"), path = require("path");
const root = path.join(__dirname, "..");
const L = require(path.join(root, "src", "look.js"));
const read = (p) => fs.readFileSync(path.join(root, p), "utf8");
let bad = 0, n = 0;
const ok = (c, m) => { n++; if (!c) { bad++; console.log("FAIL " + m); } };
const eq = (a, b, m) => ok(JSON.stringify(a) === JSON.stringify(b), `${m}: ${JSON.stringify(a)} ≠ ${JSON.stringify(b)}`);

// The copy in Rust (native hint line) agrees.
const rs = read("src-tauri/src/main.rs").match(/fn accent_rgb[\s\S]*?\n}/)[0];
for (const id in L.ACCENTS) {
  const want = L.ACCENTS[id].base.slice(1);
  ok(id === "terra" ? rs.includes(`0x${want}`) : rs.includes(`"${id}" => 0x${want}`), `main.rs accent_rgb: ${id}`);
}
// No page keeps a table or a terracotta of its own.
for (const f of fs.readdirSync(path.join(root, "src")).filter((x) => /\.(html|js|css)$/.test(x) && x !== "look.js")) {
  const s = read("src/" + f);
  ok(!/#d97757|217, *119, *87|const ACCENTS|const PIN_COLORS/i.test(s), `${f}: a colour of its own`);
  if (f.endsWith(".html")) ok(/<head>[\s\S]*<script src="look\.js"><\/script>[\s\S]*<\/head>/.test(s), `${f}: look.js in the head`);
}

// Presets: text on the accent.
eq(["terra", "mint", "sky", "navy", "leica"].map((x) => L.accent(x).on), ["#ffffff", "#2b2a27", "#2b2a27", "#ffffff", "#ffffff"], "text on presets");
// Whatever is picked: readable on it, readable as text, visible on white.
const steps = ["00", "33", "66", "99", "cc", "ff"];
for (const r of steps) for (const g of steps) for (const b of steps) {
  const a = L.accent("#" + r + g + b);
  ok(L.contrast(a.base, a.on) >= 3, `${a.id}: text on it ${L.contrast(a.base, a.on).toFixed(2)}`);
  ok(L.contrast(a.base, "#ffffff") >= 1.35, `${a.id}: too pale`);
  ok(L.contrast(L.textOn(a, false), "#ffffff") >= 2.95, `${a.id}: as text`);
  ok(L.contrast(L.textOn(a, true), "#2b2e34") >= 3, `${a.id}: as text on dark`);
}
eq(L.accent("nonsense").id, "terra", "unknown accent");
eq(L.accent("#fff").id, "terra", "short hex is not a stored form");
eq([L.normHex("#ABC"), L.normHex("a1b2c3"), L.normHex("#12"), L.normHex("red")], ["#aabbcc", "#a1b2c3", "", ""], "normHex");
ok(L.accent("#ffffff").adjusted && !L.accent("#3366cc").adjusted, "adjusted");

// Settings from before v1.25.0 look the same.
for (const t in L.THEMES) eq([L.ropeOf({ theme: t }), L.pegOf({ theme: t }), L.presetOf({ theme: t })], [t, L.THEMES[t], t], "theme " + t);
eq(L.presetOf({}), "soft", "no settings");
eq(L.presetOf({ theme: "gone" }), "soft", "unknown theme");
// Mixing, and mixing back into a ready-made combination.
let c = { theme: "soft" };
Object.assign(c, L.choose(c, { rope: "graphite" }));
eq([L.ropeOf(c), L.pegOf(c), L.presetOf(c), L.isDark(c)], ["graphite", "accent", "", true], "graphite rope, accent pegs");
Object.assign(c, L.choose(c, { peg: "graphite" }));
eq(c, { theme: "graphite", rope: "", peg: "" }, "…with graphite pegs is the graphite theme");
Object.assign(c, L.choose(c, { rope: "linen" }));
eq([L.ropeOf(c), L.pegOf(c), L.isDark(c)], ["linen", "graphite", false], "linen rope keeps the pegs");

console.log(bad ? `${bad} of ${n} failed` : `look: ${n} checks passed`);
process.exit(bad ? 1 : 0);
