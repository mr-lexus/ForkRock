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
  [
    ["a924f1a", "Filter routes", ["commit a924f1a", "feat/routes", "", "Filter closed routes", "", " src/routes.rs   | 4 +++-", " tests/routes.rs | 5 +++++"]],
    ["1946a7c", "Fix zoom", ["commit 1946a7c", "main", "", "Fix zoom at high altitude", "", "- self.level += 1;", "+ self.level = 12;"]],
    ["7b515ba", "Add markers", ["commit 7b515ba", "", "Add custom map markers", "", "+ pub struct Marker {", "+     pub label: String,", "+ }"]],
    ["42b9031", "Map tiles", ["commit 42b9031", "tag: v1.0", "", "Cache offline tiles", "", " src/cache.rs   | 19 +++++"]],
  ],
  [
    ["●", "feat/routes", ["~/atlas", "HEAD a924f1a", "", "Index      1", "Disk       2", "Untracked  1", "", " M src/routes.rs", " M src/map.rs", " A tests/routes.rs"]],
    ["○", "main", ["~/atlas-main", "HEAD 1946a7c", "", "Clean working tree", "origin/main · ↑0 ↓0"]],
    ["○", "fix/markers", ["~/atlas-markers", "HEAD 7b515ba", "", "Index      0", "Disk       1", "", " M src/marker.rs"]],
  ],
];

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
  $("#filename").textContent = "Пример коммита · feat/routes";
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
  $("#code").scrollTo(0, 0);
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
  const [, title, lines] = pages[page][current];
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
  if (page === 0) updateSelection();
  else $("#label").textContent = tabs[page].textContent.slice(2).trim() + " · " + pages[page].length;
  $("#rows").replaceChildren(...pages[page].map((file, i) => {
    const [key, title] = file;
    const button = document.createElement("button");
    const id = document.createElement("i");
    id.textContent = key;
    const label = document.createElement("span");
    label.textContent = title;
    button.append(id, label);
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
  $("#hint").textContent = expanded ? "Esc свернуть" : "↑ ↓ выбор   1–3 вкладки   ; действия";
  $("#enlarge").focus({preventScroll: true});
}
function showHelp() {
  if (!commands.hidden) {
    setMenu(false);
    actions.focus();
  }
  $("#filename").textContent = "Справка";
  details(["1–3   сменить вкладку", "← →   предыдущая / следующая", "↑ ↓   выбрать строку", "x     отметить файл", "c     ввести заголовок", "Ctrl+S   показать пример коммита", "/     найти в списке", ";     открыть Actions", "4     открыть Bisect", "Esc   вернуться"]);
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
  if (bisect.open) return;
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
    else showPage(Number(event.key) - 1, true);
    return;
  }
  if (!inside) return;
  if (event.key === "ArrowRight") showPage(page + 1, true);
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
    for (const guide of $$("#manuals a, #bisect a")) guide.href = guide.href.replace("/blob/develop/", "/blob/" + tag + "/");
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
