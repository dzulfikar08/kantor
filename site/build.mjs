// Builds the static site into site/dist. No dependencies: `node site/build.mjs`.
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { en, id } from "./src/strings.mjs";

const root = dirname(fileURLToPath(import.meta.url));
const src = join(root, "src");
const dist = join(root, "dist");
const SITE = "https://kantor.paparanai.id";
const GH = "https://github.com/dzulfikar08/kantor";
const DL = `${GH}/releases/latest/download`;
// The Kantor product on Polar (organisation Joyo Digitama Solusi). After paying, Polar sends the
// buyer to /thanks/, which has the downloads.
const BUY = "https://buy.polar.sh/polar_cl_Qz1IGroq9QK6CPca8I2e4tQT9SvzWOxWnzPqv237hMe";
// Flip to true for the first release that has Kantor-Setup-{x64,arm64}.exe and
// Kantor-{x64,arm64}.zip (release.yml), then rebuild and redeploy. Until then the Windows card
// says "not available yet" and Windows visitors are pointed at the other downloads.
// KANTOR_SITE_WINDOWS=1 node site/build.mjs previews the Windows downloads.
const WINDOWS_RELEASED = true; // v0.4.0 (2026-11-13) is the first release with Windows downloads
const SHOT_W = 1550;
const SHOT_H = 975;

rmSync(dist, { recursive: true, force: true });
mkdirSync(join(dist, "assets"), { recursive: true });
mkdirSync(join(dist, "id"), { recursive: true });

// Fingerprinted CSS and JS, so they can be cached for a year.
function asset(name) {
  const body = readFileSync(join(src, name));
  const hash = createHash("sha256").update(body).digest("hex").slice(0, 10);
  const [base, ext] = name.split(".");
  const out = `${base}.${hash}.${ext}`;
  writeFileSync(join(dist, "assets", out), body);
  return `/assets/${out}`;
}
const css = asset("site.css");
const js = asset("site.js");

cpSync(join(src, "img"), join(dist, "img"), { recursive: true });
// Images keep their names; a content hash in the query makes a new screenshot show at once
// (the CDN and browsers cache /img/* for a day).
const img = (name) =>
  `/img/${name}?v=${createHash("sha256").update(readFileSync(join(src, "img", name))).digest("hex").slice(0, 10)}`;
for (const f of readdirSync(join(root, "static"))) cpSync(join(root, "static", f), join(dist, f));

const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const APPS = ["sheets", "docs", "slides"];

// A window capture in both themes. `name` is the file stem in src/img (name-dark-800.avif...).
function picture(name, alt, first, sizes = "(min-width: 1180px) 1100px, calc(100vw - 2.5rem)") {
  const set = (theme, ext) => `${img(`${name}-${theme}-800.${ext}`)} 800w, ${img(`${name}-${theme}-1550.${ext}`)} 1550w`;
  const sources = ["dark", "light"]
    .flatMap((theme) =>
      ["avif", "webp", "png"].map(
        (ext) =>
          `<source type="image/${ext}" media="(prefers-color-scheme: ${theme})" srcset="${set(theme, ext)}" sizes="${sizes}">`,
      ),
    )
    .join("\n          ");
  const load = first ? 'fetchpriority="high"' : 'loading="lazy"';
  return `<picture>
          ${sources}
          <img src="${img(`${name}-light-1550.png`)}" srcset="${set("light", "png")}" sizes="${sizes}" width="${SHOT_W}" height="${SHOT_H}" alt="${esc(alt)}" ${load} decoding="async">
        </picture>`;
}

// The thesis section: PLS-SEM in Sheets (with its screenshot), citations and equations in Docs.
function thesis(t) {
  const h = t.thesis;
  return `<section class="thesis" id="thesis" aria-labelledby="thesis-h" tabindex="-1">
      <div class="wrap">
        <div class="pap-head">
          <h2 id="thesis-h">${h.h2}</h2>
          <p class="pap-lede">${h.lede}</p>
        </div>
        <figure class="pap-shot">
          <div class="window">
          ${picture(h.statsShot, h.statsShotAlt, false)}
          </div>
          <figcaption class="caption">${h.statsShotCaption}</figcaption>
        </figure>
        <div class="thesis-stats app-sheets">
          <h3>${h.statsH3}</h3>
          <dl class="thesis-list thesis-list-wide">
            ${h.stats.map(([dt, dd]) => `<div><dt>${dt}</dt><dd>${dd}</dd></div>`).join("\n            ")}
          </dl>
          <p class="thesis-check">${h.statsCheck}</p>
        </div>${
          h.importShot
            ? `
        <figure class="pap-shot">
          <div class="window">
          ${picture(h.importShot, h.importShotAlt, false)}
          </div>
          <figcaption class="caption">${h.importShotCaption}</figcaption>
        </figure>`
            : ""
        }
        <figure class="pap-shot">
          <div class="window">
          ${picture(h.shot, h.shotAlt, false)}
          </div>
          <figcaption class="caption">${h.shotCaption}</figcaption>
        </figure>
        <div class="thesis-grid">
          <div class="thesis-pls app-sheets">
            <h3>${h.plsH3}</h3>
            <dl class="thesis-list">
              ${h.pls.map(([dt, dd]) => `<div><dt>${dt}</dt><dd>${dd}</dd></div>`).join("\n              ")}
            </dl>
            <p class="thesis-check">${h.plsCheck}</p>
          </div>
          <div class="thesis-docs app-docs">
            <div class="thesis-cite">
              <h3>${h.citeH3}</h3>
              ${h.cite.map((p) => `<p>${p}</p>`).join("\n              ")}
            </div>
            <div class="thesis-cite thesis-eq">
              <h3>${h.eqH3}</h3>
              ${h.eq.map((p) => `<p>${p}</p>`).join("\n              ")}
            </div>
          </div>
        </div>${
          h.modShot
            ? `
        <figure class="pap-shot">
          <div class="window">
          ${picture(h.modShot, h.modShotAlt, false)}
          </div>
          <figcaption class="caption">${h.modShotCaption}</figcaption>
        </figure>`
            : ""
        }${
          h.eqShot
            ? `
        <figure class="pap-shot thesis-eq-shot">
          <div class="window">
          ${picture(h.eqShot, h.eqShotAlt, false)}
          </div>
          <figcaption class="caption">${h.eqShotCaption}</figcaption>
        </figure>`
            : ""
        }${[
          [h.cbShot, h.cbShotAlt, h.cbShotCaption, h.cbH3, h.cb, "app-sheets"],
          [h.qualShot, h.qualShotAlt, h.qualShotCaption, h.qualH3, h.qual, "app-qual"],
          [h.fmtShot, h.fmtShotAlt, h.fmtShotCaption, h.fmtH3, h.fmt, "app-docs"],
          [h.defShot, h.defShotAlt, h.defShotCaption, h.defH3, h.def, "app-slides"],
        ]
          .filter(([shot]) => shot)
          .map(
            ([shot, alt, caption, h3, items, app]) => `
        <figure class="pap-shot">
          <div class="window">
          ${picture(shot, alt, false)}
          </div>
          <figcaption class="caption">${caption}</figcaption>
        </figure>
        <div class="thesis-stats ${app}">
          <h3>${h3}</h3>
          <dl class="thesis-list thesis-list-wide">
            ${items.map(([dt, dd]) => `<div><dt>${dt}</dt><dd>${dd}</dd></div>`).join("\n            ")}
          </dl>
        </div>`,
          )
          .join("")}
      </div>
    </section>`;
}

// The Paparan AI section: what it does, examples, how to start, price, privacy.
function paparan(t) {
  const p = t.pap;
  return `<section class="paparan" id="paparan" aria-labelledby="pap-h" tabindex="-1">
      <div class="wrap">
        <div class="pap-head">
          <h2 id="pap-h">${p.h2}</h2>
          <p class="pap-lede">${p.lede}</p>
        </div>
        <figure class="pap-shot">
          <div class="window">
          ${picture(p.shot, p.shotAlt, false)}
          </div>
          <figcaption class="caption">${p.shotCaption}</figcaption>
        </figure>
        <div class="pap-grid">
          <div class="pap-col">
          <div class="pap-asks">
            <h3>${p.asksH3}</h3>
            <ul class="asks">
              ${p.asks
                .map(
                  (a) => `<li class="ask app-${a.app}">
                <p class="ask-q">${a.ask}</p>
                <p class="ask-a">${a.get}</p>
              </li>`,
                )
                .join("\n              ")}
            </ul>
          </div>
          <div class="pap-trust">
            <p>${p.privacy}</p>
            <p>${p.free}</p>
            <a class="btn btn-secondary" href="https://paparanai.id"><span class="btn-label">${p.more}</span><span class="btn-meta">paparanai.id</span></a>
          </div>
          </div>
          <div class="pap-col">
          <div class="pap-start">
            <h3>${p.startH3}</h3>
            <ol class="steps">${p.start.map((s) => `<li>${s}</li>`).join("")}</ol>
          </div>
          <div class="pap-price">
            <h3>${p.priceH3}</h3>
            <p>${p.priceText}</p>
            <table class="packs">
              <caption>${p.packsLabel}</caption>
              <tbody>
                ${p.packs.map(([c, idr, usd]) => `<tr><th scope="row">${c}</th><td>${idr}</td><td>${usd}</td></tr>`).join("\n                ")}
              </tbody>
            </table>
            <p class="pap-note">${p.packsNote}</p>
          </div>
          </div>
        </div>
      </div>
    </section>`;
}

// The page text with Windows downloads switched on.
function withWindows(t) {
  return {
    ...t,
    title: t.win.title,
    lede: t.win.lede,
    facts: [...t.facts.slice(0, -1), t.win.fact],
  };
}

function windowsCard(t) {
  if (!WINDOWS_RELEASED) {
    return `<article class="platform platform-off" id="p-windows" data-os="windows" aria-labelledby="win-h">
            <p class="yours" hidden>${t.yourComputer}</p>
            <h3 id="win-h">${t.windows.name}</h3>
            <p>${t.windows.text}</p>
          </article>`;
  }
  const w = t.win;
  return `<article class="platform" id="p-windows" data-os="windows" aria-labelledby="win-h">
            <p class="yours" hidden>${t.yourComputer}</p>
            <h3 id="win-h">${t.windows.name}</h3>
            <p class="req">${w.req}</p>
            <div class="btn-row">
              <a class="btn btn-primary" id="win-x64" href="${DL}/Kantor-Setup-x64.exe" data-asset="Kantor-Setup-x64.exe"><span class="btn-label">${w.buttonX64}</span><span class="btn-meta">${w.buttonX64Meta}</span></a>
              <a class="btn btn-secondary" id="win-arm" href="${DL}/Kantor-Setup-arm64.exe" data-asset="Kantor-Setup-arm64.exe"><span class="btn-label">${w.buttonArm}</span><span class="btn-meta">${w.buttonArmMeta}</span></a>
            </div>
            <p class="asset-note" data-for="Kantor-Setup-x64.exe Kantor-Setup-arm64.exe" hidden></p>
            <ol class="steps">${w.steps.map((s) => `<li>${s}</li>`).join("")}</ol>
            <p class="req">${w.portable.replaceAll("{dl}", DL)}</p>
          </article>`;
}

// The title bar shared by the home page and /releases/. `base` prefixes the in-page anchors
// (empty on the home page); `langPath` is this page in the other language.
function topBar(t, other, base, langPath = other.path, current = false) {
  return `<a class="skip" href="#main">${t.skip}</a>
  <header class="top">
    <div class="wrap top-row">
      <a class="brand" href="${t.path}"><img src="/favicon.svg" width="28" height="28" alt="">Kantor</a>
      <nav aria-label="${t.navLabel}">
        <ul class="nav">
          <li><a href="${base}#download">${t.navDownload}</a></li>
          <li class="nav-thesis"><a href="${base}#thesis">${t.navThesis}</a></li>
          <li class="nav-pap"><a href="${base}#paparan">${t.navPaparan}</a></li>
          <li class="nav-limits"><a href="${base}#limits">${t.navLimits}</a></li>
          <li class="nav-rel"><a href="${t.lang === "id" ? "/id/releases/" : "/releases/"}"${current ? ' aria-current="page"' : ""}>${t.navReleases}</a></li>
          <li class="nav-gh"><a href="${GH}">${t.navSource}</a></li>
          <li><a class="lang" href="${langPath}" hreflang="${other.lang}" lang="${other.lang}" aria-label="${t.switchLangLabel}"><span class="lang-long">${t.switchLang}</span><span class="lang-short" aria-hidden="true">${t.switchLangShort}</span></a></li>
        </ul>
      </nav>
    </div>
  </header>`;
}

function footer(t, other, langPath = other.path) {
  return `<footer class="foot">
    <div class="wrap foot-row">
      <p class="foot-brand"><img src="/favicon.svg" width="20" height="20" alt="">Kantor</p>
      <ul class="foot-links">
        <li><a href="${GH}">${t.footSource}</a></li>
        <li><a href="${t.lang === "id" ? "/id/releases/" : "/releases/"}">${t.footReleases}</a></li>
        <li><a href="${GH}/blob/main/CHANGELOG.md">${t.footChangelog}</a></li>
        <li><a href="${GH}/blob/main/LICENSE">${t.footLicense}</a></li>
        <li><a href="${t.lang === "id" ? "/id/privacy/" : "/privacy/"}">${t.footPrivacy}</a></li>
        <li><a href="${langPath}" hreflang="${other.lang}" lang="${other.lang}">${t.switchLang}</a></li>
      </ul>
      <p class="by">${t.footBy} <a href="https://paparanai.id">Paparan AI</a></p>
    </div>
  </footer>`;
}

// Text the script needs for the states it switches between.
function scriptText(t) {
  const i18n = {
    lang: t.lang,
    verLoading: t.verLoading,
    verOk: t.verOk,
    verNotes: t.verNotes,
    verError: t.verError,
    verNone: t.verNone,
    assetMissing: t.assetMissing,
    copied: t.linux.copied,
    copy: t.linux.copy,
    copyFail: t.linux.copyFail,
  };
  return `<script type="application/json" id="i18n">${JSON.stringify(i18n).replace(/</g, "\\u003c")}</script>`;
}

// Where Polar sends buyers: the downloads. Not linked from the site and not for search engines.
function thanksPage(t, other) {
  const path = (x) => (x.lang === "id" ? "/id/thanks/" : "/thanks/");
  return `<!doctype html>
<html lang="${t.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="robots" content="noindex">
  <title>${t.thanks.title}</title>
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="${css}">
  <script src="${js}" defer></script>
  ${scriptText(t)}
</head>
<body>
  ${topBar(t, other, t.path, path(other))}

  <main id="main">
    <section class="download" aria-labelledby="h1">
      <div class="wrap">
        <div class="dl-head">
          <h1 id="h1">${t.thanks.h1}</h1>
          <p>${t.thanks.text}</p>
          <p>${t.thanks.help}</p>
          <p class="version" id="version" role="status" aria-live="polite"></p>
        </div>
        <div class="platforms" id="platforms">
          <article class="platform" id="p-mac" data-os="mac" aria-labelledby="mac-h">
            <p class="yours" hidden>${t.yourComputer}</p>
            <h3 id="mac-h">${t.mac.name}</h3>
            <p class="req">${t.mac.req}</p>
            <a class="btn btn-primary" href="${DL}/Kantor.dmg" data-asset="Kantor.dmg"><span class="btn-label">${t.mac.button}</span></a>
            <p class="asset-note" data-for="Kantor.dmg" hidden></p>
            <ol class="steps">${t.mac.steps.map((s) => `<li>${s}</li>`).join("")}</ol>
          </article>
          <article class="platform" id="p-linux" data-os="linux" aria-labelledby="linux-h">
            <p class="yours" hidden>${t.yourComputer}</p>
            <h3 id="linux-h">${t.linux.name}</h3>
            <p class="req">${t.linux.req}</p>
            <div class="btn-row">
              <a class="btn btn-primary" id="linux-x64" href="${DL}/Kantor-x86_64.AppImage" data-asset="Kantor-x86_64.AppImage"><span class="btn-label">${t.linux.buttonX64}</span><span class="btn-meta">${t.linux.buttonX64Meta}</span></a>
              <a class="btn btn-secondary" id="linux-arm" href="${DL}/Kantor-aarch64.AppImage" data-asset="Kantor-aarch64.AppImage"><span class="btn-label">${t.linux.buttonArm}</span><span class="btn-meta">${t.linux.buttonArmMeta}</span></a>
            </div>
            <p class="asset-note" data-for="Kantor-x86_64.AppImage Kantor-aarch64.AppImage" hidden></p>
            <ol class="steps">${t.linux.steps.map((s) => `<li>${s}</li>`).join("")}</ol>
            <div class="term">
              <h4>${t.linux.termH}</h4>
              <p>${t.linux.termText}</p>
              <div class="cmd">
                <code id="install-cmd">curl -fsSL https://raw.githubusercontent.com/dzulfikar08/kantor/main/scripts/install.sh | sh</code>
                <button class="copy" type="button" data-copy="install-cmd" hidden>${t.linux.copy}</button>
              </div>
              <p class="copy-status" role="status" aria-live="polite"></p>
            </div>
          </article>
          ${windowsCard(t)}
        </div>
      </div>
    </section>
  </main>

  ${footer(t, other, path(other))}
</body>
</html>
`;
}

function page(t, other) {
  if (WINDOWS_RELEASED) t = withWindows(t);
  const url = SITE + t.path;
  const ogImage = `${SITE}${img("og.png")}`;
  return `<!doctype html>
<html lang="${t.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(t.title)}</title>
  <meta name="description" content="${esc(t.description)}">
  <link rel="canonical" href="${url}">
  <link rel="alternate" hreflang="en" href="${SITE}/">
  <link rel="alternate" hreflang="id" href="${SITE}/id/">
  <link rel="alternate" hreflang="x-default" href="${SITE}/">
  <meta name="color-scheme" content="light dark">
  <meta name="theme-color" media="(prefers-color-scheme: light)" content="#f6f7fa">
  <meta name="theme-color" media="(prefers-color-scheme: dark)" content="#11141c">
  <link rel="icon" href="/favicon.ico" sizes="48x48">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="Kantor">
  <meta property="og:title" content="${esc(t.title)}">
  <meta property="og:description" content="${esc(t.description)}">
  <meta property="og:url" content="${url}">
  <meta property="og:locale" content="${t.locale}">
  <meta property="og:locale:alternate" content="${other.locale}">
  <meta property="og:image" content="${ogImage}">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="${esc(t.ogAlt)}">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:title" content="${esc(t.title)}">
  <meta name="twitter:description" content="${esc(t.description)}">
  <meta name="twitter:image" content="${ogImage}">
  <meta name="twitter:image:alt" content="${esc(t.ogAlt)}">
  <link rel="stylesheet" href="${css}">
  <script src="${js}" defer></script>
  ${scriptText(t)}
</head>
<body>
  ${topBar(t, other, "")}

  <main id="main">
    <section class="hero wrap" aria-labelledby="h1">
      <div class="hero-text">
        <h1 id="h1">${t.h1}</h1>
        <p class="lede">${t.lede}</p>
        <div class="cta" id="cta">
          <a class="btn btn-primary" href="${BUY}"><span class="btn-label">${t.buyCta}</span></a>
          <a class="cta-other" href="#download">${t.buyOther}</a>
          <p class="cta-meta">${t.buyMeta}</p>
        </div>
      </div>
      <div class="hero-aside">
        <ul class="facts">${t.facts.map((f) => `<li>${f}</li>`).join("")}</ul>
        <p class="preview">${t.preview}</p>
      </div>

      <figure class="shots">
        <div class="tabs" role="tablist" aria-label="${t.shotsLabel}">
          ${APPS.map(
            (a, i) =>
              `<button class="tab tab-${a}" role="tab" id="tab-${a}" aria-controls="panel-${a}" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}" type="button">${t.shots[a].tab}</button>`,
          ).join("\n          ")}
        </div>
        ${APPS.map(
          (a, i) => `<div class="panel" role="tabpanel" tabindex="0" id="panel-${a}" aria-labelledby="tab-${a}"${i === 0 ? "" : " hidden"}>
        <div class="window">
        ${picture(a, t.shots[a].alt, i === 0)}
        </div>
        <p class="caption">${t.shots[a].caption}</p>
      </div>`,
        ).join("\n        ")}
        <figcaption class="shots-note">${t.shotsNote}</figcaption>
      </figure>
    </section>

    <section class="what" aria-labelledby="what-h">
      <div class="wrap">
        <h2 id="what-h">${t.whatH2}</h2>
        <ul class="apps">
          ${APPS.map(
            (a) => `<li class="app app-${a}">
            <h3>${t.apps[a].name}</h3>
            <p class="formats">${t.apps[a].formats.map((f) => `<span class="kbd">${f}</span>`).join(" ")}</p>
            <p>${t.apps[a].text}</p>
          </li>`,
          ).join("\n          ")}
        </ul>
        <div class="keep">
          <h3>${t.keepH3}</h3>
          <p>${t.keepText}</p>
        </div>
        <dl class="more">
          ${t.more.map(([h, p]) => `<div><dt>${h}</dt><dd>${p}</dd></div>`).join("\n          ")}
        </dl>
      </div>
    </section>

    ${thesis(t)}

    <section class="download" id="download" aria-labelledby="dl-h" tabindex="-1">
      <div class="wrap">
        <div class="dl-head">
          <h2 id="dl-h">${t.buyH2}</h2>
          <p>${t.buyIntro}</p>
        </div>
        <div class="buy">
          <p class="buy-price">${t.buyPrice}</p>
          <p class="req">${t.buyPriceNote}</p>
          <ul class="buy-list">${t.buyList.map((l) => `<li>${l}</li>`).join("")}</ul>
          <a class="btn btn-primary" href="${BUY}"><span class="btn-label">${t.buyButton}</span></a>
          <p class="req">${t.buyAfter}</p>
        </div>
        <div class="licence" id="licence">
          <h3>${t.licH3}</h3>
          <dl class="more">
            ${t.lic.map(([h, p]) => `<div><dt>${h}</dt><dd>${p}</dd></div>`).join("\n            ")}
          </dl>
        </div>
      </div>
    </section>

    ${paparan(t)}

    <section class="limits" id="limits" aria-labelledby="limits-h" tabindex="-1">
      <div class="wrap limits-grid">
        <div>
          <h2 id="limits-h">${t.limitsH2}</h2>
          <p>${t.limitsIntro}</p>
        </div>
        <ul class="gaps">
          ${t.limits.map((l) => `<li>${l}</li>`).join("\n          ")}
        </ul>
        <div class="report">
          <h3>${t.reportH3}</h3>
          <p>${t.reportText}</p>
          <a class="btn btn-secondary" href="${GH}/issues/new"><span class="btn-label">${t.reportButton}</span></a>
        </div>
      </div>
    </section>
  </main>

  ${footer(t, other)}
</body>
</html>
`;
}

writeFileSync(join(dist, "index.html"), page(en, id));
writeFileSync(join(dist, "id", "index.html"), page(id, en));
for (const [t, other, dir] of [[en, id, ["thanks"]], [id, en, ["id", "thanks"]]]) {
  mkdirSync(join(dist, ...dir), { recursive: true });
  writeFileSync(join(dist, ...dir, "index.html"), thanksPage(t, other));
}

// Cloudflare Pages serves 404.html for unknown paths (without it, it would serve the home page).
writeFileSync(
  join(dist, "404.html"),
  `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="robots" content="noindex">
  <title>Page not found: Kantor</title>
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="${css}">
</head>
<body>
  <main id="main" class="wrap notfound">
    <p class="foot-brand"><img src="/favicon.svg" width="28" height="28" alt="">Kantor</p>
    <h1>This page doesn't exist</h1>
    <p lang="id">Halaman ini tidak ada.</p>
    <p><a href="/">Go to the Kantor home page</a> · <a href="/id/" lang="id">Ke halaman utama Kantor</a></p>
  </main>
</body>
</html>
`,
);

// Privacy page (/privacy/, /id/privacy/): English from the repo's PRIVACY.md, Indonesian from
// src/privacy-id.md. Google's OAuth consent screen links here. Only the Markdown those two files
// use: a # heading, paragraphs, a numbered list with nested "-" items, **bold**, *italic*,
// `code`, [links](...) and <https://...>.
function inline(s) {
  const esc = (x) => x.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
  const href = (u) => (/^[a-z]+:/.test(u) ? u : `${GH}/blob/main/${u}`);
  const codes = [];
  s = s.replace(/`([^`]+)`/g, (_, c) => `\u0000${codes.push(esc(c)) - 1}\u0000`);
  s = s.replace(/<(https?:\/\/[^>]+)>/g, (_, u) => `[${u}](${u})`);
  s = esc(s)
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, t, u) => `<a href="${href(u)}">${t}</a>`)
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/\*([^*]+)\*/g, "<em>$1</em>")
    .replace(/(^|[\s(])(https:\/\/[^\s<)]+[^\s<).,])/g, '$1<a href="$2">$2</a>');
  return s.replace(/\u0000(\d+)\u0000/g, (_, i) => `<code>${codes[i]}</code>`);
}
function markdown(md) {
  const out = [];
  let title = "";
  const blocks = md.trim().split(/\n\s*\n/);
  for (const b of blocks) {
    const lines = b.split("\n");
    if (lines[0].startsWith("# ")) {
      title = lines[0].slice(2).trim();
      out.push(`<h1>${inline(title)}</h1>`);
    } else if (/^\d+\. /.test(lines[0])) {
      // Items start at column 0 ("1. "); nested items at "   - "; anything else continues the
      // current item or sub-item.
      const items = [];
      for (const l of lines) {
        if (/^\d+\. /.test(l)) items.push({ text: l.replace(/^\d+\. /, ""), subs: [] });
        else if (/^\s+- /.test(l)) items.at(-1).subs.push(l.replace(/^\s+- /, ""));
        else {
          const it = items.at(-1);
          if (it.subs.length) it.subs[it.subs.length - 1] += " " + l.trim();
          else it.text += " " + l.trim();
        }
      }
      out.push(
        `<ol>${items
          .map(
            (it) =>
              `<li>${inline(it.text)}${
                it.subs.length ? `<ul>${it.subs.map((s) => `<li>${inline(s)}</li>`).join("")}</ul>` : ""
              }</li>`,
          )
          .join("")}</ol>`,
      );
    } else out.push(`<p>${inline(lines.map((l) => l.trim()).join(" "))}</p>`);
  }
  return { title, html: out.join("\n") };
}
const privacy = [
  { lang: "en", path: "/privacy/", md: readFileSync(join(root, "..", "PRIVACY.md"), "utf8"), home: "/", back: "Kantor home page", other: "/id/privacy/", otherName: "Bahasa Indonesia" },
  { lang: "id", path: "/id/privacy/", md: readFileSync(join(root, "src", "privacy-id.md"), "utf8"), home: "/id/", back: "Halaman utama Kantor", other: "/privacy/", otherName: "English" },
];
for (const p of privacy) {
  const { title, html } = markdown(p.md);
  mkdirSync(join(dist, ...p.path.split("/").filter(Boolean)), { recursive: true });
  writeFileSync(
    join(dist, ...p.path.split("/").filter(Boolean), "index.html"),
    `<!doctype html>
<html lang="${p.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${title}: Kantor</title>
  <link rel="canonical" href="${SITE}${p.path}">
  <link rel="alternate" hreflang="en" href="${SITE}/privacy/">
  <link rel="alternate" hreflang="id" href="${SITE}/id/privacy/">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="${css}">
</head>
<body>
  <main id="main" class="wrap prose">
    <p class="foot-brand"><a href="${p.home}"><img src="/favicon.svg" width="28" height="28" alt="">Kantor</a></p>
${html}
    <p><a href="${p.home}">${p.back}</a> · <a href="${p.other}" lang="${p.lang === "en" ? "id" : "en"}">${p.otherName}</a></p>
  </main>
</body>
</html>
`,
  );
}

// Releases (/releases/, /id/releases/): the same release notes as the app's What's New page,
// from releases/releases.json (written by tools/release/notes.py, see changes/README.md).
const RELEASES = JSON.parse(readFileSync(join(root, "..", "releases", "releases.json"), "utf8")).releases;
const NOTE_APPS = [
  ["kantor", "Kantor"],
  ["docs", "Docs"],
  ["sheets", "Sheets"],
  ["slides", "Slides"],
  ["pdf", "PDF"],
  ["notes", "Notes"],
  ["paparan", "Paparan AI"],
];
const NOTE_TYPES = ["breaking", "feat", "fix"];
function releasesPage(t, other) {
  const r = t.rel;
  const path = t.lang === "id" ? "/id/releases/" : "/releases/";
  const otherPath = t.lang === "id" ? "/releases/" : "/id/releases/";
  const dateFmt = new Intl.DateTimeFormat(t.lang === "id" ? "id-ID" : "en-GB", {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
  const items = RELEASES.map((rel, i) => {
    const anchor = `v${rel.version.replaceAll(".", "-")}`;
    const groups = NOTE_APPS.flatMap(([code, label]) => {
      const notes = rel.notes
        .filter((n) => n.app === code)
        .sort((a, b) => NOTE_TYPES.indexOf(a.type) - NOTE_TYPES.indexOf(b.type));
      if (!notes.length) return [];
      return [
        `<div class="rel-app rel-app-${code}">
            <h3>${label}</h3>
            <ul class="rel-notes" role="list">
              ${notes
                .map(
                  (n) =>
                    `<li class="rel-note"><span class="rel-type rel-type-${n.type}">${r.types[n.type]}</span><p>${esc(n[t.lang])}</p></li>`,
                )
                .join("\n              ")}
            </ul>
          </div>`,
      ];
    });
    return `<li class="rel" id="${anchor}">
        <header class="rel-head">
          <h2><a href="#${anchor}">Kantor ${rel.version}</a>${i === 0 ? ` <span class="rel-latest">${r.latest}</span>` : ""}</h2>
          <time datetime="${rel.date}">${dateFmt.format(new Date(`${rel.date}T00:00:00Z`))}</time>
        </header>
        ${groups.join("\n        ")}
      </li>`;
  });
  return `<!doctype html>
<html lang="${t.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(r.title)}</title>
  <meta name="description" content="${esc(r.description)}">
  <link rel="canonical" href="${SITE}${path}">
  <link rel="alternate" hreflang="en" href="${SITE}/releases/">
  <link rel="alternate" hreflang="id" href="${SITE}/id/releases/">
  <link rel="alternate" hreflang="x-default" href="${SITE}/releases/">
  <meta name="color-scheme" content="light dark">
  <meta name="theme-color" media="(prefers-color-scheme: light)" content="#f6f7fa">
  <meta name="theme-color" media="(prefers-color-scheme: dark)" content="#11141c">
  <link rel="icon" href="/favicon.ico" sizes="48x48">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="stylesheet" href="${css}">
</head>
<body>
  ${topBar(t, other, t.path, otherPath, true)}

  <main id="main" class="wrap releases">
    <div class="rel-intro">
      <h1>${r.h1}</h1>
      <p class="lede">${r.lede}</p>
      <p class="rel-dev">${r.dev}</p>
    </div>
    <ol class="rel-list" role="list">
      ${items.join("\n      ")}
    </ol>
  </main>

  ${footer(t, other, otherPath)}
</body>
</html>
`;
}
mkdirSync(join(dist, "releases"), { recursive: true });
mkdirSync(join(dist, "id", "releases"), { recursive: true });
writeFileSync(join(dist, "releases", "index.html"), releasesPage(en, id));
writeFileSync(join(dist, "id", "releases", "index.html"), releasesPage(id, en));

// Every key in `en` must have an Indonesian counterpart.
// Nested objects too (pap, shots, win...), so a new English string can't ship without its
// Indonesian one.
function missingKeys(a, b, at = "") {
  return Object.keys(a).flatMap((k) => {
    if (!(k in b)) return [at + k];
    const [x, y] = [a[k], b[k]];
    return x && typeof x === "object" && !Array.isArray(x) && y && typeof y === "object"
      ? missingKeys(x, y, `${at}${k}.`)
      : Array.isArray(x) && Array.isArray(y) && x.length !== y.length
        ? [`${at}${k} (${x.length} items vs ${y.length})`]
        : [];
  });
}
const missing = missingKeys(en, id);
if (missing.length) throw new Error(`id is missing: ${missing.join(", ")}`);
// Copy rule: no em dashes anywhere in the output.
for (const f of [
  "index.html",
  "id/index.html",
  "privacy/index.html",
  "id/privacy/index.html",
  "releases/index.html",
  "id/releases/index.html",
]) {
  if (readFileSync(join(dist, f), "utf8").includes("\u2014")) throw new Error(`em dash in ${f}`);
}
console.log(`built ${dist}`);
