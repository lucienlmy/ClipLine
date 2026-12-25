// node tools/sync_test.js — two or three line windows sharing the notes (src/sync.js).
const S = require("../src/sync.js");
const assert = require("assert");
const clone = (x) => JSON.parse(JSON.stringify(x));
const strip = (s) => ({ notes: s.notes, done: s.done, cats: s.cats });

/* The protocol app.js runs: the main window (0) relays what others send. */
function world(state, n) {
  const w = Array.from({ length: n }, () => ({ state: clone(state) }));
  w.forEach((x) => { x.base = S.snap(x.state); x.inbox = []; });
  const main = w[0];
  const flushMain = () => { const p = S.diff(main.base, main.state, true); if (p) w.slice(1).forEach((x) => x.inbox.push(clone(p))); };
  return {
    w,
    save(i) {
      if (i === 0) return flushMain();
      const p = S.diff(w[i].base, w[i].state); if (p) main.inbox.push({ from: i, p: clone(p) });
    },
    deliver() {
      while (w.some((x) => x.inbox.length)) {
        while (main.inbox.length) {
          const { from, p } = main.inbox.shift();
          flushMain(); S.apply(main.state, p); S.rebase(main.base, p);
          w.slice(1).forEach((x, k) => { if (k + 1 !== from) x.inbox.push(clone(p)); });
        }
        w.slice(1).forEach((x) => { while (x.inbox.length) { const p = x.inbox.shift(); S.apply(x.state, p); S.rebase(x.base, p); } });
      }
    },
    same() { for (let i = 1; i < n; i++) assert.deepStrictEqual(strip(w[i].state), strip(main.state)); w.forEach((x) => assert.strictEqual(S.diff(x.base, x.state), null)); },
  };
}
const start = { notes: ["a", "b", "c"].map((id) => ({ id, body: id, ts: 1, remindAt: null })), done: [], cats: [{ tint: "blue", name: "" }], desk: [] };
const T = {
  "a tick on one screen and a reminder in the main window both survive"() {
    const x = world(start, 2);
    x.w[1].state.notes[0].body = "a ticked"; x.save(1);
    x.w[0].state.notes[0].fired = true; x.save(0);
    x.deliver(); x.same();
    assert.strictEqual(x.w[0].state.notes[0].body, "a ticked"); assert.strictEqual(x.w[1].state.notes[0].fired, true);
  },
  "the same objects are kept (an open editor stays valid)"() {
    const x = world(start, 2), n = x.w[1].state.notes[1];
    x.w[0].state.notes[1].tint = "red"; x.save(0); x.deliver();
    assert.strictEqual(x.w[1].state.notes[1], n); assert.strictEqual(n.tint, "red");
  },
  "a change not saved yet isn't lost when a patch comes in"() {
    const x = world(start, 2);
    x.w[1].state.notes[2].tint = "green"; // editor open, not saved
    x.w[0].state.notes[2].fired = true; x.save(0); x.deliver();
    x.save(1); x.deliver(); x.same();
    assert.strictEqual(x.w[0].state.notes[2].tint, "green"); assert.strictEqual(x.w[0].state.notes[2].fired, true);
  },
  "moving between screens, removing a field"() {
    const x = world(start, 3);
    Object.assign(x.w[1].state.notes[0], { scr: "B", x: 0.4 }); x.save(1); x.deliver(); x.same();
    delete x.w[2].state.notes[0].x; x.save(2); x.deliver(); x.same();
    assert.ok(!("x" in x.w[0].state.notes[0]) && x.w[0].state.notes[0].scr === "B");
  },
  "new, taken down, undone, reordered"() {
    const x = world(start, 3), s = x.w[1].state;
    s.notes.unshift({ id: "n", body: "new", ts: 2, _new: true }); x.save(1); x.deliver(); x.same2 = null;
    assert.ok(!("_new" in x.w[0].state.notes[0])); delete s.notes[0]._new; x.same();
    const before = s.notes.slice(), dn = s.done.slice();
    s.done.unshift(Object.assign({}, s.notes[1], { doneAt: 5 })); s.notes = s.notes.filter((_, i) => i !== 1); x.save(1); x.deliver(); x.same();
    s.notes = before; s.done = dn; x.save(1); x.deliver(); x.same();
    x.w[2].state.notes.reverse(); x.save(2); x.deliver(); x.same();
    assert.deepStrictEqual(x.w[0].state.notes.map((n) => n.id), ["c", "b", "a", "n"]);
  },
  "both sides add at once"() {
    const x = world(start, 3);
    x.w[1].state.notes.unshift({ id: "p", body: "p" }); x.save(1);
    x.w[0].state.notes.unshift({ id: "q", body: "q" }); x.save(0);
    x.w[2].state.cats.push({ tint: "red", name: "r" }); x.save(2);
    x.deliver();
    x.w.forEach((w) => assert.deepStrictEqual(w.state.notes.map((n) => n.id).sort(), ["a", "b", "c", "p", "q"]));
    x.w.forEach((w) => assert.strictEqual(w.state.cats.length, 2));
  },
  "random edits end up the same everywhere"() {
    let seed = 7; const rnd = (n) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed % n; };
    for (let round = 0; round < 200; round++) {
      const x = world(start, 3);
      for (let k = 0; k < 12; k++) {
        const i = rnd(3), s = x.w[i].state, r = rnd(6), n = s.notes[rnd(Math.max(1, s.notes.length))];
        if (r === 0) s.notes.unshift({ id: "x" + round + "-" + k, body: "x" });
        else if (r === 1 && n) s.notes = s.notes.filter((o) => o !== n);
        else if (r === 2 && n) n.body += k; else if (r === 3 && n) n.x = rnd(100) / 100;
        else if (r === 4) s.notes.reverse(); else if (n) delete n.x;
        x.save(i); x.deliver(); // one mouse: a change arrives before the next one is made
      }
      x.same();
    }
  },
};
let bad = 0;
for (const [name, f] of Object.entries(T)) { try { f(); console.log("ok  " + name); } catch (e) { bad++; console.log("BAD " + name + "\n" + e.stack); } }
process.exit(bad ? 1 : 0);
