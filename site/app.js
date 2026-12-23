"use strict";

const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];
const demo = $("#demo");
const tabs = $$(".tabs button");
const pages = [
  [
    ["M", "src/routes.rs", [
      "@@ -41,5 +41,6 @@ fn search(",
      "     let mut paths = Vec::new();",
      "     for route in routes {",
      "-        paths.push(route);",
      "+        if route.is_open() {",
      "+            paths.push(route);",
      "+        }",
      "     }",
      "     paths",
    ]],
    ["M", "src/map.rs", [
      "@@ -8,4 +8,4 @@ impl Map {",
      "     pub fn zoom(&mut self) {",
      "-        self.level += 1;",
      "+        self.level = 12;",
      "     }",
      " }",
    ]],
    ["A", "tests/routes.rs", [
      "@@ -0,0 +1,5 @@",
      "+#[test]",
      "+fn hides_closed_routes() {",
      "+    let result = search();",
      "+    assert!(result.is_empty());",
      "+}",
    ]],
    ["?", "notes.md", ["# Маршруты", "", "Проверить обход закрытых троп", "после обновления карты."]],
  ],
  [],
  [],
  [
    ["●", "feat/routes", ["~/atlas", "HEAD a924f1a", "", "Index      1", "Disk       2", "Untracked  1", "", " M src/routes.rs", " M src/map.rs", " A tests/routes.rs"]],
    ["○", "main", ["~/atlas-main", "HEAD 42b9031", "", "Clean working tree", "origin/main · ↑0 ↓0"]],
    ["○", "fix/markers", ["~/atlas-markers", "HEAD 7b515ba", "", "Index      0", "Disk       1", "", " M src/marker.rs"]],
  ],
];

// The sample uses references to the same commits on each branch. The two
// counts in Compare describe these branches, not necessarily their upstreams.
const tiles = ["42b9031", "Map tiles", [
  ["A", "src/cache.rs", ["@@ -0,0 +1,3 @@", "+fn key(x: u32, y: u32) -> u64 {", "+    (x as u64) << 32 | y as u64", "+}"]],
]];
const markers = ["7b515ba", "Add markers", [
  ["A", "src/marker.rs", ["@@ -0,0 +1,3 @@", "+pub struct Marker {", "+    pub label: String,", "+}"]],
]];
const zoom = ["1946a7c", "Zoom limits", [
  ["M", "src/map.rs", ["@@ -7,3 +7,3 @@", "-const LIMIT: u8 = 8;", "+const LIMIT: u8 = 16;"]],
]];
const routes = ["a924f1a", "Route search", [
  ["M", "src/routes.rs", ["@@ -9,2 +9,3 @@", "-fn routes() -> Vec<Route> {", "+fn search() -> Vec<Route> {", "+    let mut paths = Vec::new();"]],
  ["A", "tests/search.rs", ["@@ -0,0 +1,4 @@", "+#[test]", "+fn default_search() {", "+    assert!(search().is_empty());", "+}"]],
]];
const trails = ["d2392d1", "Trail layers", [
  ["M", "src/routes.rs", ["@@ -9,1 +9,1 @@", "-fn routes() -> Vec<Route> {", "+fn trails() -> Vec<Route> {"]],
]];
const contours = ["af30fd0", "Contour lines", [
  ["M", "src/map.rs", ["@@ -7,1 +7,1 @@", "-const LIMIT: u8 = 8;", "+const LIMIT: u8 = 20;"]],
]];
const docs = ["2713ca0", "Document API", [
  ["M", "README.md", ["@@ -4,1 +4,2 @@", " # Atlas", "+Trail layers and contours"]],
]];
const labels = ["9af17cc", "Map labels", [
  ["M", "src/marker.rs", ["@@ -8,1 +8,1 @@", "-label.trim()", "+label.trim_start()"]],
]];
const labelsTest = ["be34fd9", "Test labels", [
  ["A", "tests/labels.rs", ["@@ -0,0 +1,4 @@", "+#[test]", "+fn trim_leading_space() {", "+    assert_eq!(name(\" a \"), \"a \");", "+}"]],
]];
const local = {
  "feat/routes": [routes, zoom, markers, tiles],
  develop: [docs, contours, trails, markers, tiles],
  main: [tiles],
  "fix/markers": [markers, tiles],
};
const remote = {
  "origin/feat/routes": [labels, markers, tiles],
  "origin/develop": [contours, trails, markers, tiles],
  "origin/main": [tiles],
  "origin/fix/markers": [markers, tiles],
};
let current = "feat/routes";
let fetched = false;
let scope = 0;
const panes = $("#panes");
const modal = $("#walkthrough");
const code = $("#code");
const comparePanel = $("#comparison");
const upstream = () => "origin/" + current;
const branchCommits = (name) => local[name] || remote[name];
const publication = (item, branch = current) =>
  (remote[branch] || remote["origin/" + branch]).includes(item) ? "Published" : "Not pushed";
const only = (left, right) => branchCommits(left).filter(item => !branchCommits(right).includes(item));

function element(tag, label) {
  const node = document.createElement(tag);
  node.textContent = label;
  return node;
}

function exampleButton(label, act) {
  const button = element("button", label);
  button.addEventListener("click", act);
  return button;
}

function choices(target, labels, selected, pick) {
  target.replaceChildren(...labels.map((label, index) => {
    const button = exampleButton(label, () => {
      markChoice(target, index);
      pick(index);
    });
    button.setAttribute("aria-pressed", index === selected);
    return button;
  }));
}

function markChoice(target, index) {
  [...target.children].forEach((el, i) => el.setAttribute("aria-pressed", i === index));
}

function showExample(title, ...nodes) {
  if (commands.contains(document.activeElement)) actions.focus({preventScroll: true});
  setMenu(false);
  $("#example-title").textContent = title;
  $("#example").replaceChildren(...nodes);
  if (!modal.open) modal.showModal();
  else if (!modal.contains(document.activeElement)) $("#close-example").focus({preventScroll: true});
  modal.scrollTop = 0;
}

function updateProject() {
  $("#branch").lastChild.textContent = current + " ▾";
  $("#commit").lastChild.textContent = "Commit to " + current;
  $("#sync").title = "Синхронизация с " + upstream() + " (F4)";
  $("#delta").textContent = "↑" + only(current, upstream()).length + " ↓" + only(upstream(), current).length;
  pages[1] = local[current];
  pages[3][0][1] = current;
  pages[3][0][2][1] = "HEAD " + local[current][0][0];
  pages[2] = Object.keys(scope ? remote : local)
    .filter(name => name !== current)
    .map(name => [scope ? "☁" : "⑂", name]);
  $("#scope button:first-child").setAttribute("aria-pressed", !scope);
  $("#scope button:last-child").setAttribute("aria-pressed", !!scope);
}

function showBranches(nextScope = 0, target) {
  setMenu(false);
  if (modal.open) modal.close();
  scope = nextScope;
  updateProject();
  selected[2] = Math.max(0, pages[2].findIndex(([, name]) => name === target));
  showPage(2, true);
}

function quickSwitch() {
  showExample("Current branch",
    element("p", "Выберите локальную ветку. В примере текущие правки переносятся вместе с вами."),
    ...["feat/routes", "develop"].map(name => {
      const button = exampleButton(name + (name === current ? "  ✓" : ""), () => {
        current = name;
        modal.close();
        scope = 0;
        selected[1] = selected[2] = 0;
        updateProject();
        showPage(1, true);
      });
      button.disabled = name === current;
      return button;
    }),
    exampleButton("Все ветки  F6", () => showBranches()));
}

function fetchOrigin() {
  if (!fetched) remote["origin/feat/routes"].unshift(labelsTest);
  fetched = true;
  setMenu(false);
  if (modal.open) modal.close();
  updateProject();
  if (page === 2) selectRow(selected[2]);
  $("#hint").textContent = "✓ Fetch origin · данные обновлены";
  $("#fetch").focus({preventScroll: true});
}

function showSync() {
  const outgoing = only(current, upstream());
  const incoming = only(upstream(), current);
  showExample("Sync · " + upstream(),
    element("p", fetched ? "Данные примера обновлены только что." : "Данные последнего Fetch. На сервере могут быть новые коммиты."),
    element("b", "↑ " + outgoing.length + "  Not pushed"),
    ...outgoing.map(([sha, title]) => element("code", sha + "  " + title)),
    element("b", "↓ " + incoming.length + "  Not pulled"),
    ...incoming.map(([sha, title]) => element("code", sha + "  " + title)),
    exampleButton("↻ Fetch origin  F5", fetchOrigin),
    exampleButton("Compare  F7", () => showBranches(1, upstream())));
}

function showHistory(item) {
  const [sha, , files] = item;
  $("#filename").textContent = sha + " · " + publication(item);
  const pick = index => details(files[index][2]);
  choices($("#changed"), files.map(([status, name]) => status + " " + name), 0, pick);
  pick(0);
}

function compareBranch(name) {
  const sides = [only(current, name), only(name, current)];
  const labels = [current, name];
  $("#filename").textContent = "Compare · " + name;
  const list = $("#unique");
  const files = $("#compare-files");
  function side(index) {
    const commits = sides[index];
    files.replaceChildren();
    if (!commits.length) {
      list.replaceChildren(element("p", "Нет уникальных коммитов"));
      return;
    }
    const pick = i => {
      const [sha, title, edits] = commits[i];
      choices(files, edits.map(([, path]) => path), -1, j => {
        const [, path, patch] = edits[j];
        showExample(sha + " · " + title, element("b", path), element("pre", patch.join("\n")));
      });
    };
    choices(list, commits.map(item =>
      item[0] + "  " + item[1] + " · " + publication(item, labels[index])), 0, pick);
    pick(0);
  }
  const start = sides[0].length ? 0 : 1;
  choices($("#sides"), labels.map((label, i) => "Only in " + label + " · " + sides[i].length), start, side);
  side(start);
  $("#preview").disabled = !sides[1].length;
  $("#preview").textContent = sides[1].length ? "Merge preview →" : "Уже включено";
}

function mergePreview() {
  const name = pages[2][selected[2]][1];
  const count = only(name, current).length;
  const conflicts = (name.includes("develop") && current === "feat/routes") ||
    (current === "develop" && name === "feat/routes");
  showExample("Merge preview",
    element("b", name + " → " + current),
    element("p", "Входящих коммитов в примере — " + count + ". " + (conflicts ?
      "В двух файлах обе ветки меняют одни и те же строки." : "Пересекающихся изменений нет.")),
    conflicts ? exampleButton("Resolve conflicts · 2", () => resolveExample(current, name)) :
      element("code", "Clean merge"),
    exampleButton("Назад", () => modal.close()));
}

function resolveExample(left, right) {
  const conflicts = [
    ["src/routes.rs", [["fn search()", "fn trails()"], ["let show = true;", "let show = visible;"]]],
    ["src/map.rs", [["const LIMIT: u8 = 16;", "const LIMIT: u8 = 20;"]]],
  ];
  if (left === "develop") conflicts.forEach(([, blocks]) => blocks.forEach(pair => pair.reverse()));
  const resolutions = conflicts.map(([, blocks]) => blocks.map(() => null));
  let file = 0, chunk = 0;
  function render() {
    const state = resolutions[file];
    const blocks = conflicts[file][1];
    const [ours, theirs] = blocks[chunk];
    const remaining = resolutions.flat().filter(value => value === null).length;
    const files = element("div", "");
    files.className = "segments";
    choices(files, conflicts.map(([name], i) => name + (resolutions[i].every(Boolean) ? " ✓" : "")), file,
      i => { file = i; chunk = 0; render(); });
    const blocksBar = element("div", "");
    blocksBar.className = "segments";
    choices(blocksBar, state.map((result, i) => "Блок " + (i + 1) + (result ? " ✓" : "")), chunk,
      i => { chunk = i; render(); });
    const choose = (index, whole) => {
      if (whole) blocks.forEach((pair, i) => { state[i] = pair[index]; });
      else state[chunk] = blocks[chunk][index];
      render();
    };
    const finish = exampleButton("Finish merge", () => showExample("Слияние разобрано",
      element("p", "Все блоки разрешены. В настоящем проекте проверьте результат и тесты перед завершением слияния."),
      exampleButton("Закрыть", () => modal.close())));
    finish.disabled = !!remaining;
    showExample("Resolve · осталось " + remaining,
      files, blocksBar,
      element("code", left + "   " + ours),
      element("code", right + "   " + theirs),
      exampleButton("Взять блок из " + left, () => choose(0, false)),
      exampleButton("Взять блок из " + right, () => choose(1, false)),
      exampleButton("Весь файл из " + left, () => choose(0, true)),
      exampleButton("Весь файл из " + right, () => choose(1, true)),
      element("pre", state.map((result, i) => result || "… блок " + (i + 1) + " не выбран").join("\n")),
      finish);
  }
  render();
}

let page = 0;
const selected = pages.map(() => 0);
// The sample starts with two tracked edits, a staged test and one new file.
const picked = new Set(pages[0].filter(([status]) => status === "M"));
const summary = $("#summary");
const commit = $("#commit");

function updateSelection() {
  $("#label").textContent = "For commit · " + picked.size + "/" + pages[0].length;
  commit.disabled = !picked.size || !summary.value.trim();
}

function showCommit() {
  if (commit.disabled) return;
  const files = pages[0].filter(file => picked.has(file));
  const remaining = pages[0].filter(file => file[0] === "A" && !picked.has(file));
  $("#filename").textContent = "Пример коммита · " + current;
  details([
    summary.value.trim(), "",
    ...files.map(([, title]) => "+ " + title),
    ...(remaining.length ? ["", "Remaining staged", ...remaining.map(([, title]) => "  " + title)] : []),
    "", "Git не запускался.",
  ]);
}
commit.addEventListener("click", showCommit);
summary.addEventListener("input", () => {
  updateSelection();
  selectRow(selected[0]);
});

function details(lines) {
  comparePanel.hidden = true;
  code.hidden = false;
  code.scrollTo(0, 0);
  $("#code").replaceChildren(...lines.map((text) => {
    const row = document.createElement("span");
    row.textContent = text;
    if (text.startsWith("+")) row.className = "add";
    else if (text.startsWith("-")) row.className = "remove";
    else if (/^(@@|HEAD|commit|git |forkrock |~\/)/.test(text)) row.className = "special";
    return row;
  }));
}

function selectRow(index, focus = false) {
  const rows = $$("#rows button");
  const current = (index + rows.length) % rows.length;
  selected[page] = current;
  rows.forEach((row, i) => row.setAttribute("aria-pressed", i === current));
  if (focus) {
    rows[current].focus({preventScroll: true});
    rows[current].scrollIntoView({block: "nearest", inline: "nearest"});
  }
  const item = pages[page][current];
  if (page === 1) return showHistory(item);
  if (page === 2) {
    code.hidden = true;
    comparePanel.hidden = false;
    return compareBranch(item[1]);
  }
  const [, title, lines] = item;
  $("#filename").textContent = title;
  details(lines);
}

function showPage(index, focus = false) {
  page = (index + pages.length) % pages.length;
  tabs.forEach((tab, i) => {
    tab.setAttribute("aria-selected", i === page);
    tab.tabIndex = i === page ? 0 : -1;
  });
  $("#composer").hidden = page !== 0;
  $("#scope").hidden = page !== 2;
  $("#hint").textContent = ["x выбор   c коммит   F5 Fetch", "Коммит → файл → патч", "F7 сравнить   F4 Sync", "↑ ↓ выбор копии"][page];
  panes.classList.toggle("history", page === 1);
  panes.classList.toggle("branches", page === 2);
  $(".file-list").hidden = page !== 1;
  if (page === 0) updateSelection();
  else $("#label").textContent = tabs[page].textContent.replace(/^\d /, "").trim() + " · " + pages[page].length;
  $("#rows").replaceChildren(...pages[page].map((file, i) => {
    const [key, title] = file;
    const button = document.createElement("button");
    const id = document.createElement("i");
    id.textContent = key;
    const label = document.createElement("span");
    label.textContent = title;
    button.append(id, label);
    if (page === 1) {
      id.textContent = publication(file) === "Published" ? "✓" : "↑";
      button.title = key + " · " + title + " · " + publication(file);
    }
    if (page === 2) button.title = title;
    button.addEventListener("click", () => selectRow(i));
    if (page !== 0) return button;
    const row = document.createElement("div");
    row.className = "file";
    const pick = document.createElement("label");
    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = picked.has(file);
    check.setAttribute("aria-label", "Включить " + title + " в пример коммита");
    check.addEventListener("change", () => {
      if (check.checked) picked.add(file);
      else picked.delete(file);
      updateSelection();
      selectRow(i);
    });
    pick.append(check);
    row.append(pick, button);
    return row;
  }));
  selectRow(selected[page]);
  if (focus) tabs[page].focus({preventScroll: true});
}

function toggleSize() {
  const expanded = document.body.classList.toggle("zoom");
  $("#enlarge").setAttribute("aria-pressed", expanded);
  $("#enlarge").setAttribute("aria-label", expanded ? "Свернуть демонстрацию" : "Развернуть демонстрацию");
  for (const other of $$("header, footer, .intro, .tools, .setup, .guide")) other.inert = expanded;
  $("#hint").textContent = expanded ? "Esc свернуть" : "↑ ↓ выбор   F6 ветки   ; действия";
  $("#enlarge").focus({preventScroll: true});
}
function showHelp() {
  if (!commands.hidden) {
    setMenu(false);
    actions.focus();
  }
  $("#filename").textContent = "Справка";
  details(["1–3   сменить вкладку", "F3    выбрать ветку", "F4    Sync", "F5    Fetch", "F6    Branches", "F7    Compare", "← →   предыдущая / следующая", "↑ ↓   выбрать строку", "x     отметить файл", "c     ввести заголовок", "Ctrl+S   показать пример коммита", "/     найти в списке", ";     открыть Actions", "4     открыть Bisect", "Esc   вернуться"]);
}

const actions = $("#actions");
const commands = $("#commands");
const bisect = $("#bisect");
const query = $("#query");
function setMenu(open) {
  commands.hidden = !open;
  actions.setAttribute("aria-expanded", open);
  if (open) $("#write").focus({preventScroll: true});
}
function openBisect() {
  setMenu(false);
  actions.focus({preventScroll: true});
  bisect.showModal();
}
function writeMessage() {
  if (page !== 0) showPage(0);
  summary.focus();
  summary.select();
}
$("#branch").addEventListener("click", quickSwitch);
$("#fetch").addEventListener("click", fetchOrigin);
$("#sync").addEventListener("click", showSync);
$("#compare").addEventListener("click", () => showBranches());
$("#scope button:first-child").addEventListener("click", () => showBranches(0));
$("#scope button:last-child").addEventListener("click", () => showBranches(1));
$("#preview").addEventListener("click", mergePreview);
$("#resolve").addEventListener("click", () => resolveExample(current, current === "develop" ? "feat/routes" : "develop"));
$("#close-example").addEventListener("click", () => modal.close());
actions.addEventListener("click", () => setMenu(commands.hidden));
document.addEventListener("focusin", (event) => {
  if (!commands.hidden && !commands.contains(event.target) && event.target !== actions) setMenu(false);
});
document.addEventListener("click", (event) => {
  if (!commands.hidden && !actions.contains(event.target)) setMenu(false);
});
$("#write").addEventListener("click", writeMessage);
$("#open-bisect").addEventListener("click", openBisect);
$("#close-bisect").addEventListener("click", () => bisect.close());
$$("[data-command]").forEach(button => button.addEventListener("click", () => {
  actions.focus();
  $("#" + button.dataset.command).click();
}));
$("#find").addEventListener("click", () => {
  $("#hint").hidden = true;
  query.hidden = false;
  query.focus();
});
query.addEventListener("input", () => {
  const term = query.value.trim().toLowerCase();
  const match = pages[page].findIndex(([id, title]) => (id + " " + title).toLowerCase().includes(term));
  query.setAttribute("aria-invalid", match < 0);
  if (match >= 0) selectRow(match);
});
query.addEventListener("blur", () => {
  query.value = "";
  query.removeAttribute("aria-invalid");
  query.hidden = true;
  $("#hint").hidden = false;
});

tabs.forEach((tab, i) => tab.addEventListener("click", () => showPage(i)));
$("#enlarge").addEventListener("click", toggleSize);
$("#view").addEventListener("click", toggleSize);
$("#help").addEventListener("click", showHelp);
$$("[data-demo]").forEach((el) => el.addEventListener("click", () => {
  showPage(Number(el.dataset.demo), true);
  demo.scrollIntoView({block: "center"});
}));
document.addEventListener("keydown", (event) => {
  if (bisect.open || modal.open) return;
  if (event.target === query) {
    if (event.key === "Escape" || event.key === "Enter") {
      event.preventDefault();
      selectRow(selected[page], true);
    }
    return;
  }
  if (event.target === summary) {
    if (event.key === "Escape") selectRow(selected[0], true);
    else if (event.ctrlKey && event.key.toLowerCase() === "s") {
      event.preventDefault();
      showCommit();
    }
    return;
  }
  if (event.altKey || event.ctrlKey || event.metaKey) return;
  if (!commands.hidden) {
    if (event.key === "Escape") {
      setMenu(false);
      actions.focus();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const items = $$("#commands button").filter(button => button.offsetWidth);
      const step = event.key === "ArrowDown" ? 1 : -1;
      items[(items.indexOf(event.target) + step + items.length) % items.length].focus();
      return;
    }
  }
  if (event.key === "Escape" && document.body.classList.contains("zoom")) {
    toggleSize();
    return;
  }
  // Single-key navigation is local to the demo or its visible keyboard hint.
  const inside = demo.contains(event.target);
  if (/^[1-4]$/.test(event.key) && (inside || event.target === document.body && demo.getBoundingClientRect().bottom > 160)) {
    if (event.key === "4") openBisect();
    else showPage(event.key === "3" ? 3 : Number(event.key) - 1, true);
    return;
  }
  if (!inside) return;
  if (event.key === "F3") quickSwitch();
  else if (event.key === "F4") showSync();
  else if (event.key === "F5") fetchOrigin();
  else if (event.key === "F6") showBranches();
  else if (event.key === "F7") showBranches(page === 2 ? scope : 0, page === 2 ? pages[2][selected[2]][1] : undefined);
  else if (event.key === "ArrowRight") showPage(page + 1, true);
  else if (event.key === "ArrowLeft") showPage(page - 1, true);
  else if (event.key === "ArrowDown" || event.key === "j") selectRow(selected[page] + 1, true);
  else if (event.key === "ArrowUp" || event.key === "k") selectRow(selected[page] - 1, true);
  else if (page === 0 && event.key === "x") $$("#rows input")[selected[0]].click();
  else if (event.key === "c") writeMessage();
  else if (event.key === ";" || event.key === "F10") setMenu(true);
  else if (event.key === "/") $("#find").click();
  else if (event.key === "?") showHelp();
  else if (event.key === "Escape") selectRow(selected[page], true);
  else return;
  event.preventDefault();
});
updateProject();
showPage(0);

// A linear, monotonic history for trying out the three judgements. Skips
// remain possible first-bad revisions until they fall outside both bounds.
const commits = ["42b9031", "b7ad3ec", "7b515ba", "c3fa040", "1946a7c", "ef6e575", "6eaf921", "3fa96c1", "a924f1a"];
let good, bad, skipped, candidate;
function restart() {
  good = 0;
  bad = commits.length - 1;
  skipped = new Set();
  $("#bisect-log").textContent = "git bisect start " + commits[bad] + " " + commits[good];
  renderSearch();
}
function renderSearch() {
  const open = commits.map((_, i) => i).filter(i => i > good && i < bad && !skipped.has(i));
  candidate = open[Math.floor(open.length / 2)];
  const ended = candidate === undefined;
  $("#nodes").replaceChildren(...commits.map((_, i) => {
    const node = document.createElement("span");
    if (i <= good) node.className = "good";
    else if (i >= bad) node.className = "bad";
    else if (skipped.has(i)) node.className = "skip-node";
    else if (i === candidate) node.className = "current";
    return node;
  }));
  const label = document.createElement("code");
  label.textContent = ended ? commits.slice(good + 1, bad + 1).join(", ") : commits[candidate];
  const description = !ended ? "Как прошёл тест на коммите " :
    (bad === good + 1 ? "Первый проблемный коммит — " : "Пропуски оставили несколько кандидатов — ");
  $("#progress").replaceChildren(description, label, ended ? "." : "? Выберите результат для примера.");
  $$(".choices button").forEach(button => button.disabled = ended);
  if (ended) $("#restart").focus({preventScroll: true});
}
$$(".choices button").forEach(button => button.addEventListener("click", () => {
  $("#bisect-log").textContent += "\ngit bisect " + button.value + " " + commits[candidate];
  if (button.value === "good") good = candidate;
  else if (button.value === "bad") bad = candidate;
  else skipped.add(candidate);
  renderSearch();
}));
$("#restart").addEventListener("click", restart);
restart();

const repo = "https://github.com/mr-lexus/ForkRock";
const api = "https://api.github.com/repos/mr-lexus/ForkRock";
async function metadata(path) {
  const response = await fetch(api + path, {signal: AbortSignal.timeout(7000), credentials: "omit"});
  if (response.status === 404) return null;
  if (!response.ok) throw new Error("GitHub metadata unavailable");
  return response.json();
}
function link(target, label, url) {
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.textContent = label;
  target.append(anchor);
}
async function verifyFormula(archives) {
  // Check the published formula as text. Never run or display commands from it.
  const response = await fetch("https://raw.githubusercontent.com/mr-lexus/homebrew-tap/main/Formula/forkrock.rb", {
    signal: AbortSignal.timeout(7000), credentials: "omit", redirect: "error",
  });
  if (!response.ok) return;
  const formula = await response.text();
  const entries = [...formula.matchAll(/^\s*on_(intel|arm) do\s+url "([^"]+)"\s+sha256 "([a-f0-9]{64})"\s*$/gm)];
  if (entries.length !== 4 || !/^class Forkrock < Formula$/m.test(formula)) return;
  const verified = archives.every(({url, digest}) =>
    entries.some(([, cpu, source, sha]) => source === url && digest === "sha256:" + sha
      && cpu === (url.includes("-aarch64-") ? "arm" : "intel")));
  if (verified) $("#brew").hidden = false;
}

async function releases() {
  const status = $("#release-state");
  try {
    const release = await metadata("/releases/latest");
    if (!release) {
      status.textContent = "Стабильный релиз пока не опубликован.";
      return;
    }
    const tag = release.tag_name;
    if (release.draft || release.prerelease || !/^v\d+\.\d+\.\d+$/.test(tag) || !Array.isArray(release.assets)) {
      throw new Error("Unknown release format");
    }
    const files = new Map(release.assets.filter(asset => asset.state === "uploaded" && asset.size > 0)
      .map(asset => [asset.name, asset.digest]));
    const base = repo + "/releases/download/" + tag + "/";
    const platforms = [
      ["macOS", "apple-darwin", ".tar.gz"],
      ["Windows", "pc-windows-msvc", ".zip"],
      ["Linux / WSL2", "unknown-linux-gnu", ".tar.gz"],
    ];
    const downloads = [];
    for (const [platform, target, suffix] of platforms) {
      for (const [label, cpu] of [["ARM64", "aarch64"], ["x64", "x86_64"]]) {
        const name = "forkrock-" + tag + "-" + cpu + "-" + target + suffix;
        downloads.push({name, label: platform + " " + label});
      }
    }
    downloads.push({name: "SHA256SUMS", label: "Контрольные суммы"});
    if (!downloads.every(({name}) => files.has(name))) {
      status.textContent = "Комплект файлов релиза пока неполный. Доступна сборка из исходников.";
      return;
    }
    status.textContent = "Стабильная версия " + tag;
    $("#release-link").href = repo + "/releases/tag/" + tag;
    for (const {name, label} of downloads) link($("#assets"), label, base + name);
    const [major, minor] = tag.slice(1).split(".").map(Number);
    for (const guide of $$("#manuals a, #bisect a")) {
      if (major === 1 && minor < 2 && /\/(branches|sync|conflicts)\.md$/.test(guide.pathname)) continue;
      guide.href = guide.href.replace("/blob/develop/", "/blob/" + tag + "/");
    }
    $("#install-command").textContent = "cargo install --locked --git " + repo + ".git --tag " + tag + " forkrock";
    $("#source-info").textContent = "Для сборки " + tag + " нужны Rust 1.88 или новее, Cargo, CMake и инструменты сборки C/C++.";
    const unix = downloads.filter(({name}) => name.endsWith(".tar.gz"))
      .map(({name}) => ({url: base + name, digest: files.get(name)}));
    // A missing or unreachable tap must not hide verified GitHub downloads.
    verifyFormula(unix).catch(() => { $("#brew").hidden = true; });
  } catch {
    status.textContent = "Не удалось проверить последнюю версию. Посмотрите список релизов на GitHub.";
  }
}

function copyButton(button, command, status) {
  $(button).addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText($(command).textContent);
      $(status).textContent = "Команда скопирована";
    } catch {
      const range = document.createRange();
      range.selectNodeContents($(command));
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      $(status).textContent = "Скопируйте выделенную команду";
    }
  });
}
copyButton("#copy", "#install-command", "#copied");
copyButton("#copy-brew", "#brew-command", "#brew-copied");
releases();

// A fixed contour drawing. Redraw only on resize, including HiDPI screens.
function paintTerrain() {
  const canvas = $("#terrain");
  const width = canvas.clientWidth, height = canvas.clientHeight;
  const scale = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = width * scale;
  canvas.height = height * scale;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.scale(scale, scale);
  const stroke = ctx.createLinearGradient(0, 0, width, 0);
  stroke.addColorStop(0, "#18425100");
  stroke.addColorStop(.31, "#18425100");
  stroke.addColorStop(.56, "#316d7645");
  stroke.addColorStop(1, "#409f985e");
  ctx.strokeStyle = stroke;
  ctx.lineWidth = .85;
  for (let i = 0; i < 69; i++) {
    ctx.beginPath();
    for (let k = 0; k <= 220; k++) {
      const t = k * Math.PI / 110;
      const r = (96 + i * 7.5) * (1 + .055 * Math.sin(6 * t + i * .06) + .1 * Math.cos(3 * t + .1));
      const x = width * .81 + r * Math.cos(t) * 1.53 + 32 * Math.sin(i / 16);
      const y = height * (width > 930 ? .49 : .76) + r * Math.sin(t) * .81 - r * Math.cos(t) * .37;
      ctx.lineTo(x, y);
    }
    ctx.stroke();
  }
  const wash = ctx.createLinearGradient(0,0,0,height);
  wash.addColorStop(0,"#0000");
  wash.addColorStop(width > 930 ? .19 : .48, "#000");
  wash.addColorStop(.79,"#000");
  wash.addColorStop(1,"#0000");
  ctx.globalCompositeOperation = "destination-in";
  ctx.fillStyle = wash;
  ctx.fillRect(0,0,width,height);
}
paintTerrain();
new ResizeObserver(paintTerrain).observe($("#terrain"));
