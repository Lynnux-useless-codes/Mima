const TYRANO_CHEAT_ID: &str = "tyrano_cheat_ui";

const TYRANO_CHEATS: &[CheatDef] = &[CheatDef {
    id: TYRANO_CHEAT_ID,
    title: "TyranoScript Cheat Panel (F8)",
    description: "Adds an in-game F8 overlay to edit TyranoScript game/system/temp variables \
                  (f, sf, tf), add numeric values, filter by variable name or value, run expressions and jump to scenario labels.",
    note: "Press F8 in-game to open/close. Writes mima_tyrano_cheats.js next to index.html/\
           app.asar and patches index.html in place with a backup; uninstalling restores both. \
           Restart the game after changing.",
}];

const TYRANO_CHEAT_JS: &str = r##"/* Mima TyranoScript Cheat Panel */
(function () {
  "use strict";
  if (window.MimaTyranoCheatsInstalled) return;
  window.MimaTyranoCheatsInstalled = true;
  var tab = "f";
  var filter = "";

  function kag() {
    return window.TYRANO && TYRANO.kag ? TYRANO.kag : null;
  }
  function objs() {
    var k = kag();
    if (!k) return { f: {}, sf: {}, tf: {} };
    if (!k.stat) k.stat = {};
    if (!k.stat.f) k.stat.f = {};
    if (!k.variable) k.variable = {};
    if (!k.variable.sf) k.variable.sf = {};
    if (!k.variable.tf) k.variable.tf = {};
    return { f: k.stat.f, sf: k.variable.sf, tf: k.variable.tf };
  }
  function fmt(v) {
    if (typeof v === "string") return v;
    try { return JSON.stringify(v); } catch (e) { return String(v); }
  }
  function parseVal(s) {
    s = s.trim();
    if (s === "") return "";
    try { return JSON.parse(s); } catch (e) {}
    if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s);
    if (s === "true") return true;
    if (s === "false") return false;
    if (s === "null") return null;
    return s;
  }
  function save(kind) {
    var k = kag();
    if (kind === "sf" && k && k.saveSystemVariable) {
      try { k.saveSystemVariable(); } catch (e) {}
    }
  }
  function close() {
    var old = document.getElementById("mima-tyrano-cheats");
    if (old) old.remove();
  }
  function el(tag, css, text) {
    var n = document.createElement(tag);
    if (css) n.style.cssText = css;
    if (text !== undefined) n.textContent = text;
    return n;
  }
  function setVar(name, value) {
    var o = objs();
    if (tab === "f") {
      var k = kag();
      if (!k) return;
      if (!k.stat) k.stat = {};
      if (!k.stat.f) k.stat.f = {};
      k.stat.f[name] = value;
    } else {
      o[tab][name] = value;
      save(tab);
    }
  }
  function render() {
    close();
    var o = objs();
    var box = el("div",
      "position:fixed;right:16px;top:16px;z-index:2147483647;width:430px;max-height:88vh;" +
      "overflow:auto;background:#1e1e2e;color:#fff;padding:12px;border-radius:8px;" +
      "font:13px/1.4 monospace;box-shadow:0 4px 18px rgba(0,0,0,.65);text-align:left");
    box.id = "mima-tyrano-cheats";
    box.addEventListener("keydown", function (e) { e.stopPropagation(); }, false);
    box.addEventListener("keyup", function (e) { e.stopPropagation(); }, false);
    var head = el("div", "display:flex;justify-content:space-between;align-items:center;margin-bottom:8px");
    head.appendChild(el("b", "font-size:14px", "Mima TyranoScript Cheats (F8 closes)"));
    var closeBtn = el("button", "background:#45475a;color:#fff;border:0;border-radius:4px;padding:3px 8px;cursor:pointer", "Close");
    closeBtn.onclick = close;
    head.appendChild(closeBtn);
    box.appendChild(head);
    var tabs = el("div", "display:flex;gap:6px;margin-bottom:8px");
    [["f", "Game (f)"], ["sf", "System (sf)"], ["tf", "Temp (tf)"]].forEach(function (pair) {
      var b = el("button",
        "flex:1;padding:5px;border:0;border-radius:4px;cursor:pointer;color:#fff;background:" +
        (tab === pair[0] ? "#89b4fa;color:#111" : "#45475a"), pair[1]);
      b.onclick = function () { tab = pair[0]; render(); };
      tabs.appendChild(b);
    });
    box.appendChild(tabs);
    var commits = [];
    var tools = el("div", "display:flex;gap:6px;margin-bottom:8px");
    var search = el("input", "flex:1;min-width:0;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:4px 6px");
    search.placeholder = "Filter key or value…";
    search.value = filter;
    tools.appendChild(search);
    var applyBtn = el("button", "background:#a6e3a1;color:#111;border:0;border-radius:4px;padding:4px 8px;cursor:pointer;font-weight:bold", "Apply");
    applyBtn.title = "Apply all visible variable edits";
    applyBtn.onclick = function () {
      commits.forEach(function (c) { c.commit(); });
      save("sf");
      applyBtn.textContent = "Applied";
      setTimeout(function () {
        if (applyBtn.isConnected) applyBtn.textContent = "Apply";
      }, 1200);
    };
    tools.appendChild(applyBtn);
    var refresh = el("button", "background:#45475a;color:#fff;border:0;border-radius:4px;padding:4px 8px;cursor:pointer", "Refresh");
    refresh.onclick = render;
    tools.appendChild(refresh);
    box.appendChild(tools);
    var list = el("div", "max-height:46vh;overflow:auto;border:1px solid #45475a;border-radius:4px;padding:4px;margin-bottom:8px");
    function renderList() {
      list.textContent = "";
      commits = [];
      var data = objs();
      var keys = Object.keys(data[tab]).sort();
      var q = filter.trim().toLowerCase();
      var tokens = q ? q.split(/\s+/).filter(Boolean) : [];
      var shown = 0;
      keys.forEach(function (key) {
        var valueText = fmt(data[tab][key]);
        var hay = (key + " " + valueText).toLowerCase();
        if (tokens.some(function (t) { return hay.indexOf(t) < 0; })) return;
        if (shown++ >= 500) return;
        var row = el("div", "display:flex;align-items:center;gap:4px;padding:2px 0");
        var label = el("span", "flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap", key);
        label.title = key;
        row.appendChild(label);
        var input = el("input", "width:115px;background:#313244;color:#fff;border:1px solid #585b70;border-radius:3px;padding:2px 4px");
        input.value = valueText;
        function commit() {
          var v = parseVal(input.value);
          setVar(key, v);
          input.value = fmt(v);
        }
        commits.push({ key: key, commit: commit });
        input.onchange = commit;
        input.onkeydown = function (e) { if (e.key === "Enter") { e.preventDefault(); commit(); } };
        row.appendChild(input);
        if (typeof data[tab][key] === "number") {
          [100, 10000].forEach(function (add) {
            var b = el("button", "background:#45475a;color:#fff;border:0;border-radius:3px;padding:2px 5px;cursor:pointer", add === 100 ? "+100" : "+10k");
            b.onclick = function () {
              var next = Number(data[tab][key] || 0) + add;
              setVar(key, next);
              input.value = fmt(next);
            };
            row.appendChild(b);
          });
        }
        list.appendChild(row);
      });
      if (shown === 0) list.appendChild(el("div", "color:#a6adc8;padding:4px", "(no matches)"));
    }
    search.oninput = function () { filter = search.value; renderList(); };
    box.appendChild(list);
    renderList();
    var addRow = el("div", "display:flex;gap:4px;margin-bottom:8px");
    var keyIn = el("input", "width:120px;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:3px 5px");
    keyIn.placeholder = "new key";
    var valIn = el("input", "flex:1;min-width:0;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:3px 5px");
    valIn.placeholder = "value (number/true/JSON/text)";
    var addBtn = el("button", "background:#a6e3a1;color:#111;border:0;border-radius:4px;padding:3px 8px;cursor:pointer", "Add");
    addBtn.onclick = function () {
      var key = keyIn.value.trim();
      if (!key) return;
      setVar(key, parseVal(valIn.value));
      render();
    };
    addRow.appendChild(keyIn);
    addRow.appendChild(valIn);
    addRow.appendChild(addBtn);
    box.appendChild(addRow);
    box.appendChild(el("div", "color:#a6adc8;font-size:11px;line-height:1.35;margin-bottom:8px",
      "Edits change live variables immediately. On-screen labels refresh when the game next runs its own scripts; derived values (e.g. count_money % 10000) are recalculated from their source variable."));
    var evalRow = el("div", "display:flex;gap:4px;margin-bottom:6px");
    var evalIn = el("input", "flex:1;min-width:0;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:3px 5px");
    evalIn.placeholder = "expression, e.g. f.count_money = 999999";
    var evalBtn = el("button", "background:#f9e2af;color:#111;border:0;border-radius:4px;padding:3px 8px;cursor:pointer", "Run");
    evalBtn.onclick = function () {
      var k = kag();
      if (!k) return;
      var vars = objs();
      try {
        var fn = new Function("f", "sf", "tf", "mp", evalIn.value);
        var res = fn(vars.f, vars.sf, vars.tf, k.stat ? k.stat.mp : {});
        save("sf");
        if (res !== undefined) alert("= " + fmt(res));
      } catch (e) { alert("Error: " + e); }
    };
    evalRow.appendChild(evalIn);
    evalRow.appendChild(evalBtn);
    box.appendChild(evalRow);
    var jumpRow = el("div", "display:flex;gap:4px");
    var scenIn = el("input", "width:110px;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:3px 5px");
    scenIn.placeholder = "scenario (opt)";
    var targetIn = el("input", "flex:1;min-width:0;background:#313244;color:#fff;border:1px solid #585b70;border-radius:4px;padding:3px 5px");
    targetIn.placeholder = "jump label *…";
    var jumpBtn = el("button", "background:#cba6f7;color:#111;border:0;border-radius:4px;padding:3px 8px;cursor:pointer", "Jump");
    jumpBtn.onclick = function () {
      var k = kag();
      if (!k || !targetIn.value.trim()) return;
      try {
        k.ftag.startTag("jump", { storage: scenIn.value.trim(), target: targetIn.value.trim() });
        close();
      } catch (e) { alert("Jump failed: " + e); }
    };
    jumpRow.appendChild(scenIn);
    jumpRow.appendChild(targetIn);
    jumpRow.appendChild(jumpBtn);
    box.appendChild(jumpRow);
    document.body.appendChild(box);
  }

  window.addEventListener("keydown", function (e) {
    if (e.key === "F8") {
      e.preventDefault();
      e.stopPropagation();
      if (document.getElementById("mima-tyrano-cheats")) close(); else render();
    }
  }, true);
})();
"##;
