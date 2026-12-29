// node tools/picks_test.js — several cards at once (src/picks.js): what can be
// done with a selection, how it is joined, how notes are merged.
const P = require("../src/picks.js");
let bad = 0;
const eq = (what, got, want) => { const ok = JSON.stringify(got) === JSON.stringify(want); if (!ok) bad++; console.log((ok ? "ok  " : "BAD ") + what + (ok ? "" : "\n  got  " + JSON.stringify(got) + "\n  want " + JSON.stringify(want))); };
const T = (text, vis) => ({ vis: vis || "text", text }), I = (path) => ({ vis: "image", path }), F = (...files) => ({ vis: "file", files });
const pic = (c) => (c.vis === "image" ? c.path : c.files && c.files.length === 1 && /\.(png|jpg)$/.test(c.files[0]) ? c.files[0] : "");
const plan = (...l) => P.pickPlan(l, false, pic), parts = (sep, ...l) => P.pasteParts(l, sep, pic);

eq("texts, links, colours", plan(T("a"), T("http://x", "link"), T("#fff", "color")), "text");
eq("pictures, also as files", plan(I("a.png"), F("b.jpg")), "pics");
eq("files with a picture", plan(I("a.png"), F("b.docx")), "files");
eq("a stack of pictures is files", plan(F("a.png", "b.png")), "files");
eq("text and picture", plan(T("a"), I("a.png")), "mixed");
eq("text and file", plan(T("a"), I("a.png"), F("b.docx")), "mixedFiles");
eq("notes", P.pickPlan([{ body: "x" }], true, pic), "notes");

eq("joined by line", P.joinTexts([T("a\n"), T("b\nc"), T("d\r\n\r\n")], "line"), "a\r\nb\r\nc\r\nd");
eq("joined by a blank line", P.joinTexts([T("a"), T("b")], "blank"), "a\r\n\r\nb");
eq("inner blank lines stay", P.joinTexts([T("a\n\nb"), T("  c")], "line"), "a\r\n\r\nb\r\n  c");

eq("text, picture, text", parts("line", T("a"), I("p.png"), T("b"), T("c")), [{ kind: "text", text: "a\r\n" }, { kind: "image", paths: ["p.png"] }, { kind: "text", text: "\r\nb\r\nc" }]);
eq("picture first and last", parts("blank", I("p.png"), T("a"), T("b"), I("q.png")), [{ kind: "image", paths: ["p.png"] }, { kind: "text", text: "\r\na\r\n\r\nb\r\n" }, { kind: "image", paths: ["q.png"] }]);
eq("files in between", parts("line", T("a"), F("b.docx", "c.pdf")), [{ kind: "text", text: "a\r\n" }, { kind: "files", paths: ["b.docx", "c.pdf"] }]);
eq("an empty text is nothing", parts("line", T(""), I("p.png")), [{ kind: "image", paths: ["p.png"] }]);

eq("titles become headings", P.mergeBodies(["周报\n- [ ] a", "\n会议\n1. b\n", "# 出差\nc"]), "周报\n- [ ] a\n\n## 会议\n1. b\n\n## 出差\nc");
eq("a to-do, list or quote as the first line stays", P.mergeBodies(["a", "- [ ] b", "[] c", "1. d", "> e", "### f"]), "a\n\n- [ ] b\n\n[] c\n\n1. d\n\n> e\n\n### f");
eq("empty notes add nothing", P.mergeBodies(["", "a", "  \n", "b"]), "a\n\n## b");
const at = (remindAt) => ({ remindAt });
eq("earliest reminder still ahead", P.mergeReminder([at(50), at(300), at(200), {}], 100), at(200));
eq("no reminder", P.mergeReminder([at(50), {}], 100), null);
if (bad) { console.log(bad + " failing"); process.exitCode = 1; }
