"use strict";
/* Several cards at once: the circle in a card's lower left corner (or
 * Ctrl+click) picks it, and from then on a plain click on any other card adds
 * that one. The numbers are the order they are pasted in; the bar at the
 * bottom gives way to one with the picked cards in a row, which are dragged
 * into order there — the order on the rope is not touched.
 *
 * What can be done depends on what is picked (`pickPlan`):
 *   text      joined into one text: paste / copy
 *   pics      collage; paste one after the other; copy as files
 *   files     paste / copy all of them together
 *   mixed     paste one after the other (Rust paste_parts); collage
 *   notes     merge into one note, opened for editing (`mergeNotes`)
 *
 * The selection lives only while the line is down (it holds the line down).
 * The page's globals (state, ui, t, invoke…) come from app.js / common.js. */
const picks = new Set(); // card / note ids, in the order they were picked
let lastPick = 0;        // when a card was last picked: the rest of a double-click is not a click of its own
let pickSep = "line";    // between joined texts: "line" | "blank"
try { if (localStorage.getItem("clipline.picksep") === "blank") pickSep = "blank"; } catch (e) {}

/* ---------- pure logic (tools/picks_test.js) ---------- */
const isTextCard = (c) => c.vis !== "image" && c.vis !== "file";
function pickPlan(list, notes, picOf) {
  if (notes) return "notes";
  const text = list.filter(isTextCard).length, pic = list.filter((c) => !isTextCard(c) && picOf(c)).length, file = list.length - text - pic;
  if (text === list.length) return "text";
  if (pic === list.length) return "pics";
  if (!text) return "files";
  return file ? "mixedFiles" : "mixed";
}
/* CRLF: plain Windows edit boxes don't break a line at a bare LF. */
const crlf = (s) => s.replace(/\r\n?|\n/g, "\r\n");
function joinTexts(list, sep) {
  return list.map((c) => crlf(c.text || "").replace(/(\r\n)+$/, "")).join(sep === "blank" ? "\r\n\r\n" : "\r\n");
}
/* What Rust pastes one after the other. Texts next to each other go as one; a
 * text next to a picture or a file gets a line of its own. */
function pasteParts(list, sep, picOf) {
  const out = [];
  let run = [];
  const flush = (more) => {
    if (!run.length) return;
    out.push({ kind: "text", text: (out.length ? "\r\n" : "") + joinTexts(run, sep) + (more ? "\r\n" : "") });
    run = [];
  };
  list.forEach((c) => {
    if (isTextCard(c)) { if (c.text) run.push(c); return; }
    flush(true);
    const p = picOf(c);
    if (p) out.push({ kind: "image", paths: [p] }); else out.push({ kind: "files", paths: (c.files || []).slice() });
  });
  flush(false);
  return out;
}
/* Several notes as one: the first keeps its title, the others' titles become
 * headings (unless that line is a to-do, a list item or a quote). */
function mergeBodies(bodies) {
  return bodies.map((b) => String(b || "").replace(/\r\n?/g, "\n").replace(/^(\s*\n)+/, "").replace(/\s+$/, "")).filter(Boolean).map((b, i) => {
    if (!i) return b;
    const nl = b.indexOf("\n"), head = nl < 0 ? b : b.slice(0, nl), rest = nl < 0 ? "" : b.slice(nl);
    if (/^\s*(#{2,6}\s|[-*+]\s|\d+[.)、]|\[[ xX]?\]|>|```|---)/.test(head)) return b;
    return "## " + head.replace(/^\s*#\s+/, "").trim() + rest;
  }).join("\n\n");
}
/* The reminder a merged note keeps: the earliest one still ahead. */
function mergeReminder(notes, now) {
  return notes.filter((n) => n.remindAt && n.remindAt > now).sort((a, b) => a.remindAt - b.remindAt)[0] || null;
}
if (typeof module !== "undefined" && module.exports) module.exports = { pickPlan, joinTexts, pasteParts, mergeBodies, mergeReminder };

/* ---------- picking ---------- */
function pickList() {
  const by = new Map((ui.deck === "notes" ? notesHere() : state.clips).map((x) => [x.id, x]));
  return [...picks].map((id) => by.get(id)).filter(Boolean);
}
function togglePick(id) {
  if (picks.has(id)) picks.delete(id); else picks.add(id);
  lastPick = Date.now();
  showPicks(); refreshModal();
}
function clearPicks() {
  if (!picks.size) return;
  picks.clear(); showPicks(); refreshModal();
}
/* Called by render(): cards may have been taken down meanwhile. */
function prunePicks() {
  if (picks.size) {
    const live = new Set(pickList().map((x) => x.id)), n = picks.size;
    [...picks].forEach((id) => { if (!live.has(id)) picks.delete(id); });
    if (picks.size !== n) refreshModal();
  }
  showPicks();
}
function addPick(card, item) {
  const b = document.createElement("button");
  b.className = "corner pick"; b.title = t("pickTip");
  b.addEventListener("click", (e) => { e.stopPropagation(); if (e.detail < 2 || Date.now() - lastPick > 600) togglePick(item.id); });
  card.appendChild(b);
  // Ahead of what else a click on the card means (copy, read, tick, a link…).
  const ours = (e) => !e.target.closest(".corner, .peg");
  card.addEventListener("click", (e) => {
    if (!ours(e)) return;
    const again = e.detail > 1 && Date.now() - lastPick < 600;
    if (!picks.size && !e.ctrlKey && !e.metaKey && !again) return;
    e.stopPropagation(); e.preventDefault();
    if (!$("ctx").hidden) hideCtx();
    if (again || dragSuppressed()) return;
    togglePick(item.id);
  }, true);
  card.addEventListener("dblclick", (e) => {
    if (ours(e) && (picks.size || Date.now() - lastPick < 600)) { e.stopPropagation(); e.preventDefault(); }
  }, true);
}

/* ---------- the numbers on the cards, and the bar ---------- */
function showPicks() {
  const order = new Map([...picks].map((id, i) => [id, i + 1])), on = picks.size > 0;
  stage.classList.toggle("picking", on);
  document.querySelectorAll("#cards .card").forEach((c) => {
    const b = c.querySelector(".corner.pick"); if (!b) return;
    const n = order.get(c.dataset.id) || 0;
    c.classList.toggle("picked", n > 0);
    b.innerHTML = n ? String(n) : ICONS.icon("check", 12);
  });
  $("pickBar").hidden = !on;
  if (on) fillPickBar();
}
function pickBtn(icon, label, tip, fn, main) {
  const b = document.createElement("button");
  b.className = "pillbtn" + (main ? " main" : ""); b.title = tip || "";
  b.innerHTML = (icon ? ICONS.icon(icon, 13) : "") + `<span>${escapeHtml(label)}</span>`;
  b.onclick = fn;
  $("pkActs").appendChild(b);
}
function fillPickBar() {
  const list = pickList(), n = list.length, plan = pickPlan(list, ui.deck === "notes", imagePathOf);
  $("pkN").textContent = t("pickN").replace("{n}", n);
  $("pkPrev").hidden = $("prev").style.visibility === "hidden"; $("pkNext").hidden = $("next").style.visibility === "hidden";
  $("pkPrev").title = t("prev"); $("pkNext").title = t("nextPage"); $("pkX").title = t("pickClear");
  fillPickRow(list);
  $("pkActs").innerHTML = "";
  if (plan === "notes") {
    if (n > 1) pickBtn("layers", t("pickMerge"), t("pickMergeTip"), () => mergePicked(list), true);
    else { const s = document.createElement("span"); s.className = "pk-hint"; s.textContent = t("pickMoreNotes"); $("pkActs").appendChild(s); }
    return;
  }
  const seq = plan === "pics" || plan === "mixed" || plan === "mixedFiles";
  const collage = plan === "pics" || plan === "mixed";
  if (collage) pickBtn("collage", t(plan === "mixed" ? "pickCollageMix" : "pickCollage"), t(plan === "mixed" ? "pickCollageMixTip" : "pickCollageTip"), () => openCollage(list), plan === "pics");
  pickBtn("paste", t(seq && n > 1 ? "pickSeq" : "pickPaste"), t(seq && n > 1 ? "pickSeqTip" : plan === "text" ? "pickPasteTip" : "pickPasteFilesTip"), () => pastePicked(list, plan), plan !== "pics");
  if (plan === "text" || plan === "pics" || plan === "files") pickBtn("copy", t("copy"), t(plan === "text" ? "pickCopyTip" : "pickCopyFilesTip"), () => copyPicked(list, plan));
  // Only where texts meet is there anything between them.
  if (list.some((c, i) => i && isTextCard(c) && isTextCard(list[i - 1]))) {
    pickBtn("", t(pickSep === "blank" ? "pickSepBlank" : "pickSepLine"), t("pickSepTip"), () => {
      pickSep = pickSep === "blank" ? "line" : "blank";
      try { localStorage.setItem("clipline.picksep", pickSep); } catch (e) {}
      fillPickBar();
    });
  }
}
function fillPickRow(list) {
  const row = $("pkRow"), at = row.scrollLeft, grew = list.length > row.children.length;
  row.innerHTML = "";
  row.title = list.length > 1 ? t("pickRowTip") : "";
  list.forEach((c, i) => {
    const d = document.createElement("div"); d.className = "pk-tile"; d.dataset.id = c.id;
    const p = ui.deck === "notes" ? "" : imagePathOf(c);
    if (p) {
      d.classList.add("pic"); d.innerHTML = `<img alt="" draggable="false">`;
      const im = d.querySelector("img");
      if (c.thumb) im.src = c.thumb; else fileThumb(p, 48).then((s) => { if (s) im.src = s; }).catch(() => {});
    } else if (c.vis === "file") { d.classList.add("file"); d.innerHTML = fileIconSvg((c.files || [])[0] || "", false, 22); }
    else if (c.vis === "color") { d.innerHTML = `<i></i>`; d.firstChild.style.background = (c.text || "").trim(); }
    else {
      d.classList.add("txt");
      d.textContent = ui.deck === "notes" ? MD.plain(MD.titleOf(c.body).text || "") || t("blankNote") : (c.text || "").trim().slice(0, 60);
      if (ui.deck === "notes") { const tt = tintOf(c.tint); d.style.background = tt.bg; d.style.color = tt.ink; }
    }
    const no = document.createElement("b"); no.textContent = i + 1; d.appendChild(no);
    const x = document.createElement("button"); x.className = "pk-x"; x.innerHTML = ICONS.icon("x", 9); x.title = t("pickOff");
    x.addEventListener("pointerdown", (e) => e.stopPropagation());
    x.addEventListener("click", (e) => { e.stopPropagation(); togglePick(c.id); });
    d.appendChild(x);
    sortTile(d, i);
    row.appendChild(d);
  });
  row.scrollLeft = grew ? row.scrollWidth : at; // the one just picked is in view
}
/* Drag a tile along the row; the others make room. */
const PK_PITCH = 50; // tile + gap (styles.css .pk-tile)
function sortTile(d, from) {
  d.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const row = $("pkRow"), tiles = [...row.children], sx = e.clientX, s0 = row.scrollLeft;
    let to = from, moved = false;
    try { d.setPointerCapture(e.pointerId); } catch (x) {}
    const move = (m) => {
      if (!moved && Math.abs(m.clientX - sx) < 4) return;
      moved = true; d.classList.add("held");
      const r = row.getBoundingClientRect();
      if (m.clientX < r.left + 16) row.scrollLeft -= 8; else if (m.clientX > r.right - 16) row.scrollLeft += 8;
      const dx = m.clientX - sx + row.scrollLeft - s0;
      d.style.transform = `translateX(${dx}px)`;
      to = Math.max(0, Math.min(tiles.length - 1, Math.round(from + dx / PK_PITCH)));
      tiles.forEach((o, i) => {
        if (o === d) return;
        const by = i > from && i <= to ? -PK_PITCH : i < from && i >= to ? PK_PITCH : 0;
        o.style.transform = by ? `translateX(${by}px)` : "";
      });
    };
    const up = (u) => {
      d.removeEventListener("pointermove", move); d.removeEventListener("pointerup", up); d.removeEventListener("pointercancel", up);
      if (!moved) return;
      if (u.type === "pointerup" && to !== from) {
        const ids = tiles.map((o) => o.dataset.id); // as shown, without cards that went away
        ids.splice(to, 0, ids.splice(from, 1)[0]);
        picks.clear(); ids.forEach((id) => picks.add(id));
      }
      showPicks();
    };
    d.addEventListener("pointermove", move); d.addEventListener("pointerup", up); d.addEventListener("pointercancel", up);
  });
}
function wirePickBar() {
  $("pkPrev").addEventListener("click", () => { ui.page--; render(); });
  $("pkNext").addEventListener("click", () => { ui.page++; render(); });
  $("pkX").innerHTML = ICONS.icon("x", 12);
  $("pkX").addEventListener("click", clearPicks);
}

/* ---------- what to do with them ---------- */
const filesOf = (c) => { const p = imagePathOf(c); return p ? [p] : c.files || []; };
function pastePicked(list, plan) {
  const parts = plan === "files" ? [{ kind: "files", paths: list.flatMap(filesOf) }] : pasteParts(list, pickSep, imagePathOf);
  clearPicks();
  invoke("paste_parts", { parts }).catch((e) => toast(String(e)));
}
function copyPicked(list, plan) {
  const go = plan === "text" ? invoke("copy_text", { text: joinTexts(list, pickSep) }) : invoke("copy_files", { paths: list.flatMap(filesOf) });
  go.then(() => { clearPicks(); toast(t("pickCopied").replace("{n}", list.length)); }).catch((e) => toast(String(e)));
}

/* ---------- notes merged into one ----------
 * Done by the main window, which owns the notes. The merged note is hung at
 * once in the place of the first one and opened for editing; the others come
 * off the rope without going into the bag (they are not finished). Undo — in
 * the editing window and on the line — hangs them back. */
function mergePicked(list) {
  if (list.reduce((n, x) => n + noteAtt(x).length, 0) > ATT_MAX) { toast(t("mergeAtt").replace("{n}", ATT_MAX)); return; }
  const ids = list.map((n) => n.id);
  clearPicks();
  if (IS_MAIN) mergeNotes(ids); else emit("notes:merge", { ids }).catch(() => {});
}
const merges = new Map(); // merged note id → {olds: [{n, at}], pins, was}
const mergedLook = (n) => JSON.stringify([n.body, n.tint || null, noteAtt(n), n.remindAt || null, n.repeat || null]);
function mergeNotes(ids) {
  const list = ids.map((id) => state.notes.find((n) => n.id === id)).filter(Boolean);
  if (list.length < 2) return;
  const first = list[0], gone = new Set(list), rem = mergeReminder(list, Date.now());
  const n = Object.assign(blankNote(first.scr), { tint: first.tint || null, body: mergeBodies(list.map((x) => x.body)), pinned: !!first.pinned });
  if (first.scr) n.scr = first.scr;
  if (first.x !== undefined) n.x = first.x;
  const att = list.flatMap((x) => noteAtt(x)); if (att.length) n.att = JSON.parse(JSON.stringify(att));
  if (rem) { n.remindAt = rem.remindAt; if (rem.repeat) n.repeat = rem.repeat; }
  const pins = state.desk.filter((d) => d.spec.kind === "note" && ids.includes(d.spec.ref)).map((d) => JSON.parse(JSON.stringify(d)));
  merges.set(n.id, { olds: list.map((x) => ({ n: x, at: state.notes.indexOf(x) })), pins, was: mergedLook(n) });
  if (merges.size > 10) merges.delete(merges.keys().next().value);
  state.notes = state.notes.filter((x) => x === first || !gone.has(x)).map((x) => (x === first ? n : x));
  save();
  if (!stage.classList.contains("up")) render();
  toastAction(t("merged").replace("{n}", list.length), t("undo"), () => unmerge(n.id), 8000);
  const lost = list.filter((x) => x.remindAt && x.remindAt > Date.now()).length > 1;
  openEditor(n, { merged: { n: list.length, lost }, caret0: true });
}
/* Whatever was changed in the merged note since is not thrown away: then it
 * stays as well. */
function unmerge(id) {
  const m = merges.get(id); if (!m) return;
  merges.delete(id);
  const n = state.notes.find((x) => x.id === id);
  if (n && mergedLook(n) === m.was) state.notes = state.notes.filter((x) => x !== n);
  m.olds.slice().sort((a, b) => a.at - b.at).forEach((o) => { if (!state.notes.includes(o.n)) state.notes.splice(Math.min(o.at, state.notes.length), 0, o.n); });
  save();
  if (!stage.classList.contains("up")) { ui.noAnim = true; render(); }
  m.pins.forEach((d) => {
    if (state.desk.some((x) => x.id === d.id)) return;
    state.desk.push(d);
    invoke("open_pin", { spec: d.spec, label: d.id, geom: d.w && d.h ? [d.x | 0, d.y | 0, d.w | 0, d.h | 0] : null, top: d.top !== false, at: false }).catch(() => {});
  });
  toast(t("unmerged"));
}
