// Find in page with the options Chromium's own search lacks: whole word,
// diacritics, regular expressions (`find.rs`). Runs in a world of its own in
// the page's main frame, apart from the page's scripts: they never see the
// search or this script's state. The highlights are part of the document,
// though: a page that reads them sees which text was found, and so mostly
// what was searched for. Each call is `(<this function>)(request)`:
//
//   { op: "find", text, match_case, whole_word, diacritics, regex, forward, next }
//       next: go to the next (forward) or previous match of the search on
//       hand; otherwise search anew, from the match in front or the top of
//       what is on screen. Returns { count, active, capped, error }.
//   { op: "stop", select }
//       Take the highlights away; with `select`, the match in front becomes
//       the page's selection, as Chromium does when its find bar closes.
//
// The page's text is read as it is shown: hidden text is left out, runs of
// white space are one space, characters that show nothing (soft hyphens,
// zero-width spaces and joiners) are left out, and blocks (paragraphs,
// cells, list items) are lines apart, so no match runs from one block
// into the next.
(request) => {
  const ALL = "magnetite-find";
  const ACTIVE = "magnetite-find-active";
  // Chromium's own colours for matches and the match in front.
  const CSS_TEXT =
    `::highlight(${ALL}) { background-color: #ffff00; color: #000; }` +
    `::highlight(${ACTIVE}) { background-color: #ff9632; color: #000; }`;
  // More matches than this are not marked (nor counted further): the page
  // would stall drawing them.
  const MAX = 10000;
  const SKIP = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "TEXTAREA", "SELECT", "IFRAME", "OBJECT", "title"]);
  // The marks "match diacritics" off looks past: accents of the Latin,
  // Greek and Cyrillic scripts, Hebrew points, Arabic vowel marks.
  const MARKS = /[̀-ͯ᪰-᫿᷀-᷿⃐-⃿︠-֑︯-ׇֽֿׁׂׅׄؐ-ًؚ-ٰٟۖ-ۜ۟-۪ۤۧۨ-ۭ]/g;
  // Letters with a stroke, which Unicode does not take apart into a letter
  // and a mark.
  const STROKES = { "ł": "l", "Ł": "L", "ø": "o", "Ø": "O", "đ": "d", "Đ": "D", "ħ": "h", "Ħ": "H" };
  // Characters that show nothing where they are: the soft hyphen in
  // "Donau&shy;dampf&shy;schiff", zero-width spaces and joiners.
  const UNSEEN = /[­​-‍⁠﻿]/g;
  const isUnseen = (c) => c === 0xad || (c >= 0x200b && c <= 0x200d) || c === 0x2060 || c === 0xfeff;
  const WORD = "[\\p{L}\\p{N}\\p{M}_]";

  const state = (globalThis.__magnetiteFind ??= { key: "", ranges: [], active: -1, capped: false, sheet: null });

  const folded = new Map();
  /** `ch` without its diacritics: "é" → "e", a lone accent → "". */
  const fold = (ch) => {
    let f = folded.get(ch);
    if (f === undefined) {
      f = ch.normalize("NFD").replace(MARKS, "").normalize("NFC");
      f = STROKES[f] ?? f;
      folded.set(ch, f);
    }
    return f;
  };
  const foldAll = (s) => Array.from(s, fold).join("");
  const isSpace = (c) => c === 32 || (c >= 9 && c <= 13) || c === 0xa0 || c === 0x202f || c === 0x3000 || (c >= 0x2000 && c <= 0x200a);

  /** The text nodes and line breaks (`<br>`) under `root`, in document order. */
  function textNodes(root, out) {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.nodeType === 1 && SKIP.has(n.nodeName) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (n.nodeType === 3 || n.nodeName === "BR") out.push(n);
      else if (n.shadowRoot) textNodes(n.shadowRoot, out);
    }
    return out;
  }

  /**
   * The page's text as shown, and for each of its characters where it
   * came from: `node[i]`, and `from[i]` to `to[i]` in that node's data.
   */
  function readPage(withoutMarks) {
    const blocks = new Map();
    const parentOf = (e) => e.parentElement ?? e.parentNode?.host ?? null;
    /** The nearest element around `el` that is not laid out inline. */
    const blockOf = (el) => {
      const passed = [];
      let block = document.documentElement;
      for (let e = el; e; e = parentOf(e)) {
        const known = blocks.get(e);
        if (known) {
          block = known;
          break;
        }
        passed.push(e);
        const display = getComputedStyle(e).display;
        if (display !== "inline" && display !== "contents") {
          block = e;
          break;
        }
      }
      for (const e of passed) blocks.set(e, block);
      return block;
    };
    const shown = new Map();
    const isShown = (el) => {
      let v = shown.get(el);
      if (v === undefined) shown.set(el, (v = el.checkVisibility({ visibilityProperty: true })));
      return v;
    };

    const nodes = [];
    const node = [];
    const from = [];
    const to = [];
    let text = "";
    let lastBlock = null;
    const push = (s, n, a, b) => {
      text += s;
      for (let k = 0; k < s.length; k++) {
        node.push(n);
        from.push(a);
        to.push(b);
      }
    };
    const breakLine = () => {
      if (text && !text.endsWith("\n")) push("\n", node.at(-1), to.at(-1), to.at(-1));
    };
    for (const t of textNodes(document.body ?? document.documentElement, [])) {
      if (t.nodeType === 1) {
        if (isShown(t)) breakLine();
        continue;
      }
      const parent = t.parentElement ?? t.parentNode?.host;
      if (!parent || !t.data || !isShown(parent)) continue;
      const block = blockOf(parent);
      if (block !== lastBlock) {
        breakLine();
        lastBlock = block;
      }
      const n = nodes.push(t) - 1;
      const data = t.data;
      for (let i = 0; i < data.length; ) {
        const c = data.codePointAt(i);
        const width = c > 0xffff ? 2 : 1;
        if (isSpace(c)) {
          if (text && !text.endsWith(" ") && !text.endsWith("\n")) push(" ", n, i, i + 1);
        } else if (isUnseen(c)) {
          // Part of the character before it, as a lone accent is.
          if (node.at(-1) === n) to[to.length - 1] = i + width;
        } else if (c < 0x80 || !withoutMarks) {
          push(data.slice(i, i + width), n, i, i + width);
        } else {
          const f = fold(data.slice(i, i + width));
          // A lone accent belongs to the letter before it.
          if (f) push(f, n, i, i + width);
          else if (node.at(-1) === n) to[to.length - 1] = i + width;
        }
        i += width;
      }
    }
    return { text, nodes, node, from, to };
  }

  /** The search as a regular expression, or a message why it is none. */
  function pattern(r) {
    let source = r.regex
      ? r.text
      : r.text.replace(UNSEEN, "").replace(/\s+/g, " ").replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
    if (!r.diacritics) source = foldAll(source);
    if (r.whole_word) {
      // A match may not begin or end inside a word: where its first (last)
      // character is part of a word, the one before (after) it is not.
      source = `(?:(?<!${WORD})|(?!${WORD}))(?:${source})(?:(?!${WORD})|(?<!${WORD}))`;
    }
    try {
      return new RegExp(source, r.match_case ? "gmu" : "gimu");
    } catch (e) {
      return String(e.message ?? e);
    }
  }

  function clear() {
    CSS.highlights.delete(ALL);
    CSS.highlights.delete(ACTIVE);
    state.ranges = [];
    state.active = -1;
    state.capped = false;
  }

  function show() {
    const range = state.ranges[state.active];
    if (!range) {
      CSS.highlights.delete(ACTIVE);
      return;
    }
    const active = new Highlight(range);
    active.priority = 1;
    CSS.highlights.set(ACTIVE, active);
    // Into view, as near the middle as the page scrolls.
    const inView = (b) => b.top >= 0 && b.bottom <= innerHeight && b.left >= 0 && b.right <= innerWidth;
    if (inView(range.getBoundingClientRect())) return;
    const el = range.startContainer.parentElement ?? range.startContainer.parentNode?.host;
    el?.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    const b = range.getBoundingClientRect();
    if (!inView(b)) {
      scrollBy({ top: b.top - innerHeight / 2 + b.height / 2, left: b.left < 0 || b.right > innerWidth ? b.left - innerWidth / 2 : 0, behavior: "instant" });
    }
  }

  function search(r) {
    const previous = state.ranges[state.active];
    clear();
    state.key = JSON.stringify([r.text, r.match_case, r.whole_word, r.diacritics, r.regex]);
    if (!r.text) return {};
    const re = pattern(r);
    if (typeof re === "string") return { error: re };
    const page = readPage(!r.diacritics);
    const ranges = state.ranges;
    const text = page.text;
    for (let m = re.exec(text); m; m = re.exec(text)) {
      const first = m.index;
      // Empty, or running from one block into the next (`foo\s+bar`): on
      // from the next character, where a match may still begin.
      if (!m[0] || m[0].includes("\n")) {
        re.lastIndex = first + (text.codePointAt(first) > 0xffff ? 2 : 1);
        continue;
      }
      if (ranges.length === MAX) {
        state.capped = true;
        break;
      }
      const last = first + m[0].length - 1;
      const range = document.createRange();
      range.setStart(page.nodes[page.node[first]], page.from[first]);
      range.setEnd(page.nodes[page.node[last]], page.to[last]);
      ranges.push(range);
    }
    if (!ranges.length) return {};
    const highlight = new Highlight();
    for (const range of ranges) highlight.add(range);
    CSS.highlights.set(ALL, highlight);
    if (!state.sheet) {
      state.sheet = new CSSStyleSheet();
      state.sheet.replaceSync(CSS_TEXT);
    }
    if (!document.adoptedStyleSheets.includes(state.sheet)) {
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, state.sheet];
    }
    // The match in front stays where it was while the search grows by a
    // letter; a new search starts at the top of what is on screen. (Ranges
    // in different shadow trees cannot be compared: such a match is passed.)
    const after = (range) => {
      try {
        return range.compareBoundaryPoints(Range.START_TO_START, previous) >= 0;
      } catch {
        return false;
      }
    };
    const start = previous ? ranges.findIndex(after) : ranges.findIndex((range) => range.getBoundingClientRect().bottom >= 0);
    state.active = start < 0 ? 0 : start;
    show();
    return {};
  }

  if (request.op === "stop") {
    const range = state.ranges[state.active];
    clear();
    state.key = "";
    if (state.sheet) document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== state.sheet);
    if (request.select && range && !range.collapsed) {
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
    }
    return {};
  }

  const key = JSON.stringify([request.text, request.match_case, request.whole_word, request.diacritics, request.regex]);
  let outcome = {};
  if (request.next && key === state.key && state.ranges.length) {
    const n = state.ranges.length;
    state.active = (state.active + (request.forward ? 1 : n - 1)) % n;
    show();
  } else {
    outcome = search(request);
  }
  return {
    count: state.ranges.length,
    active: state.active + 1,
    capped: state.capped,
    error: outcome.error ?? null,
  };
}
