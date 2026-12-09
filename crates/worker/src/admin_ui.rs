//! The /admin pages: search/add, add by id, manual add, and a per-entry edit page with cover
//! upload and a confirmed delete. Covers are encoded to WebP in the browser because the Worker's
//! free-tier CPU limit is ~10 ms.

use crate::public_ui::{theme_picker, CSS, FAVICON_LINKS, THEME_INIT, THEME_JS};
use catalogged_core::{Entry, Kind, MAX_COVER_BYTES};
use maud::{html, Markup, PreEscaped, DOCTYPE};

/// Shared browser helpers. `toWebp` takes an image URL or a File, scales to at most 500px wide
/// (poster size) and steps quality down until it fits under the size cap.
const COMMON_JS: &str = r#"
const $ = (s) => document.querySelector(s);
const MAX = __MAX__;
let msgTimer;
// Toast: busy (spinner) while a message ends in an ellipsis, error on failures, otherwise ok and auto-hides.
function msg(t, type) {
  const el = $('#msg'); clearTimeout(msgTimer);
  type = type || (/fail|error|refus|cannot/i.test(t) ? 'err' : /…$/.test(t) ? 'busy' : 'ok');
  el.textContent = t; el.className = t ? type : '';
  if (t && type === 'ok') msgTimer = setTimeout(() => { el.textContent = ''; el.className = ''; }, 8000);
}
// Disable a form's buttons and dim it while `fn` runs, so a slow save can't be double-submitted.
async function busy(el, fn) {
  const btns = [...el.querySelectorAll('button')];
  btns.forEach((b) => (b.disabled = true)); el.setAttribute('aria-busy', 'true');
  try { return await fn(); } finally { btns.forEach((b) => (b.disabled = false)); el.removeAttribute('aria-busy'); }
}
const SOURCE = { movie: 'tmdb', show: 'tmdb', book: 'open_library', game: 'igdb' };

async function loadImage(src) {
  const img = new Image();
  if (typeof src === 'string') { img.crossOrigin = 'anonymous'; img.src = src; }
  else img.src = URL.createObjectURL(src);
  await img.decode();
  return img;
}

async function toWebp(src) {
  let img;
  try { img = await loadImage(src); }
  catch (e) {
    // Most hosts send no CORS headers, so the canvas can't read them: relay through the Worker.
    if (typeof src !== 'string') throw e;
    img = await loadImage(`/admin/api/image?url=${encodeURIComponent(src)}`);
  }
  const scale = Math.min(1, 500 / img.naturalWidth);
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(img.naturalWidth * scale); canvas.height = Math.round(img.naturalHeight * scale);
  canvas.getContext('2d').drawImage(img, 0, 0, canvas.width, canvas.height);
  let native = true; // Safari and iOS cannot encode WebP from a canvas: toBlob hands back a PNG
  for (const q of [0.82, 0.7, 0.55, 0.4]) {
    const blob = native ? await new Promise((res) => canvas.toBlob(res, 'image/webp', q)) : null;
    if (native && !(blob && blob.type === 'image/webp')) native = false;
    const out = native ? blob : await wasmWebp(canvas, q);
    if (out.size <= MAX) return out;
  }
  throw new Error('could not encode a WebP under the size cap');
}

// Fallback encoder: libwebp compiled to WASM, served from /admin/assets and loaded on first use.
let wasmEncoder;
async function wasmWebp(canvas, q) {
  wasmEncoder ||= import('/admin/assets/webp_enc.js').then((m) => m.default({ noInitialRun: true, locateFile: (f) => `/admin/assets/${f}` }));
  const mod = await wasmEncoder;
  const px = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);
  const out = mod.encode(px.data, px.width, px.height, { quality: q * 100, target_size: 0, target_PSNR: 0, method: 4, sns_strength: 50, filter_strength: 60, filter_sharpness: 0, filter_type: 1, partitions: 0, segments: 4, pass: 1, show_compressed: 0, preprocessing: 0, autofilter: 0, partition_limit: 0, alpha_compression: 1, alpha_filtering: 1, alpha_quality: 100, lossless: 0, exact: 0, image_hint: 0, emulate_jpeg_size: 0, thread_level: 0, low_memory: 0, near_lossless: 100, use_delta_palette: 0, use_sharp_yuv: 0 });
  if (!out) throw new Error('WebP encoder failed');
  return new Blob([out], { type: 'image/webp' });
}

async function putCover(kind, slug, src) {
  const blob = await toWebp(src);
  const r = await fetch(`/admin/api/entries/${kind}/${slug}/cover`, { method: 'PUT', headers: { 'content-type': 'image/webp' }, body: blob });
  if (!r.ok) throw new Error(`cover upload ${r.status}`);
  return r.json();
}
"#;

const ADMIN_JS: &str = r#"
function search(ev) { ev.preventDefault(); return busy($('#search'), () => doSearch()); }
async function doSearch() {
  const kind = $('#kind').value, q = $('#q').value.trim();
  if (!q) return;
  msg('Searching…');
  const r = await fetch(`/admin/api/search?kind=${kind}&q=${encodeURIComponent(q)}`);
  if (!r.ok) { msg(`Search failed: ${r.status} ${await r.text()}`); return; }
  const items = await r.json();
  msg(items.length ? '' : 'No results.');
  const have = await owned(kind, items.map((c) => c.id));
  const ul = $('#results'); ul.replaceChildren();
  for (const c of items) {
    const li = document.createElement('li');
    if (c.thumb_url) {
      const img = document.createElement('img');
      img.src = c.thumb_url; img.width = 46; img.alt = '';
      li.append(img);
    }
    const label = document.createElement('span');
    label.textContent = ` ${c.title}${c.year ? ` (${c.year})` : ''}${c.creator ? ` · ${c.creator}` : ''} `;
    if (have[c.id]) {
      const a = document.createElement('a');
      a.href = `/admin/edit/${kind}/${have[c.id]}`; a.textContent = 'in catalogue';
      li.append(label, a);
    } else {
      const btn = document.createElement('button');
      btn.textContent = 'Add';
      btn.onclick = () => add(kind, c, btn);
      li.append(label, btn);
    }
    ul.append(li);
  }
}

// Ids already in the catalogue, as { id: slug }. A failed check just means no marks (the database still rejects duplicates).
async function owned(kind, ids) {
  if (!ids.length) return {};
  try {
    const r = await fetch(`/admin/api/owned?kind=${kind}&ids=${encodeURIComponent(ids.join(','))}`);
    return r.ok ? await r.json() : {};
  } catch { return {}; }
}

function defaults() {
  const status = $('#status').value;
  const today = new Date().toLocaleDateString('en-CA');
  return { status, consumed_at: $('#date').value || (status === 'consumed' ? today : null) };
}

async function create(body) {
  const r = await fetch('/admin/api/entries', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(`${r.status} ${(await r.text()).slice(0, 160)}`);
  return (await r.json()).slug;
}

async function add(kind, c, btn) {
  if (btn) btn.disabled = true;
  let slug;
  try {
    slug = await create({ kind, title: c.title, year: c.year, creator: c.creator, source: SOURCE[kind], external_id: c.id, ...defaults() });
  } catch (e) { msg(`Add failed: ${e.message}`); if (btn) btn.disabled = false; return; }
  if (c.cover_url) {
    try { await putCover(kind, slug, c.cover_url); }
    catch (e) { msg(`Added "${c.title}" but the cover failed: ${e.message}. Add one from its edit page.`); if (btn) btn.textContent = 'Added (no cover)'; return; }
  }
  if (btn) btn.textContent = 'Added ✓';
  msg(`Added "${c.title}". Public pages update right away here; other locations catch up within minutes.`);
}

$('#search').addEventListener('submit', search);

// Add by provider id (TMDB id, IMDb tt id, Open Library work id, IGDB id).
$('#byid').addEventListener('submit', async (ev) => {
  ev.preventDefault();
  const kind = $('#idkind').value, id = $('#extid').value.trim();
  msg('Looking up…');
  const r = await fetch(`/admin/api/lookup?kind=${kind}&id=${encodeURIComponent(id)}`);
  if (!r.ok) { msg(`Lookup failed: ${r.status} ${(await r.text()).slice(0, 160)}`); return; }
  const c = await r.json();
  const slug = (await owned(c.kind, [c.id]))[c.id];
  if (slug) { msg(`"${c.title}" is already in the catalogue: `, 'err'); $('#msg').append(Object.assign(document.createElement('a'), { href: `/admin/edit/${c.kind}/${slug}`, textContent: 'open it' })); return; }
  await add(c.kind, c, null);
});

// Manual entry (no provider), optional cover file.
$('#manual').addEventListener('submit', async (ev) => {
  ev.preventDefault();
  const f = ev.target, kind = f.elements.kind.value, title = f.elements.title.value.trim();
  const year = f.elements.year.value.trim();
  let slug;
  try { slug = await create({ kind, title, year: year ? Number(year) : null, creator: f.elements.creator.value.trim() || null, ...defaults() }); }
  catch (e) { msg(`Add failed: ${e.message}`); return; }
  const file = f.elements.cover.files[0];
  if (file) {
    try { await putCover(kind, slug, file); }
    catch (e) { msg(`Added "${title}" but the cover failed: ${e.message}`); return; }
  }
  msg(`Added "${title}". Public pages update right away here; other locations catch up within minutes.`);
  f.reset();
});
"#;

const EDIT_JS: &str = r#"
const form = $('#edit'); const { kind, slug } = form.dataset;
const val = (n) => form.elements[n].value.trim() || null;

form.addEventListener('submit', (ev) => { ev.preventDefault(); busy(form, save); });
async function save() {
  msg('Saving…');
  const rating = val('rating'), year = val('year');
  const r = await fetch(`/admin/api/entries/${kind}/${slug}`, {
    method: 'PUT', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ title: form.elements.title.value.trim(), status: form.elements.status.value,
      rating: rating && Number(rating), year: year && Number(year), consumed_at: val('consumed_at'), review: val('review'),
      source: val('external_id') && SOURCE[kind], external_id: val('external_id'), creator: val('creator') }),
  });
  msg(r.ok ? 'Saved ✓ (public pages update right away here; other locations catch up within minutes)' : `Failed: ${r.status} ${(await r.text()).slice(0, 120)}`);
}

async function setCover(src) {
  msg('Converting and uploading…');
  try {
    const { url } = await putCover(kind, slug, src);
    $('#coverph')?.remove();
    let img = $('#coverimg');
    if (!img) { img = document.createElement('img'); img.id = 'coverimg'; img.className = 'cover'; img.alt = ''; $('#coverbox').prepend(img); }
    img.src = url; msg('Cover updated ✓');
  } catch (e) { msg(`Cover failed: ${e.message}`); }
}

$('#coverfile').addEventListener('change', (ev) => { const file = ev.target.files[0]; if (file) setCover(file); });

// Cover from a link (the Worker relays the image because most hosts block direct reads).
$('#coverlink').addEventListener('submit', (ev) => { ev.preventDefault(); busy(ev.target, () => setCover($('#coverurl').value.trim())); });

// Identify: search the provider, pick the record, and it replaces the title, year, creator, provider id and cover.
$('#coversearch').addEventListener('submit', (ev) => { ev.preventDefault(); busy(ev.target, coverSearch); });
// A provider id (TMDB or IGDB number, IMDb tt id, Open Library OL…W) fetches that record directly. A bare number
// could also be a title ("1917"), so it searches as well and lists the record by id first.
const ID_LIKE = /^(tt\d+|\d+|OL\d+W)$/i;
async function coverSearch() {
  let q = $('#coverq').value.trim(); if (!q) return;
  const idLike = ID_LIKE.test(q), numeric = /^\d+$/.test(q);
  if (/^ol/i.test(q)) q = q.toUpperCase();
  const items = [];
  msg(idLike ? 'Looking up…' : 'Searching…');
  if (idLike) {
    const r = await fetch(`/admin/api/lookup?kind=${kind}&id=${encodeURIComponent(q)}`);
    if (r.ok) items.push({ ...(await r.json()), byId: true });
    else if (!numeric) { msg(`Lookup failed: ${r.status} ${(await r.text()).slice(0, 120)}`); return; }
  }
  if (!idLike || numeric) {
    const r = await fetch(`/admin/api/search?kind=${kind}&q=${encodeURIComponent(q)}`);
    if (!r.ok) { msg(`Search failed: ${r.status} ${(await r.text()).slice(0, 120)}`); return; }
    items.push(...(await r.json()));
  }
  msg(items.length ? '' : 'No results.');
  const ul = $('#coverresults'); ul.replaceChildren();
  for (const c of items) {
    const li = document.createElement('li');
    if (c.thumb_url) { const im = document.createElement('img'); im.src = c.thumb_url; im.width = 46; im.alt = ''; li.append(im); }
    const label = document.createElement('span'); label.textContent = ` ${c.byId ? `[id ${c.id}] ` : ''}${c.title}${c.year ? ` (${c.year})` : ''}${c.creator ? ` · ${c.creator}` : ''} `;
    const btn = document.createElement('button'); btn.type = 'button'; btn.textContent = 'Use this record';
    // An IMDb id can name a show while this entry is a movie (or the reverse): the kind of an entry never changes.
    if (c.kind && c.kind !== kind) { btn.disabled = true; label.textContent += `(that is a ${c.kind}, this entry is a ${kind})`; }
    btn.onclick = () => busy(li, () => identify(c));
    li.append(label, btn); ul.append(li);
  }
}

async function identify(c) {
  const f = form.elements;
  f.title.value = c.title;
  f.external_id.value = c.id;
  f.year.value = c.year || '';
  f.creator.value = c.creator || '';
  let coverNote = '';
  if (c.cover_url) {
    msg('Converting and uploading the cover…');
    try {
      const { url } = await putCover(kind, slug, c.cover_url);
      $('#coverph')?.remove();
      let img = $('#coverimg');
      if (!img) { img = document.createElement('img'); img.id = 'coverimg'; img.className = 'cover'; img.alt = ''; $('#coverbox').prepend(img); }
      img.src = url;
    } catch (e) { coverNote = ` (the cover failed: ${e.message}; keep the old one or add one by hand)`; }
  } else { coverNote = ' (this record has no cover; the current one is kept)'; }
  await save();
  const m = $('#msg'); if (m.classList.contains('ok')) msg(`Identified as "${c.title}" and saved ✓${coverNote}`, coverNote ? 'err' : 'ok');
}

const dlg = $('#confirm');
$('#askdel').onclick = () => dlg.showModal();
$('#cancel').onclick = () => dlg.close();
$('#dodel').onclick = async () => {
  msg('Deleting…');
  const r = await fetch(`/admin/api/entries/${kind}/${slug}`, { method: 'DELETE' });
  if (r.ok) location.href = '/admin'; else { dlg.close(); msg(`Delete failed: ${r.status}`); }
};
"#;

fn shell(title: &str, body: Markup, js: &str) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex";
                title { (title) }
                script { (PreEscaped(THEME_INIT)) }
                style { (PreEscaped(CSS)) }
                (PreEscaped(FAVICON_LINKS))
            }
            body {
                header.top {
                    nav.bar { a href="/" { "← Public site" } a href="/admin" { "Admin home" } a href="/admin/rate" { "Rate" } }
                    (theme_picker())
                }
                (body)
                script { (PreEscaped(THEME_JS)) }
                script { (PreEscaped(COMMON_JS.replace("__MAX__", &MAX_COVER_BYTES.to_string()))) (PreEscaped(js)) }
            }
        }
    }
}

pub fn page(entries: &[Entry], page: u32, more: bool, q: &str, missing: &str) -> Markup {
    let qs = |page: u32| {
        let mut s = format!("/admin?page={page}");
        if !q.is_empty() {
            s.push_str(&format!("&q={}", urlencoding_min(q)));
        }
        if !missing.is_empty() {
            s.push_str(&format!("&missing={missing}"));
        }
        s
    };
    let kinds = || html! {
        option value="movie" { "Movie" } option value="show" { "TV show" } option value="book" { "Book" } option value="game" { "Game" }
    };
    shell("catalogged admin", html! {
        h1 { "Add to catalogue" }
        div.row {
            label { "Status "
                select #status {
                    option value="wanted" { "wanted" }
                    option value="in_progress" { "in progress" }
                    option value="consumed" { "consumed" }
                }
            }
            label { "Date logged " input #date type="date" title="Defaults to today when status is consumed"; }
        }
        p { small { "Status and date apply to everything added below." } }
        form #search.row {
            select #kind { (kinds()) }
            input #q type="search" placeholder="Search by title…" required;
            button type="submit" { "Search" }
        }
        p #msg role="status" {}
        ul #results.plain {}
        details {
            summary { "Add by id" }
            form #byid.row {
                select #idkind { (kinds()) }
                input #extid placeholder="TMDB id, IMDb id (tt…), Open Library work id (OL…W), or IGDB id" size="48" required;
                button type="submit" { "Look up and add" }
            }
        }
        details {
            summary { "Add manually (no provider)" }
            form #manual {
                label { "Kind " select name="kind" { (kinds()) } }
                label { "Title " input name="title" required; }
                label { "Year " input name="year" type="number"; }
                label { "Author / director / developer (optional) " input name="creator"; }
                label { "Cover image (optional) " input name="cover" type="file" accept="image/*"; }
                button type="submit" { "Add" }
            }
        }
        h2 { "Catalogue" }
        form.row method="get" action="/admin" {
            input type="search" name="q" value=(q) placeholder="Filter by title…";
            select name="missing" aria-label="Show only entries missing" {
                option value="" selected[missing.is_empty()] { "all entries" }
                option value="any" selected[missing == "any"] { "missing an id or a cover" }
                option value="id" selected[missing == "id"] { "missing a provider id" }
                option value="cover" selected[missing == "cover"] { "missing a cover" }
            }
            button type="submit" { "Filter" }
        }
        ul.plain {
            @for e in entries {
                li {
                    a href={"/admin/edit/" (e.kind.as_str()) "/" (e.slug)} { (e.title) }
                    " · " (e.kind.as_str()) " · " (e.status.as_str())
                    @if e.external_id.as_deref().unwrap_or("").is_empty() { " · no id" }
                    @if e.cover_key.as_deref().unwrap_or("").is_empty() { " · no cover" }
                }
            }
        }
        p {
            @if page > 1 { a href=(qs(page - 1)) { "← newer" } }
            @if page > 1 && more { " · " }
            @if more { a href=(qs(page + 1)) { "older →" } }
        }
    }, ADMIN_JS)
}

fn creator_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => "Director",
        Kind::Show => "Creator",
        Kind::Book => "Author",
        Kind::Game => "Developer",
    }
}

fn provider_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie | Kind::Show => "TMDB",
        Kind::Book => "Open Library work",
        Kind::Game => "IGDB",
    }
}

pub fn edit_page(e: &Entry, cover_url: Option<String>) -> Markup {
    shell(&format!("Edit {}", e.title), html! {
        h1 { "Edit: " (e.title) }
        p.bar {
            a href={"/entry/" (e.kind.as_str()) "/" (e.slug)} { "View public page" }
            " · " (e.kind.as_str())
        }
        p #msg role="status" aria-live="polite" {}
        div.edit {
        div #coverbox {
            @if let Some(u) = &cover_url { img #coverimg.cover src=(u) alt=""; } @else { div #coverph.cover.ph {} }
            label { "Upload or replace cover " input #coverfile type="file" accept="image/*"; }
            details {
                summary { "Identify (search " (provider_name(e.kind)) " by title or id; replaces title, year, " (creator_label(e.kind).to_lowercase()) ", id and cover)" }
                form #coversearch.row {
                    input #coverq type="search" value=(e.title) required aria-label="Title or provider id";
                    button type="submit" { "Search" }
                }
                ul #coverresults.plain {}
            }
            details {
                summary { "Use a link to an image" }
                form #coverlink.row {
                    input #coverurl type="url" placeholder="https://…/poster.jpg" required;
                    button type="submit" { "Use link" }
                }
            }
        }
        form #edit data-kind=(e.kind.as_str()) data-slug=(e.slug) {
            div.fields {
                label.wide { "Title " input name="title" value=(e.title) required; }
                label { "Status "
                    select name="status" {
                        @for st in ["wanted", "in_progress", "consumed"] {
                            option value=(st) selected[st == e.status.as_str()] { (st) }
                        }
                    }
                }
                label { "Date logged " input name="consumed_at" type="date" value=(e.consumed_at.clone().unwrap_or_default()); }
                label { "Rating (1-10) " input name="rating" type="number" min="1" max="10" value=(e.rating.map(|r| r.to_string()).unwrap_or_default()); }
                label { "Year " input name="year" type="number" value=(e.year.map(|y| y.to_string()).unwrap_or_default()); }
                label.wide { (creator_label(e.kind)) " " input name="creator" value=(e.creator.clone().unwrap_or_default()) placeholder="optional"; }
                label.wide { (provider_name(e.kind)) " id " input name="external_id" value=(e.external_id.clone().unwrap_or_default()) placeholder="optional, e.g. a TMDB id"; }
                label.wide { "Review " textarea name="review" rows="8" { (e.review.clone().unwrap_or_default()) } }
            }
            div.row {
                button type="submit" { "Save" }
                button #askdel.danger type="button" { "Delete…" }
            }
        }
        }
        dialog #confirm {
            h2 { "Delete this entry?" }
            p { "“" (e.title) "” and its cover will be removed. This cannot be undone." }
            div.row {
                button #cancel type="button" { "Cancel" }
                button #dodel.danger type="button" { "Yes, delete" }
            }
        }
    }, EDIT_JS)
}

const RATE_CSS: &str = r#"
#ratebox{max-width:22rem;margin:1rem auto;text-align:center}
#card{background:var(--card);border:1px solid var(--line);border-radius:.8rem;padding:.8rem;box-shadow:0 4px 18px rgba(0,0,0,.15);touch-action:pan-y;user-select:none;transition:transform .2s ease,opacity .2s ease}
#card.out-left{transform:translateX(-120%) rotate(-12deg);opacity:0}
#card.out-right{transform:translateX(120%) rotate(12deg);opacity:0}
#card img,#card .ph{height:min(52vh,28rem);max-width:100%;aspect-ratio:2/3;object-fit:cover;border-radius:.5rem;display:block;margin:0 auto;background-color:var(--ph)}
#ratebox [hidden]{display:none}
#card h2{margin:.6rem 0 .2rem;font-size:1.2rem}
#card p{margin:.1rem 0;color:var(--muted);font-size:.9rem}
#faces{display:grid;grid-template-columns:repeat(5,1fr);gap:.4rem;margin:1rem 0}
#faces button{padding:.4rem 0;font-size:1.3rem;line-height:1.1}
#faces button small{display:block;font-size:.7rem;color:var(--muted)}
#ratebox .row{justify-content:center}
#rateinfo{color:var(--muted);font-size:.85rem}
"#;

const RATE_JS: &str = r#"
const box = $('#ratebox'), COVERS = box.dataset.covers, card = $('#card'), kindSel = $('#ratekind');
let queue = [], skipped = 0, done = 0, undoStack = [], loading = null, exhausted = false;
const seen = new Set();
const MONTHS = ['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'];
const logged = (d) => d ? (MONTHS[+d.slice(5, 7) - 1] || '') + ' ' + d.slice(0, 4) : 'undated';

async function fill() {
  if (exhausted || queue.length > 3) return;
  loading ||= (async () => {
    const u = new URLSearchParams({ offset: skipped });
    if (kindSel.value) u.set('kind', kindSel.value);
    const r = await fetch('/admin/api/unrated?' + u);
    if (!r.ok) throw new Error('loading failed (' + r.status + ')');
    const rows = await r.json();
    if (rows.length === 0) exhausted = true;
    for (const e of rows) if (!seen.has(e.id)) { seen.add(e.id); queue.push(e); }
  })().catch((e) => msg(e.message)).finally(() => { loading = null; });
  await loading;
}

function show() {
  const e = queue[0];
  card.className = '';
  $('#rateinfo').textContent = done + ' rated, ' + skipped + ' skipped this session';
  box.dataset.empty = e ? '' : 'yes';
  $('#done').hidden = !!e; card.hidden = !e; $('#faces').hidden = !e; $('#ratectl').hidden = !e;
  if (!e) return;
  card.dataset.kind = e.kind; card.dataset.slug = e.slug;
  const img = $('#cardimg');
  if (e.cover_key) { img.src = COVERS + e.cover_key; img.hidden = false; $('#cardph').hidden = true; }
  else { img.removeAttribute('src'); img.hidden = true; $('#cardph').hidden = false; }
  $('#cardtitle').textContent = e.title + (e.year ? ' (' + e.year + ')' : '');
  $('#cardmeta').textContent = [e.kind, e.creator].filter(Boolean).join(' · ');
  $('#cardlogged').textContent = 'logged ' + logged(e.consumed_at);
  const a = $('#cardedit'); a.href = '/admin/edit/' + e.kind + '/' + encodeURIComponent(e.slug);
  // Warm the next cover so the following card appears at once.
  if (queue[1] && queue[1].cover_key) new Image().src = COVERS + queue[1].cover_key;
}

async function advance(dir) {
  card.className = dir < 0 ? 'out-left' : 'out-right';
  await new Promise((r) => setTimeout(r, 180));
  queue.shift();
  if (queue.length <= 3) await fill();
  show();
}

async function putRating(e, rating) {
  const r = await fetch('/admin/api/entries/' + e.kind + '/' + encodeURIComponent(e.slug) + '/rating', {
    method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ rating }) });
  if (!r.ok) throw new Error('saving failed (' + r.status + ')');
}

let acting = false;
async function rate(n) {
  const e = queue[0]; if (!e || acting) return; acting = true;
  try {
    await putRating(e, n);
    done++; undoStack.push({ e, rated: n });
    msg('Rated "' + e.title + '" ' + n + '/10');
    await advance(1);
  } catch (err) { msg(err.message); } finally { acting = false; }
}

async function skip() {
  const e = queue[0]; if (!e || acting) return; acting = true;
  try { skipped++; undoStack.push({ e, rated: null }); await advance(-1); } finally { acting = false; }
}

async function undo() {
  const h = undoStack.pop(); if (!h || acting) return; acting = true;
  try {
    if (h.rated != null) { await putRating(h.e, null); done--; msg('Undid the rating for "' + h.e.title + '"'); }
    else skipped--;
    queue.unshift(h.e); show();
  } catch (err) { undoStack.push(h); msg(err.message); } finally { acting = false; }
}

for (const b of document.querySelectorAll('#faces button')) b.onclick = () => rate(+b.dataset.r);
$('#skip').onclick = skip; $('#undo').onclick = undo;
document.addEventListener('keydown', (ev) => {
  if (ev.target.closest('select,input,textarea') || ev.metaKey || ev.ctrlKey || ev.altKey) return;
  if (/^[0-9]$/.test(ev.key)) { ev.preventDefault(); rate(ev.key === '0' ? 10 : +ev.key); }
  else if (ev.key === 's' || ev.key === 'ArrowRight') { ev.preventDefault(); skip(); }
  else if (ev.key === 'u' || ev.key === 'Backspace') { ev.preventDefault(); undo(); }
});
// Swipe the card left to skip.
let x0 = null;
card.addEventListener('pointerdown', (ev) => { x0 = ev.clientX; });
card.addEventListener('pointermove', (ev) => { if (x0 != null && ev.clientX < x0) card.style.transform = 'translateX(' + (ev.clientX - x0) + 'px) rotate(' + (ev.clientX - x0) / 20 + 'deg)'; });
const release = (ev) => { if (x0 == null) return; const dx = ev.clientX - x0; x0 = null; card.style.transform = ''; if (dx < -80) skip(); };
card.addEventListener('pointerup', release); card.addEventListener('pointercancel', () => { x0 = null; card.style.transform = ''; });
kindSel.onchange = async () => { queue = []; skipped = 0; undoStack = []; exhausted = false; seen.clear(); await fill(); show(); };
fill().then(show);
"#;

/// The rating queue: one consumed, unrated entry at a time, newest logged first.
pub fn rate_page(covers_base: &str) -> Markup {
    shell("Rate · catalogged admin", html! {
        style { (PreEscaped(RATE_CSS)) }
        h1 { "Rate" }
        div.row {
            label { "Kind "
                select #ratekind {
                    option value="" { "All" } option value="movie" { "Movies" } option value="show" { "TV shows" } option value="game" { "Games" } option value="book" { "Books" }
                }
            }
            span #rateinfo {}
        }
        p #msg role="status" aria-live="polite" {}
        div #ratebox data-covers=(covers_base) {
            div #card hidden {
                img #cardimg alt="" hidden;
                div #cardph.ph hidden {}
                h2 #cardtitle {}
                p #cardmeta {}
                p #cardlogged {}
                p { a #cardedit { "Edit entry" } }
            }
            div #faces hidden {
                @for r in 1..=10u8 {
                    button type="button" data-r=(r) title={(r) "/10"} aria-label={"Rate " (r) " out of 10"} { (crate::public_ui::rating_emoji(r)) small { (r) } }
                }
            }
            div #ratectl.row hidden {
                button #undo type="button" title="U or Backspace" { "↶ Undo" }
                button #skip type="button" title="S, → or swipe left" { "Skip →" }
            }
            p #done hidden { "Nothing left to rate here." }
            p #ratehelp { small { "Keys: 1–9, 0 for 10 · S or → skips · U undoes" } }
        }
    }, RATE_JS)
}

/// Percent-encodes everything but unreserved characters (enough for a title filter in a query string).
fn urlencoding_min(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}
