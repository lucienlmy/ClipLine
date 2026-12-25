"use strict";
/* Keeping the notes the same in several line windows (notes on each screen).
 *
 * The main window owns the data and is the only one that saves it; every
 * other line window works on a copy. What travels is the difference to what
 * both sides last agreed on (`base`), field by field — so ticking a to-do on
 * one screen and a reminder firing in the main window at the same moment
 * don't undo each other. Patches are applied to the existing note objects,
 * so an open editor or a card being dragged keeps pointing at the right one.
 *
 * base  = SYNC.snap(state)          what both sides agree on
 * patch = SYNC.diff(base, state)    null when nothing changed; updates base
 * SYNC.apply(state, patch)          take over somebody else's changes
 * SYNC.rebase(base, patch)          …and count them as agreed on
 *
 * Fields starting with "_" are private to a window. */
(function (g) {
  const LISTS = ["notes", "done"];
  const fields = (o) => { const m = {}; for (const k in o) if (k[0] !== "_" && o[k] !== undefined) m[k] = JSON.stringify(o[k]); return m; };
  const copy = (o) => { const m = {}; for (const k in o) if (k[0] !== "_" && o[k] !== undefined) m[k] = JSON.parse(JSON.stringify(o[k])); return m; };
  const deskOf = (s) => (s.desk || []).map((d) => ({ id: d.id, spec: d.spec, top: d.top }));

  function snap(state) {
    const b = { cats: JSON.stringify(state.cats || []), desk: JSON.stringify(deskOf(state)) };
    LISTS.forEach((l) => { b[l] = { map: new Map((state[l] || []).map((o) => [o.id, fields(o)])), order: (state[l] || []).map((o) => o.id) }; });
    return b;
  }
  function diffList(b, list) {
    const set = [], seen = new Set(), del = [];
    list.forEach((o) => {
      seen.add(o.id);
      const old = b.map.get(o.id), now = fields(o);
      if (!old) { set.push({ id: o.id, add: true, set: copy(o) }); b.map.set(o.id, now); return; }
      const ch = {}, unset = [];
      let any = false;
      for (const k in now) if (old[k] !== now[k]) { ch[k] = JSON.parse(now[k]); any = true; }
      for (const k in old) if (!(k in now)) { unset.push(k); any = true; }
      if (any) { set.push({ id: o.id, set: ch, unset }); b.map.set(o.id, now); }
    });
    for (const id of [...b.map.keys()]) if (!seen.has(id)) { del.push(id); b.map.delete(id); }
    const order = list.map((o) => o.id), moved = order.length !== b.order.length || order.some((id, i) => id !== b.order[i]);
    b.order = order;
    return set.length || del.length || moved ? { set, del, order: moved ? order : null } : null;
  }
  /* `withDesk`: only the main window knows which cards are on the desktop. */
  function diff(base, state, withDesk) {
    const p = {};
    LISTS.forEach((l) => { const d = diffList(base[l], state[l] || []); if (d) p[l] = d; });
    const cats = JSON.stringify(state.cats || []);
    if (cats !== base.cats) { p.cats = JSON.parse(cats); base.cats = cats; }
    if (withDesk) { const desk = JSON.stringify(deskOf(state)); if (desk !== base.desk) { p.desk = JSON.parse(desk); base.desk = desk; } }
    return Object.keys(p).length ? p : null;
  }
  function sortBy(list, order, idOf) {
    const at = new Map(order.map((id, i) => [id, i]));
    // What the other side doesn't know yet stays in front, where new ones go.
    return list.map((o, i) => [at.has(idOf(o)) ? at.get(idOf(o)) : -1, i, o]).sort((a, b) => a[0] - b[0] || a[1] - b[1]).map((x) => x[2]);
  }
  function apply(state, p) {
    LISTS.forEach((l) => {
      const d = p[l]; if (!d) return;
      const byId = new Map(state[l].map((o) => [o.id, o]));
      let list = state[l].slice();
      d.set.forEach((e) => {
        const o = byId.get(e.id);
        if (o) { Object.assign(o, e.set); (e.unset || []).forEach((k) => delete o[k]); }
        else if (e.add) { const n = Object.assign({}, e.set); byId.set(e.id, n); list.unshift(n); }
      });
      if (d.del.length) { const gone = new Set(d.del); list = list.filter((o) => !gone.has(o.id)); }
      if (d.order) list = sortBy(list, d.order, (o) => o.id);
      state[l] = list;
    });
    if (p.cats) state.cats = p.cats;
    if (p.desk) state.desk = p.desk;
  }
  function rebase(base, p) {
    LISTS.forEach((l) => {
      const d = p[l], b = base[l]; if (!d) return;
      d.set.forEach((e) => {
        let f = b.map.get(e.id);
        if (!f) { if (!e.add) return; f = {}; b.map.set(e.id, f); b.order.unshift(e.id); }
        for (const k in e.set) f[k] = JSON.stringify(e.set[k]);
        (e.unset || []).forEach((k) => delete f[k]);
      });
      if (d.del.length) { const gone = new Set(d.del); d.del.forEach((id) => b.map.delete(id)); b.order = b.order.filter((id) => !gone.has(id)); }
      if (d.order) b.order = sortBy(b.order, d.order, (id) => id);
    });
    if (p.cats) base.cats = JSON.stringify(p.cats);
    if (p.desk) base.desk = JSON.stringify(p.desk);
  }
  const SYNC = { snap, diff, apply, rebase };
  if (typeof module !== "undefined" && module.exports) module.exports = SYNC; else g.SYNC = SYNC;
})(typeof window !== "undefined" ? window : globalThis);
