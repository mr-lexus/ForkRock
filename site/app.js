"use strict";

const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];
const demo = $("#demo");
const ru = document.documentElement.lang === "ru";
const t = (en, russian) => ru ? russian : en;
const book = "https://github.com/mr-lexus/ForkRock/blob/main/docs/" + t("en", "user") + "/";

// Only static labels go into this template. Render input and release data as text.
demo.innerHTML = `
  <div class="project">
    <strong>FORKROCK</strong>
    <button id="repos" class="repo" title="${t('Switch project', 'Сменить проект')} (F2)" aria-haspopup="dialog">~/atlas ▾</button>
    <button id="branch" title="${t('Switch branch', 'Сменить ветку')} (F3)" aria-haspopup="dialog"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 5v6m0-3h4l4-3"/><circle cx="4" cy="3" r="2"/><circle cx="4" cy="13" r="2"/><circle cx="12" cy="3" r="2"/></svg>feat/routes ▾</button>
    <span class="counts">I 1 &nbsp; D 2 &nbsp; ? 1</span>
    <button id="fetch" title="Fetch origin (F5)">↻ Fetch</button>
    <button id="sync" title="Sync (F4)" aria-haspopup="dialog"><span>Sync</span> <b id="delta">↑2 ↓1</b></button>
    <button id="enlarge" aria-label="${t('Expand terminal', 'Развернуть терминал')}" aria-pressed="false"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1 6V1h5m4 0h5v5M1 10v5h5m4 0h5v-5"/></svg></button>
  </div>
  <div class="toolbar">
    <div class="tabs" role="tablist" aria-label="${t('Views','Вкладки')}">
      <button role="tab" aria-selected="true" aria-controls="panes"><span>1</span> Changes</button>
      <button role="tab" aria-selected="false" aria-controls="panes" tabindex="-1"><span>2</span> History</button>
      <button role="tab" aria-selected="false" aria-controls="panes" tabindex="-1" title="Branches (F6)"><span>3</span> Branches</button>
      <button role="tab" aria-selected="false" aria-controls="panes" tabindex="-1"><span>4</span> Worktrees</button>
      <button role="tab" aria-selected="false" aria-controls="panes" tabindex="-1"><span>5</span> Stashes</button>
    </div>
    <button id="help">Help</button>
    <button id="themes" aria-haspopup="dialog" title="${t('Preview themes', 'Попробовать темы')}">◐ Themes</button>
    <button id="find">Find</button>
    <button id="actions" aria-expanded="false" aria-controls="commands"><span aria-hidden="true">≡</span> Actions</button>
    <div id="commands" role="group" aria-label="Actions" hidden>
      <button id="write">Commit <kbd>c</kbd></button>
      <button id="compare">Compare <kbd>F7</kbd></button>
      <button id="resolve">Resolve conflicts</button>
      <button id="open-bisect" aria-haspopup="dialog" aria-controls="bisect">Find a regression · Bisect</button>
      <button data-command="themes">Themes</button>
      <button data-command="find">Find <kbd>/</kbd></button>
      <button data-command="help">Help <kbd>?</kbd></button>
    </div>
  </div>
  <div id="panes" role="tabpanel" aria-label="atlas">
    <div class="pane files">
      <b class="pane-title" id="label">For commit</b>
      <div class="segments" id="scope" aria-label="Branches" role="group" hidden>
        <button aria-pressed="true">Local</button><button aria-pressed="false">Remote</button>
      </div>
      <div id="rows"></div>
      <div id="composer" hidden>
        <div class="message">
          <textarea id="summary" aria-label="${t('Commit summary','Заголовок коммита')}" rows="1" placeholder="Summary" autocomplete="off" spellcheck="false">Filter routes</textarea>
          <button type="button" id="divider" tabindex="-1">${t("Enter → Description", "Enter → Описание")}</button>
          <textarea id="description" aria-label="${t('Commit description','Описание коммита')}" rows="3" placeholder="Description" spellcheck="false"></textarea>
        </div>
        <button id="commit">Commit to feat/routes</button>
      </div>
    </div>
    <div class="pane file-list" hidden>
      <b class="pane-title">Changed files</b>
      <div id="changed"></div>
    </div>
    <div class="pane diff">
      <b class="pane-title" id="filename"></b>
      <div id="comparison" hidden>
        <div class="segments" id="sides" role="group" aria-label="${t('Unique commits','Уникальные коммиты')}"><button></button><button></button></div>
        <div id="unique"></div>
        <div id="compare-files"></div>
        <button id="preview" aria-haspopup="dialog">Merge preview →</button>
      </div>
      <pre id="code" aria-live="polite"></pre>
    </div>
  </div>
  <div class="status">
    <strong>NORMAL</strong>
    <span id="hint"></span>
    <input id="query" type="search" aria-label="${t('Search list','Поиск в списке')}" placeholder="${t('Search list','Поиск в списке')}" hidden>
    <div class="keys">
      <button data-command="repos"><kbd>F2</kbd> Repos</button>
      <button data-command="branch"><kbd>F3</kbd> Switch</button>
      <button data-command="sync"><kbd>F4</kbd> Sync</button>
      <button data-command="fetch"><kbd>F5</kbd> Fetch</button>
      <button id="branches"><kbd>F6</kbd> Branches</button>
      <button data-command="compare"><kbd>F7</kbd> Compare</button>
      <button data-command="actions"><kbd>;</kbd> Actions</button>
      <button data-command="help"><kbd>?</kbd> Help</button>
    </div>
  </div>
  <dialog id="walkthrough" aria-labelledby="example-title">
    <div class="mini-head">
      <b id="example-title"></b>
      <button id="close-example">${t('Close', 'Закрыть')} ×</button>
    </div>
    <div id="example"></div>
    <small>${t('Sample data. Git is not running.', 'Пример. Git не запускается.')}</small>
  </dialog>
  <dialog id="bisect" aria-labelledby="bisect-title">
    <div class="mini-head">
      <b id="bisect-title">git bisect</b>
      <button id="close-bisect">${t('Close','Закрыть')} ×</button>
    </div>
    <p>${t('The first revision passes and the last fails. Mark the result of each test to narrow the range.', 'На первой версии тест проходит, на последней падает. Указывайте результат проверки, чтобы сузить диапазон.')}</p>
    <div id="nodes" aria-hidden="true"></div>
    <div id="progress" role="status"></div>
    <div class="choices">
      <button value="good">Good <small>${t('passes','работает')}</small></button>
      <button value="bad">Bad <small>${t('fails','ошибка')}</small></button>
      <button value="skip">Skip <small>${t('untested','пропуск')}</small></button>
    </div>
    <details>
      <summary>${t('Test log','Журнал проверок')}</summary>
      <pre id="bisect-log"></pre>
    </details>
    <div class="mini-head">
      <button id="restart">${t('Restart','Начать заново')} ↻</button>
      <a href="${book}bisect.md">${t('Manual','Инструкция')} ↗</a>
    </div>
  </dialog>`;

const tabs = $$(".tabs button");
const pages = [
  [
    ["M", "src/routes.rs", [
      "@@ -41,6 +41,8 @@ fn search(",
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
    ["?", "notes.md", ["# Atlas", "", t("Check closed trails after the map update.", "Проверить обход закрытых троп после обновления карты.")]],
  ],
  [],
  [],
  [
    ["●", "feat/routes", ["~/atlas", "HEAD a924f1a", "", "Index      1", "Disk       2", "Untracked  1", "", " M src/routes.rs", " M src/map.rs", " A tests/routes.rs"]],
    ["○", "main", ["~/atlas-main", "HEAD 42b9031", "", "Clean working tree", "origin/main · ↑0 ↓0"]],
    ["○", "fix/markers", ["~/atlas-markers", "HEAD 7b515ba", "", "Index      0", "Disk       1", "", " M src/marker.rs"]],
  ],
  [
    ["0", "Night map colours", ["stash@{0} · feat/routes", "src/map.rs", "", "@@ -8,2 +8,2 @@ fn background()", "-    Color::WHITE", "+    Color::NAVY", " }"]],
    ["1", "Trailhead notes", ["stash@{1} · develop", "docs/trails.md", "", "@@ -1,1 +1,3 @@", " # Trails", "+", "+Start at the north gate."]],
  ],
];

// The sample uses references to the same commits on each branch. The two
// counts in Compare describe these branches, not necessarily their upstreams.
const tiles = ["42b9031", "Cache map tiles", [
  ["A", "src/cache.rs", ["@@ -0,0 +1,3 @@", "+fn key(x: u32, y: u32) -> u64 {", "+    (x as u64) << 32 | y as u64", "+}"]],
]];
const markers = ["7b515ba", "Draw trail markers", [
  ["A", "src/marker.rs", ["@@ -0,0 +1,3 @@", "+pub struct Marker {", "+    pub label: String,", "+}"]],
]];
const zoom = ["1946a7c", "Raise zoom limit", [
  ["M", "src/map.rs", ["@@ -7,3 +7,3 @@", "-const LIMIT: u8 = 8;", "+const LIMIT: u8 = 16;"]],
]];
const routes = ["a924f1a", "Filter closed trails", [
  ["M", "src/routes.rs", [
    "@@ -18,7 +18,10 @@ impl Catalog {",
    "     pub fn visible(&self) -> Vec<&Route> {",
    "-        self.routes.iter().collect()",
    "+        self.routes",
    "+            .iter()",
    "+            .filter(|r| r.is_open())",
    "+            .collect()",
    "     }",
    " ",
    "     pub fn count(&self) -> usize {",
    "-        self.routes.len()",
    "+        self.visible().len()",
    "     }",
  ]],
  ["M", "src/model.rs", ["@@ -8,2 +8,6 @@ pub struct Route {", "     open: bool,", " }", "+", "+impl Route {", "+    pub fn is_open(&self) -> bool { self.open }", "+}"]],
  ["A", "tests/search.rs", ["@@ -0,0 +1,5 @@", "+#[test]", "+fn hide_closed_trails() {", "+    let catalog = test_routes();", "+    assert_eq!(catalog.count(), 1);", "+}"]],
  ["M", "docs/search.md", ["@@ -1,1 +1,3 @@", " # Search", "+", "+Closed trails are hidden by default."]],
]];
const trails = ["d2392d1", "Trail layers", [
  ["M", "src/routes.rs", [
    "@@ -19,1 +19,1 @@ pub fn visible",
    "-        self.routes.iter().collect()",
    "+        self.layer.routes.iter().collect()",
    "@@ -23,1 +23,1 @@ pub fn count",
    "-        self.routes.len()",
    "+        self.layer.routes.len()",
  ]],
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
const initial = ["8e0fbc9", "Import trail data", [
  ["A", "src/atlas.rs", ["@@ -0,0 +1,3 @@", "+pub struct Atlas {", "+    pub routes: Vec<Route>,", "+}"]],
]];
let local = {
  "feat/routes": [routes, zoom, markers, tiles, initial],
  develop: [docs, contours, trails, markers, tiles, initial],
  main: [tiles, initial],
  "fix/markers": [markers, tiles, initial],
};
let remote = {
  "origin/feat/routes": [labels, zoom, markers, tiles, initial],
  "origin/develop": [contours, trails, markers, tiles, initial],
  "origin/main": [tiles, initial],
  "origin/fix/markers": [markers, tiles, initial],
};
let current = "feat/routes";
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
  $("#repos").textContent = project.path + " ▾";
  $("#resolve").hidden = project !== projects[0];
  $(".counts").textContent = project.counts;
  panes.setAttribute("aria-label", project.path);
  $("#branch").lastChild.textContent = current + " ▾";
  $("#commit").lastChild.textContent = "Commit to " + current;
  $("#sync").title = t("Sync with ", "Синхронизация с ") + upstream() + " (F4)";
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
    element("p", t("Select a local branch. This example carries your edits across.", "Выберите локальную ветку. В примере текущие правки переносятся вместе с вами.")),
    ...project.branches.map(name => {
      const button = exampleButton(name + (name === current ? "  ✓" : ""), () => {
        saveDraft();
        current = name;
        restoreDraft();
        modal.close();
        scope = 0;
        selected[1] = selected[2] = 0;
        updateProject();
        showPage(1, true);
      });
      button.disabled = name === current;
      return button;
    }),
    exampleButton(t("All branches  F6", "Все ветки  F6"), () => showBranches()));
}

function fetchOrigin() {
  if (!project.fetched) remote["origin/" + project.branches[0]].unshift(project.incoming);
  project.fetched = true;
  setMenu(false);
  if (modal.open) modal.close();
  updateProject();
  if (page === 2) selectRow(selected[2]);
  $("#hint").textContent = t("✓ Fetch origin · updated", "✓ Fetch origin · данные обновлены");
  $("#fetch").focus({preventScroll: true});
}

function showSync() {
  const outgoing = only(current, upstream());
  const incoming = only(upstream(), current);
  showExample("Sync · " + upstream(),
    element("p", project.fetched ? t("Just fetched the sample remote.", "Данные примера обновлены только что.") : t("Showing the last fetch. New commits may be available.", "Данные последнего Fetch. На сервере могут быть новые коммиты.")),
    element("b", "↑ " + outgoing.length + "  Not pushed"),
    ...outgoing.map(([sha, title]) => element("code", sha + "  " + title)),
    element("b", "↓ " + incoming.length + "  Not pulled"),
    ...incoming.map(([sha, title]) => element("code", sha + "  " + title)),
    exampleButton("↻ Fetch origin  F5", fetchOrigin),
    exampleButton("Compare  F7", () => showBranches(1, upstream())));
}

function showHistory(item) {
  const [sha, , files] = item;
  const pick = index => {
    $("#filename").textContent = files[index][1] + " · " + sha;
    details(files[index][2]);
  };
  choices($("#changed"), files.map(([status, name]) => status + "  " + name), 0, pick);
  [...$("#changed").children].forEach((row, i) => {
    const [status, name, patch] = files[i];
    const count = sign => patch.filter(line => line.startsWith(sign)).length;
    row.replaceChildren(element("i", status), element("span", name));
    const totals = element("small", "");
    totals.append(element("b", "+" + count("+")), element("b", " −" + count("-")));
    row.append(totals);
  });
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
      list.replaceChildren(element("p", t("No unique commits", "Нет уникальных коммитов")));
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
  $("#preview").textContent = sides[1].length ? "Merge preview →" : t("Already merged", "Уже включено");
}

function mergePreview() {
  const name = pages[2][selected[2]][1];
  const count = only(name, current).length;
  const conflicts = (name.includes("develop") && current === "feat/routes") ||
    (current === "develop" && name === "feat/routes");
  showExample("Merge preview",
    element("b", name + " → " + current),
    element("p", t("Incoming commits · ", "Входящих коммитов в примере — ") + count + ". " + (conflicts ?
      t("Both branches edit the same lines in two files.", "В двух файлах обе ветки меняют одни и те же строки.") : t("No overlapping edits.", "Пересекающихся изменений нет."))),
    conflicts ? exampleButton("Resolve conflicts · 2", () => resolveExample(current, name)) :
      element("code", "Clean merge"),
    exampleButton(t("Back", "Назад"), () => modal.close()));
}

function resolveExample(left, right) {
  const conflicts = [
    ["src/routes.rs", [
      ["self.routes.iter().filter(|r| r.is_open()).collect()", "self.layer.routes.iter().collect()"],
      ["self.visible().len()", "self.layer.routes.len()"],
    ]],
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
    choices(blocksBar, state.map((result, i) => t("Block ", "Блок ") + (i + 1) + (result ? " ✓" : "")), chunk,
      i => { chunk = i; render(); });
    const choose = (index, whole) => {
      if (whole) blocks.forEach((pair, i) => { state[i] = pair[index]; });
      else state[chunk] = blocks[chunk][index];
      render();
    };
    const finish = exampleButton("Finish merge", () => showExample(t("Merge resolved", "Слияние разобрано"),
      element("p", t("All blocks resolved. In a real checkout review the index and run your tests before continuing.", "Все блоки разрешены. В настоящем проекте проверьте результат и тесты перед завершением слияния.")),
      exampleButton(t("Close", "Закрыть"), () => modal.close())));
    finish.disabled = !!remaining;
    showExample(t("Resolve · remaining ", "Resolve · осталось ") + remaining,
      files, blocksBar,
      element("code", left + "   " + ours),
      element("code", right + "   " + theirs),
      exampleButton(t("Use block from ", "Взять блок из ") + left, () => choose(0, false)),
      exampleButton(t("Use block from ", "Взять блок из ") + right, () => choose(1, false)),
      exampleButton(t("Use file from ", "Весь файл из ") + left, () => choose(0, true)),
      exampleButton(t("Use file from ", "Весь файл из ") + right, () => choose(1, true)),
      element("pre", state.map((result, i) => result || t("… block ", "… блок ") + (i + 1) + t(" undecided", " не выбран")).join("\n")),
      finish);
  }
  render();
}

let page = 0;
const selected = pages.map(() => 0);
// The sample starts with two tracked edits, a staged test and one new file.
const summary = $("#summary");
const description = $("#description");
const commit = $("#commit");
const guideStart = ["f65e31b", "Start field guide", [
  ["A", "guide.md", ["@@ -0,0 +1,1 @@", "+# Field guide"]],
]];
const guideEdit = ["da835bf", "Add trail distances", [
  ["M", "guide.md", ["@@ -1,1 +1,3 @@", " # Field guide", "+", "+River loop · 3 km"]],
]];
const projects = [
  {
    path: "~/atlas", branch: current, branches: ["feat/routes", "develop"], local, remote,
    counts: "I 1   D 2   ? 1", changes: pages[0], trees: pages[3], stashes: pages[4],
    drafts: new Map([[current, [summary.value, ""]]]), incoming: labelsTest,
  },
  {
    path: "~/field-guide", branch: "main", branches: ["main", "trails"],
    local: {main: [guideEdit, guideStart], trails: [guideStart]},
    remote: {"origin/main": [guideStart], "origin/trails": [guideStart]},
    counts: "I 0   D 1   ? 1", drafts: new Map([["main", ["Add the east trail", ""]]]),
    changes: [
      ["M", "guide.md", ["@@ -1,3 +1,4 @@", " # Field guide", " ", " River loop · 3 km", "+East trail · 7 km"]],
      ["?", "photos.md", ["# Photo credits", "", "North gate · June"]],
    ],
    trees: [["●", "main", ["~/field-guide", "HEAD da835bf", "", "Index      0", "Disk       1", "Untracked  1", "", " M guide.md", " ? photos.md"]]],
    stashes: [["0", "Winter notes", ["stash@{0} · main", "guide.md", "", "@@ -1,1 +1,3 @@", " # Field guide", "+", "+Check winter closures."]]],
    incoming: ["5426dc1", "Credit contributors", [["A", "AUTHORS", ["+Atlas team"]]]],
  },
];
let project = projects[0];
const initialPicks = () => new Set(pages[0].filter(([status]) => status === "M"));
let picked = initialPicks();

function saveDraft() {
  project.drafts.set(current, [summary.value, description.value]);
}

function restoreDraft() {
  [summary.value, description.value] = project.drafts.get(current) || ["", ""];
}

function openProject(next) {
  modal.close();
  if (next === project) return;
  saveDraft();
  project.branch = current;
  project.picked = picked;
  project = next;
  current = project.branch;
  local = project.local;
  remote = project.remote;
  pages[0] = project.changes;
  pages[3] = project.trees;
  pages[4] = project.stashes;
  picked = project.picked || initialPicks();
  restoreDraft();
  scope = 0;
  selected.fill(0);
  updateProject();
  showPage(0, true);
}

function projectMenu() {
  const search = element("input", "");
  search.type = "search";
  search.placeholder = t("Filter sample projects", "Поиск по учебным проектам");
  search.setAttribute("aria-label", search.placeholder);
  const list = element("div", "");
  list.id = "project-list";
  const hint = element("p", t("↑ ↓ Select · Tab complete · Enter open", "↑ ↓ Выбор · Tab дополнить · Enter открыть"));
  let matches, cursor;
  function filter() {
    cursor = 0;
    matches = projects.filter(p => p.path.includes(search.value.toLowerCase().trim()));
    list.replaceChildren(...matches.map(p => exampleButton(p.path + (p === project ? "  ✓" : ""), () => openProject(p))));
    if (!matches.length) list.textContent = t("No matches", "Нет совпадений");
    markChoice(list, cursor);
  }
  search.addEventListener("input", filter);
  search.addEventListener("keydown", event => {
    if (!matches.length) return;
    if (event.key === "Enter") openProject(matches[cursor]);
    else if (event.key === "Tab" && !event.shiftKey && search.value !== matches[cursor].path) {
      search.value = matches[cursor].path;
      filter();
    } else if (["ArrowDown", "ArrowUp"].includes(event.key)) {
      cursor = (cursor + (event.key === "ArrowDown" ? 1 : -1) + matches.length) % matches.length;
      markChoice(list, cursor);
    } else return;
    event.preventDefault();
  });
  filter();
  const manual = element("a", t("Browse folders and run a deep search ↗", "Навигация по папкам и глубокий поиск ↗"));
  manual.href = book + "projects.md";
  showExample("F2 · Repositories", search, list, hint, manual);
  search.focus({preventScroll: true});
}

function themeMenu() {
  const names = ["ForkRock Dark", "Dark Neon", "Zenburn", "Coldark Cold", "OneHalf Light"];
  const list = element("div", "");
  list.id = "theme-list";
  choices(list, names, names.indexOf(demo.dataset.theme || names[0]), index => {
    demo.dataset.theme = names[index];
    modal.close();
  });
  showExample(t("Try a theme", "Выберите тему"), list,
    element("p", t("In ForkRock, use :themes to preview 26 themes and filter by Light or Dark.", "В ForkRock команда :themes показывает 26 тем с фильтрами Light и Dark.")));
}

function updateSelection() {
  $("#label").textContent = "For commit · " + picked.size + "/" + pages[0].length;
  commit.disabled = !picked.size || !summary.value.trim();
}

function showCommit() {
  if (commit.disabled) return;
  const files = pages[0].filter(file => picked.has(file));
  const remaining = pages[0].filter(file => file[0] === "A" && !picked.has(file));
  $("#filename").textContent = t("Sample commit · ", "Пример коммита · ") + current;
  details([
    summary.value.trim(), "",
    ...(description.value.trim() ? [...description.value.trim().split("\n"), ""] : []),
    ...files.map(([, title]) => "+ " + title),
    ...(remaining.length ? ["", "Remaining staged", ...remaining.map(([, title]) => "  " + title)] : []),
    "", t("No Git commands ran.", "Git не запускался."),
  ]);
}
commit.addEventListener("click", showCommit);
const divider = $("#divider");
divider.addEventListener("click", () => description.focus());
function sizeSummary() {
  if (!summary.clientWidth) return;
  summary.style.height = "auto";
  summary.style.height = summary.scrollHeight + "px";
}
window.addEventListener("resize", sizeSummary);
for (const field of [summary, description]) field.addEventListener("input", () => {
  if (field === summary) {
    summary.value = summary.value.replace(/\n+/g, " ");
    sizeSummary();
  }
  updateSelection();
  selectRow(selected[0]);
});

function details(lines) {
  comparePanel.hidden = true;
  code.hidden = false;
  code.scrollTo(0, 0);
  let number;
  $("#code").replaceChildren(...lines.map((text) => {
    const row = document.createElement("span");
    const hunk = text.match(/^@@ .*?\+(\d+)/);
    if (hunk) number = Number(hunk[1]);
    if (number !== undefined) {
      const n = !hunk && !text.startsWith("-") ? number++ : "";
      const gutter = element("i", n);
      gutter.setAttribute("aria-hidden", "true");
      row.append(gutter);
    }
    row.append(text);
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
  $("#hint").textContent = [t("x select   c commit", "x выбор   c коммит"), t("Commit → file → patch", "Коммит → файл → патч"), t("F7 compare   F4 Sync", "F7 сравнить   F4 Sync"), t("↑ ↓ select worktree", "↑ ↓ выбор копии"), t("↑ ↓ inspect stash", "↑ ↓ выбор stash")][page];
  panes.classList.toggle("history", page === 1);
  panes.classList.toggle("branches", page === 2);
  $(".file-list").hidden = page !== 1;
  if (page === 0) {
    updateSelection();
    sizeSummary();
  } else $("#label").textContent = ["", "Commits", "Branches", "Checkouts", "Stashes"][page] + " · " + pages[page].length;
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
      const meta = element("small", "");
      meta.append(element("code", key), "  " + publication(file));
      label.append(meta);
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
    check.setAttribute("aria-label", t("Include ", "Включить ") + title + t(" in sample commit", " в пример коммита"));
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
  sizeSummary();
  $("#enlarge").setAttribute("aria-pressed", expanded);
  $("#enlarge").setAttribute("aria-label", expanded ? t("Exit expanded view", "Свернуть демонстрацию") : t("Expand terminal", "Развернуть демонстрацию"));
  for (const other of $$("header, footer, .intro, .caption, .chapter")) other.inert = expanded;
  $("#hint").textContent = expanded ? t("Esc shrink", "Esc свернуть") : t("↑ ↓ move   F6 branches   ; actions", "↑ ↓ выбор   F6 ветки   ; действия");
  $("#enlarge").focus({preventScroll: true});
}
function showHelp() {
  if (!commands.hidden) {
    setMenu(false);
    actions.focus();
  }
  $("#filename").textContent = t("Demo controls", "Клавиши демо");
  details([
    t("1–5    switch view", "1–5    сменить вкладку"),
    t("F2     switch project", "F2     сменить проект"),
    "F3     Switch", "F4     Sync", "F5     Fetch", "F6     Branches", "F7     Compare",
    t("← →    change view", "← →    сменить вкладку"),
    t("↑ ↓    select row", "↑ ↓    выбрать строку"),
    t("x      toggle file", "x      отметить файл"),
    t("c      edit summary", "c      ввести заголовок"),
    t("Enter ×2  edit description", "Enter ×2  ввести описание"),
    t("Ctrl+S preview commit", "Ctrl+S показать пример коммита"),
    t("/      search list", "/      найти в списке"),
    ";      Actions → Bisect", t("Esc    back", "Esc    вернуться"),
  ]);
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
$("#repos").addEventListener("click", projectMenu);
$("#themes").addEventListener("click", themeMenu);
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
  if (!commands.hidden && !actions.contains(event.target) && !event.target.closest("[data-command=actions]")) setMenu(false);
});
$("#write").addEventListener("click", writeMessage);
$("#open-bisect").addEventListener("click", openBisect);
$("#close-bisect").addEventListener("click", () => bisect.close());
$$("[data-command]").forEach(button => button.addEventListener("click", () => {
  const target = $("#" + button.dataset.command);
  target.focus({preventScroll: true});
  target.click();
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
$("#help").addEventListener("click", showHelp);
$("#branches").addEventListener("click", () => showBranches());
document.addEventListener("keydown", (event) => {
  if (bisect.open || modal.open) return;
  if (event.target === query) {
    if (event.key === "Escape" || event.key === "Enter") {
      event.preventDefault();
      selectRow(selected[page], true);
    }
    return;
  }
  if (demo.contains(event.target) && event.key === "F2") {
    event.preventDefault();
    projectMenu();
    return;
  }
  if ([summary, divider, description].includes(event.target)) {
    if (event.key === "Escape") selectRow(selected[0], true);
    else if (event.target === summary && event.key === "Enter") {
      event.preventDefault();
      divider.focus();
    } else if (event.target === divider && event.key === "ArrowUp") summary.focus();
    else if (event.target === divider && event.key === "ArrowDown") description.focus();
    else if (event.ctrlKey && event.key.toLowerCase() === "u") {
      event.preventDefault();
      summary.value = description.value = "";
      updateSelection();
      sizeSummary();
      selectRow(selected[0]);
      summary.focus();
    } else if (event.ctrlKey && event.key.toLowerCase() === "s") {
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
  // Only the demo handles application shortcuts. Keep native browser keys elsewhere.
  const inside = demo.contains(event.target);
  if (/^[1-5]$/.test(event.key) && (inside || event.target === document.body && demo.getBoundingClientRect().top < innerHeight && demo.getBoundingClientRect().bottom > 160)) {
    showPage(Number(event.key) - 1, true);
    return;
  }
  if (!inside) return;
  if (page === 1 && $("#changed").contains(event.target) &&
      ["ArrowDown", "ArrowUp", "j", "k"].includes(event.key)) {
    const rows = [...$("#changed").children];
    const step = ["ArrowDown", "j"].includes(event.key) ? 1 : -1;
    const target = rows[(rows.indexOf(event.target) + step + rows.length) % rows.length];
    target.focus();
    target.click();
  }
  else if (event.key === "Enter" && page === 1 && ($("#rows").contains(event.target) || $(".tabs").contains(event.target))) {
    $("#changed [aria-pressed=true]").focus();
  }
  else if (event.key === "F3") quickSwitch();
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
showPage(1);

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
  const description = !ended ? t("Test result for ", "Как прошёл тест на коммите ") :
    (bad === good + 1 ? t("First bad commit · ", "Первый проблемный коммит — ") : t("Skipped commits leave several candidates · ", "Пропуски оставили несколько кандидатов — "));
  $("#progress").replaceChildren(description, label, ended ? "." : t("? Choose a result.", "? Выберите результат для примера."));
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
  if (verified) {
    $("#quick-label").textContent = t("Homebrew · Stable", "Homebrew · Стабильная");
    $("#quick-platform").textContent = "macOS / Linux / WSL2";
    const formula = element("span", "mr-lexus/tap/forkrock");
    formula.className = "quick-command-arg";
    $("#quick-command").replaceChildren("brew install --formula ", formula);
  }
}

async function releases() {
  const status = $("#release-state");
  try {
    const release = await metadata("/releases/latest");
    if (!release) {
      status.textContent = t("No stable release yet.", "Стабильный релиз пока не опубликован.");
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
    downloads.push({name: "SHA256SUMS", label: t("Checksums", "Контрольные суммы")});
    if (!downloads.every(({name}) => files.has(name))) {
      status.textContent = t("Release incomplete. Build from source or see GitHub Releases.", "Комплект файлов релиза пока неполный. Доступна сборка из исходников.");
      return;
    }
    status.textContent = t("Stable release ", "Стабильная версия ") + tag;
    $("#release-link").href = repo + "/releases/tag/" + tag;
    $("#release-link").textContent = tag + " ↗";
    $("#assets").replaceChildren();
    for (const {name, label} of downloads) link($("#assets"), label, base + name);
    $("#install-command").textContent = "cargo install --locked --git " + repo + ".git --tag " + tag + " forkrock";
    const unix = downloads.filter(({name}) => name.endsWith(".tar.gz"))
      .map(({name}) => ({url: base + name, digest: files.get(name)}));
    // A missing or unreachable tap must not hide verified GitHub downloads.
    verifyFormula(unix).catch(() => { /* Keep the local launch example. */ });
  } catch {
    // Keep the pinned stable links and matching install command available offline.
  }
}

function copyButton(button, command, status) {
  $(button).hidden = false;
  $(button).addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText($(command).textContent);
      $(status).textContent = t("Copied", "Команда скопирована");
    } catch {
      const range = document.createRange();
      range.selectNodeContents($(command));
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      $(status).textContent = t("Copy the selection", "Скопируйте выделенную команду");
    }
  });
}
copyButton("#copy", "#install-command", "#copied");
copyButton("#copy-beta", "#beta-command", "#beta-copied");
copyButton("#copy-quick", "#quick-command", "#quick-copied");
releases();

// Picture links open the full-size PNG without scripting.
for (const item of $$("#screen-list a")) {
  item.addEventListener("click", event => {
    if (event.ctrlKey || event.shiftKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    $("#screen-list [aria-current]").removeAttribute("aria-current");
    item.setAttribute("aria-current", "true");
    $("#shot").src = item.href;
    $("#shot").alt = item.textContent;
    $("#shot-text").textContent = item.dataset.description;
    $("#original").href = $("#png").href = item.href;
  });
}
for (const link of $$(".languages a")) {
  link.addEventListener("click", () => { link.hash = location.hash; });
}
