// The JSON viewer. Chromium shows a JSON document (`application/json`,
// `text/json`, any `…+json` type) as its plain text. Run in the page's main
// world once it has loaded (`json_viewer.rs`), this replaces that text with a
// tree that folds, a filter, jq, the raw text (pretty printed on request) and
// a copy button. Any other page, and JSON that does not parse, stays as it is.
// The data is `$json.data` in the DevTools console, the text `$json.text`.
// Called with the texts in the user's language, as JSON, and `jq(filter, text,
// done)`, which runs a jq filter on a JSON text and calls `done(kind, text)`.
((textsJson, jq) => {
  "use strict";
  const JSON_TYPE = /^(?:application\/(?:[\w.-]+\+)?json|text\/json)$/i;
  if (!JSON_TYPE.test(document.contentType) || !document.body || "$json" in window) return;
  const texts = JSON.parse(textsJson);
  const text = (document.body.querySelector(":scope > pre") ?? document.body).textContent ?? "";

  // The text of numbers that would not show as written (big integers, `1.0`,
  // `1e3`), by the object or array that holds them and their key there.
  const sources = new WeakMap();
  const isContainer = (v) => typeof v === "object" && v !== null;
  /** The values in `list`, the text of a JSON array; null if it is none. */
  const parse = (list) => {
    try {
      return JSON.parse(list, function (key, value, context) {
        if (typeof value === "number" && context && String(value) !== context.source) {
          let keys = sources.get(this);
          if (!keys) sources.set(this, (keys = new Map()));
          keys.set(key, context.source);
        }
        return value;
      });
    } catch {
      return null;
    }
  };
  // The document in an array, so that the top value has a holder too.
  const page = parse(`[${text}]`);
  if (page?.length !== 1) return;
  window.$json = { data: page[0], text };
  // What the tree shows, and the array that holds it: the document, or what
  // jq made of it.
  let root = page;
  let data = page[0];

  /** The only value of `holder`, indented. */
  const pretty = (holder) =>
    isContainer(holder[0])
      ? JSON.stringify(
          holder[0],
          function (key, value) {
            const source = sources.get(this)?.get(key);
            return source === undefined ? value : JSON.rawJSON(source);
          },
          2,
        )
      : (sources.get(holder)?.get("0") ?? JSON.stringify(holder[0]));

  const el = (tag, className, content) => {
    const e = document.createElement(tag);
    if (className) e.className = className;
    if (content !== undefined) e.textContent = content;
    return e;
  };
  /** The keys of `v`, an object or array, and how many there are: an
   * array's are its indexes, made one at a time by `key`. */
  const keysOf = (v) => {
    const keys = Array.isArray(v) ? null : Object.keys(v);
    return { length: keys ? keys.length : v.length, key: (i) => (keys ? keys[i] : String(i)) };
  };
  const empty = (v) => {
    for (const _ in v) return false;
    return true;
  };
  /** How a value that holds nothing else reads: as in the JSON. */
  const written = (holder, key, value) =>
    typeof value === "number"
      ? (sources.get(holder)?.get(key) ?? String(value))
      : typeof value === "string"
        ? JSON.stringify(value)
        : String(value);

  // The filter: lower case, "" for none. `inside` says which objects and
  // arrays hold a match, `own` which objects have one among their own
  // entries (a key, or a value that is no object or array), both found once
  // per filter.
  let query = "";
  let inside = new WeakMap();
  let own = new WeakMap();
  const hit = (s) => query !== "" && s.toLowerCase().includes(query);
  // A string matches by its text, not as written with quotes and escapes.
  const matches = (holder, key, value, keyed) =>
    (keyed && hit(key)) ||
    (!isContainer(value) && hit(typeof value === "string" ? value : written(holder, key, value)));
  const search = (value) => {
    const keyed = !Array.isArray(value);
    const { length, key: keyAt } = keysOf(value);
    let found = false;
    let mine = false;
    for (let i = 0; i < length; i++) {
      const key = keyAt(i);
      const child = value[key];
      const deeper = isContainer(child) && search(child);
      const match = matches(value, key, child, keyed);
      mine = mine || match;
      found = match || deeper || found;
    }
    inside.set(value, found);
    if (keyed) own.set(value, mine);
    return found;
  };
  /** `s` into `parent`, with what the filter matches marked. */
  const put = (parent, s) => {
    const lower = s.toLowerCase();
    if (!query || lower.length !== s.length) return parent.append(s);
    let at = 0;
    for (let i = lower.indexOf(query); i >= 0; i = lower.indexOf(query, at)) {
      parent.append(s.slice(at, i), el("mark", "", s.slice(i, i + query.length)));
      at = i + query.length;
    }
    parent.append(s.slice(at));
  };

  // Which objects and arrays start open: all in a small document, none in a
  // big one; with a filter, those that hold a match.
  const count = (value, limit) => {
    let n = 0;
    const walk = (v) => {
      n += 1;
      if (!isContainer(v)) return;
      for (const key in v) {
        if (n > limit) return;
        walk(v[key]);
      }
    };
    walk(value);
    return n;
  };
  const opensSmall = () => {
    const small = count(data, 3000) <= 3000;
    return () => small;
  };
  let opens = opensSmall();

  // Rows go in at most this many at a time, also at the top: a "Show more"
  // row after them puts in the next ones.
  const STEP = 500;

  // The most entries an object with a match of its own may have to show
  // whole: a record. A bigger one, such as a map keyed by id or name, is
  // filtered, so its matches stay in view.
  const WHOLE_MAX = 50;

  /** The rows of the entries of `value` into `parent`, from its entry
   * `from` on; with a filter only those that match or hold a match, unless
   * `all`. An object of at most `WHOLE_MAX` entries with a match of its own
   * (`own`) shows all its entries, so a matching record is read whole: an
   * object or array beside the match that holds none shows everything once
   * opened, one that holds a match is filtered as usual. */
  const fill = (parent, value, all, from = 0) => {
    const keyed = !Array.isArray(value);
    const { length, key: keyAt } = keysOf(value);
    const whole = query !== "" && keyed && length <= WHOLE_MAX && own.get(value) === true;
    let rows = 0;
    for (let i = from; i < length; i++) {
      const key = keyAt(i);
      const child = value[key];
      const holds = isContainer(child) && inside.get(child) === true;
      const shown = all || whole || !query || matches(value, key, child, keyed) || holds;
      if (!shown) continue;
      if (rows === STEP) {
        parent.append(more(parent, value, all, i));
        return;
      }
      parent.append(node(value, key, child, keyed, all || (query !== "" && keyed && hit(key)) || (whole && !holds), all));
      rows += 1;
    }
  };

  /** The "Show more" row: the rows of `value` from its entry `from` on. */
  const more = (parent, value, all, from) => {
    const line = el("div", "line more");
    const show = el("button", "", texts.more);
    show.type = "button";
    show.addEventListener("click", () => {
      line.remove();
      fill(parent, value, all, from);
      // The keyboard goes on at the next "Show more", if there is one.
      const next = parent.lastElementChild;
      if (next?.matches(".more")) next.querySelector("button").focus();
    });
    line.append(el("span", "spacer"), show);
    return line;
  };

  /** A row for `value`, `key` of `holder`, and the rows inside it. `all`:
   * show everything in it, whatever the filter says. `free`: the row is
   * itself shown whatever the filter says (its holder's rows were filled
   * with `all`), so it opens as in the unfiltered tree. */
  const node = (holder, key, value, keyed, all, free) => {
    const wrap = el("div", "node");
    const line = el("div", "line");
    wrap.append(line);
    const label = el("span", keyed ? "key" : "index");
    // An array's indexes are not searched: nothing to mark in them.
    if (keyed) put(label, key);
    else label.append(key);
    const colon = el("span", "colon", ":");
    if (!isContainer(value) || empty(value)) {
      const kind = isContainer(value) ? "empty" : value === null ? "null" : typeof value;
      const shown = el("span", `value ${kind}`);
      const writtenText = isContainer(value) ? (Array.isArray(value) ? "[]" : "{}") : written(holder, key, value);
      const into = kind === "string" && /^"https?:\/\/[^\s"]+"$/.test(writtenText) ? el("a") : shown;
      if (into !== shown) {
        into.href = value;
        shown.append(into);
      }
      if (kind === "string") {
        // The quotes are not part of what the filter looks at.
        into.append('"');
        put(into, writtenText.slice(1, -1));
        into.append('"');
      } else {
        put(into, writtenText);
      }
      line.append(el("span", "spacer"), label, colon, shown);
      return wrap;
    }
    // The arrow is a button, for the keyboard; a click anywhere on the row
    // that selects nothing opens or closes it too.
    const toggle = el("button", "toggle");
    toggle.type = "button";
    toggle.setAttribute("aria-label", key);
    const size = Array.isArray(value) ? `[${value.length}]` : `{${Object.keys(value).length}}`;
    line.classList.add("folds");
    line.append(toggle, label, colon, el("span", "count", size));
    let children = null;
    const open = (on) => {
      toggle.setAttribute("aria-expanded", String(on));
      if (on && !children) {
        children = el("div", "children");
        fill(children, value, all);
        wrap.append(children);
      }
      if (children) children.hidden = !on;
    };
    line.addEventListener("click", () => {
      if (getSelection().isCollapsed) open(toggle.getAttribute("aria-expanded") !== "true");
    });
    open(query && !free ? inside.get(value) === true : opens());
    return wrap;
  };

  // The page: a bar, then the tree or the raw text.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    :root { color-scheme: light dark;
      --bg: light-dark(#ffffff, #1c1c1e); --fg: light-dark(#1d1d1f, #e5e5e7);
      --bar: light-dark(#f5f5f7, #242426); --line: light-dark(#e3e3e8, #333336);
      --muted: light-dark(#7c7c82, #8e8e94); --hover: light-dark(#0000000a, #ffffff0d);
      --key: light-dark(#7a3fc4, #c9a5ff); --string: light-dark(#18794e, #7ddb9a);
      --number: light-dark(#0b5cad, #7ab8ff); --literal: light-dark(#b4232b, #ff8a80);
      --mark: light-dark(#ffe58f, #7a5a00); --accent: light-dark(#0b5cad, #7ab8ff); }
    html, body { margin: 0; background: var(--bg); color: var(--fg); }
    body { font: 13px/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace; }
    .bar { position: sticky; top: 0; z-index: 1; display: flex; flex-wrap: wrap; align-items: center; gap: 6px;
      padding: 6px 10px; background: var(--bar); border-bottom: 1px solid var(--line); font: 12px system-ui, sans-serif; }
    .bar button, .bar input[type="search"] { font: inherit; color: inherit; border: 1px solid var(--line);
      border-radius: 6px; background: var(--bg); padding: 3px 9px; }
    .bar button:hover { background: var(--hover); }
    .bar button[aria-pressed="true"] { border-color: var(--accent); color: var(--accent); }
    .bar input[type="search"] { width: 180px; }
    .bar input[type="checkbox"] { margin: 0; }
    .bar label { display: flex; align-items: center; gap: 4px; }
    .bar .gap { flex: 1; }
    .bar .jq { flex-basis: 100%; display: flex; flex-direction: column; gap: 4px; }
    .bar .jq input { width: auto; font: 13px ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace; }
    .bar .jq [role="alert"] { color: var(--literal); overflow-wrap: anywhere; }
    .bar .jq [role="alert"]:empty { display: none; }
    .bar [hidden] { display: none; }
    .tree { padding: 8px 10px 24px; }
    .children { padding-left: 16px; }
    .line { display: flex; align-items: baseline; gap: 6px; padding: 0 4px; border-radius: 4px; }
    .line:hover { background: var(--hover); }
    .folds { cursor: pointer; }
    .toggle, .spacer { flex: none; width: 10px; padding: 0; border: 0; background: none; font: inherit; color: var(--muted); }
    .toggle::before { content: "▸"; }
    .toggle[aria-expanded="true"]::before { content: "▾"; }
    .key { color: var(--key); }
    .index, .colon, .count, .empty { color: var(--muted); }
    .colon { margin-left: -6px; }
    .value { white-space: pre-wrap; overflow-wrap: anywhere; min-width: 0; }
    .string, .string a { color: var(--string); }
    .number { color: var(--number); }
    .boolean, .null { color: var(--literal); }
    mark { background: var(--mark); color: inherit; border-radius: 2px; }
    .more button { font: 12px system-ui, sans-serif; color: var(--accent); border: 0; background: none;
      padding: 2px 0; cursor: pointer; }
    .more button:hover { text-decoration: underline; }
    .nothing { color: var(--muted); padding: 4px; font-family: system-ui, sans-serif; }
    .raw { margin: 0; padding: 10px; white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
  `);
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];

  const button = (label) => {
    const b = el("button", "", label);
    b.type = "button";
    return b;
  };
  const showTree = button(texts.json);
  const showRaw = button(texts.raw);
  const filter = el("input");
  filter.type = "search";
  filter.placeholder = texts.filter;
  filter.setAttribute("aria-label", texts.filter);
  const jqButton = button(texts.jq_button);
  const jqField = el("input");
  jqField.type = "search";
  jqField.placeholder = ".[] | select(.id == 1)";
  jqField.spellcheck = false;
  jqField.setAttribute("autocapitalize", "off");
  jqField.setAttribute("aria-label", texts.jq_filter);
  const jqError = el("div");
  jqError.setAttribute("role", "alert");
  const jqRow = el("div", "jq");
  jqRow.append(jqField, jqError);
  const expand = button(texts.expand_all);
  const collapse = button(texts.collapse_all);
  const prettyLabel = el("label");
  const prettyBox = el("input");
  prettyBox.type = "checkbox";
  prettyLabel.append(prettyBox, texts.pretty);
  const copyButton = button(texts.copy);
  const bar = el("div", "bar");
  bar.append(showTree, showRaw, filter, jqButton, expand, collapse, prettyLabel, el("span", "gap"), copyButton, jqRow);
  const tree = el("div", "tree");
  const raw = el("pre", "raw");

  const draw = () => {
    inside = new WeakMap();
    own = new WeakMap();
    tree.replaceChildren();
    if (root.length === 0) {
      tree.append(el("div", "nothing", texts.jq_no_result));
      return;
    }
    // A document that is one value, or an empty object or array: one row,
    // without a key.
    const single = !isContainer(data) || empty(data);
    if (query && !single) search(data);
    if (query && (single ? !matches(root, "0", data, false) : !inside.get(data))) {
      tree.append(el("div", "nothing", texts.no_match));
    } else if (single) {
      const row = node(root, "0", data, false, true);
      row.querySelector(".index").remove();
      row.querySelector(".colon").remove();
      tree.append(row);
    } else {
      fill(tree, data, false);
    }
  };
  let jqOpen = false;
  const view = (inTree) => {
    showTree.setAttribute("aria-pressed", String(inTree));
    showRaw.setAttribute("aria-pressed", String(!inTree));
    tree.hidden = !inTree;
    raw.hidden = inTree;
    for (const e of [filter, jqButton, expand, collapse]) e.hidden = !inTree;
    jqButton.setAttribute("aria-pressed", String(jqOpen));
    jqRow.hidden = !inTree || !jqOpen;
    prettyLabel.hidden = inTree;
  };
  const showRawText = () => (raw.textContent = prettyBox.checked ? pretty(page) : text);

  showTree.addEventListener("click", () => view(true));
  showRaw.addEventListener("click", () => view(false));
  prettyBox.addEventListener("change", showRawText);
  let typing = 0;
  filter.addEventListener("input", () => {
    clearTimeout(typing);
    typing = setTimeout(() => {
      query = filter.value.trim().toLowerCase();
      draw();
    }, 150);
  });
  expand.addEventListener("click", () => {
    opens = () => true;
    draw();
  });
  collapse.addEventListener("click", () => {
    opens = () => false;
    draw();
  });

  /** The tree of `values`: one as itself, several as a list. */
  const show = (values) => {
    if (values === root) return;
    root = values.length > 1 ? [values] : values;
    data = root[0];
    opens = opensSmall();
    draw();
  };
  // Only the answer to the last filter counts.
  let run = 0;
  const runJq = () => {
    const mine = ++run;
    jqError.textContent = "";
    const wanted = jqField.value.trim();
    if (!wanted || !jqOpen) return show(page);
    jq(wanted, text, (kind, answer) => {
      if (mine !== run) return;
      const values = kind === "results" ? parse(answer) : null;
      if (values) show(values);
      else jqError.textContent = kind === "error" ? answer : (texts[kind] ?? texts.jq_not_json);
    });
  };
  // `search` fires on Enter and on the field's own clear button.
  jqField.addEventListener("search", runJq);
  // Emptied by typing, it fires no `search`.
  jqField.addEventListener("input", () => {
    if (!jqField.value) runJq();
  });
  jqButton.addEventListener("click", () => {
    jqOpen = !jqOpen;
    view(true);
    if (jqOpen) jqField.focus();
    runJq();
  });

  // Not every page may use the clipboard API (only secure ones, with
  // focus): the old way, from a selected text, works on every page.
  const copyText = async (s) => {
    try {
      await navigator.clipboard.writeText(s);
      return true;
    } catch {
      const area = el("textarea");
      area.value = s;
      area.style.cssText = "position:fixed;opacity:0;pointer-events:none";
      document.body.append(area);
      area.select();
      const copied = document.execCommand("copy");
      area.remove();
      copyButton.focus();
      return copied;
    }
  };
  let reset = 0;
  copyButton.addEventListener("click", async () => {
    const copied = await copyText(raw.hidden ? (root.length ? pretty(root) : "") : raw.textContent);
    copyButton.textContent = copied ? texts.copied : texts.copy_failed;
    clearTimeout(reset);
    reset = setTimeout(() => (copyButton.textContent = texts.copy), 1500);
  });

  const body = el("body");
  body.append(bar, tree, raw);
  document.body.replaceWith(body);
  showRawText();
  draw();
  view(true);
  console.info(texts.console);
})
