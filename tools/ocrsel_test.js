// node tools/ocrsel_test.js — the text window's selection logic (src/ocrsel.js)
const S = require("../src/ocrsel.js");
let bad = 0;
const eq = (got, want, what) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) { bad++; console.log(`✗ ${what}\n   got  ${a}\n   want ${b}`); } };

/* A line of text at (x, y), 20 px per CJK character, 10 per Latin letter. */
const line = (s, x, y) => {
  const out = []; let cx = x, sp = false;
  for (const m of s.matchAll(/[A-Za-z0-9.,:]+| |./gu)) {
    const t = m[0]; if (t === " ") { sp = true; cx += 8; continue; }
    const w = /[A-Za-z0-9]/.test(t) ? t.length * 10 : 20;
    out.push({ t, r: [cx, y, w, 20], sp }); sp = false; cx += w;
  }
  return out;
};
const P = S.build({ w: 400, h: 200, lines: [line("今天下午召开会议", 10, 10), line("Hello big world", 10, 40), line("结束", 10, 70)] });

eq(P.text, "今天下午召开会议\nHello big world\n结束", "text");
eq(P.words[8], { line: 1, a: 9, b: 14, x: 10, y: 40, w: 50, h: 20 }, "word box");
eq(S.wordAt(P, 35, 20), 1, "on a character");
eq(S.wordAt(P, 390, 55), 10, "right of a line → its last word");
eq(S.wordAt(P, 45, 500), 12, "below everything");
eq(S.wordAt(P, 390, 150, true), -1, "nothing near");
eq(S.wordAt(S.build({ lines: [] }), 1, 1), -1, "empty page");
eq(S.range(P, 9, 6), [6, 18], "backwards across lines");
eq(P.text.slice(...S.wholeWord(P, 5)), "召开", "Chinese word");
eq(P.text.slice(...S.wholeWord(P, 9)), "big", "Latin word");
eq(S.boxes(P, 6, 18), [{ x: 130, y: 10, w: 40, h: 20 }, { x: 10, y: 40, w: 88, h: 20 }], "one box per line");

// corrections
let t = P.text, s = S.identity(t);
const edit = (now, caret) => { s = S.carry(t, s, now, caret); t = now; };
const at = (a, b) => { const r = S.locate(s, a, b, t); return r && t.slice(...r); };
edit(t.replace("今天", "明天"));
eq(at(0, 2), "明天", "a corrected character is still found");
edit("【注意】" + t);
eq(at(0, 4), "明天下午", "text added in front");
edit(t.replace("Hello", "Hi"));
eq(at(9, 14), "Hi", "a shorter word");
edit(t.replace("Hi", "Greetings"));
eq(at(9, 18), "Greetings big", "a longer word");
edit(t.replace("\n结束", ""));
eq(at(25, 27), null, "deleted");
eq(s.length, t.length, "one number per character");
eq(S.origin(t, s, 1), 0, "caret in added text → first recognised one on the line");
eq(S.origin(t, s, t.indexOf("world") + 2), 20, "caret in a word");
eq(S.origin("a\n\nb", [0, 1, -1, 3], 2), -1, "caret on an empty line");
eq(S.carry("", [], "ab"), [-1, -1], "from nothing");
eq(S.carry("aaa", [0, 1, 2], "aa").length, 2, "repeated characters");

// typed over a word, one character at a time
t = "会议要求各单位"; s = S.identity(t);
["大要求各单位", "大会要求各单位", "大会要要求各单位", "大会要求要求各单位"].forEach((x, i) => edit(x, i + 1));
eq(at(0, 2), "大会要求", "typed over, with repeated characters");
eq(at(2, 4), "要求", "the word after it is itself");

// paragraphs
const J = S.build({ lines: [
  line("各单位要认真落实安全生产责任", 50, 10), line("制，确保现场作业安全。", 10, 40), line("二、工作要求如下：", 10, 70), line("The rig crew must check the gear", 10, 100), line("before work.", 10, 130), line("1.检查", 10, 160)] });
const j = S.join(J, J.text, S.identity(J.text));
eq(j.text, "各单位要认真落实安全生产责任制，确保现场作业安全。\n二、工作要求如下：\nThe rig crew must check the gear before work.\n1.检查", "paragraphs");
eq(j.src.length, j.text.length, "numbers after joining");
eq(j.text.slice(...S.locate(j.src, 15, 17)), "制，", "found after joining");

const C = S.build({ lines: [line("安全生产工作会议纪要全文如下所示", 90, 10), line("会议要求各单位认真落实安全生产责任制", 50, 40), line("并及时上报。", 10, 70)] });
eq(S.join(C, C.text, S.identity(C.text)).text, "安全生产工作会议纪要全文如下所示\n会议要求各单位认真落实安全生产责任制并及时上报。", "centred title");

console.log(bad ? `${bad} failed` : "ocrsel: all passed");
process.exit(bad ? 1 : 0);
