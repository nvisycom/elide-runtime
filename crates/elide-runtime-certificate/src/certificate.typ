// A redaction certificate, typeset from `/certificate.json`.
//
// Every value arrives as data, already worded and formatted by the
// Rust side (`pdf.rs`), so nothing here is evaluated as markup: a
// file named `*bold*` prints as written. This file only lays out.
//
// Inter for text, JetBrains Mono for digests; greys for everything
// but the status, and amber only for a finding no rule matched.

#let d = json("/certificate.json")

#let ink = rgb("#282a30")
#let soft = rgb("#3c3f45")
#let muted = rgb("#6b6f76")
#let faint = rgb("#a3a6ad")
#let hairline = rgb("#ededef")
#let rail = rgb("#e2e3e6")
#let band = rgb("#f7f7f8")
#let amber = rgb("#a8590f")

#let small = 9pt

#set document(title: d.title, author: d.issuer)
#set text(font: "Inter", size: 9.75pt, fill: ink)
#set par(justify: false, leading: 0.6em, spacing: 0pt)
// Every gap below is set where it falls, so none adds to another.
#set block(spacing: 0pt)

// The space above each section.
#let section-gap = 24pt
#set page(
  paper: "a4",
  margin: (x: 48pt, top: 42pt, bottom: 66pt),
  footer-descent: 18pt,
  footer: context {
    set text(small, fill: muted)
    grid(
      columns: (1fr, auto),
      row-gutter: 4pt,
      [Issued by #d.issuer · #d.zone · Files in SHA-256],
      counter(page).display("1 / 1", both: true),
      grid.cell(colspan: 2)[Record in BLAKE3 #text(font: "JetBrains Mono", d.record)],
    )
  },
)

#let mono(value) = text(font: "JetBrains Mono", size: small, fill: soft, value)

// Icons, centred on the capitals of the text they sit in, without
// raising its line.
#let icon(svg, size: 10.5pt) = box(width: size, place(
  left + horizon,
  dy: -0.36em,
  image(bytes(svg), format: "svg", width: size),
))
#let svg(body) = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'>" + body + "</svg>"
#let complete = icon(svg(
  "<circle cx='8' cy='8' r='7' fill='#5e6ad2'/><path d='M5 8.2l2 2 4-4.2' fill='none' stroke='#fff' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'/>",
))
#let warning = icon(svg(
  "<circle cx='8' cy='8' r='7' fill='#d9822b'/><path d='M8 4.5v4' stroke='#fff' stroke-width='1.6' stroke-linecap='round'/><circle cx='8' cy='11.2' r='0.9' fill='#fff'/>",
))
#let superseded = icon(svg(
  "<circle cx='8' cy='8' r='7' fill='#a3a6ad'/><path d='M4.8 8h6.2M8.8 5.6L11.2 8l-2.4 2.4' fill='none' stroke='#fff' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'/>",
))
#let line-icon(path) = icon(svg(
  "<g fill='none' stroke='#6b6f76' stroke-width='1.4' stroke-linecap='round' stroke-linejoin='round'>" + path + "</g>",
))
#let hidden = line-icon(
  "<path d='M2.5 2.5l11 11M6.6 6.7a2 2 0 0 0 2.7 2.7M4.2 4.4C2.8 5.3 1.8 6.6 1.5 8c.8 3 3.5 5 6.5 5 1.3 0 2.5-.4 3.5-1M7 3.1c.3 0 .7-.1 1-.1 3 0 5.7 2 6.5 5-.2.8-.6 1.6-1.1 2.3'/>",
)
#let shown = line-icon(
  "<path d='M1.5 8c.8-3 3.5-5 6.5-5s5.7 2 6.5 5c-.8 3-3.5 5-6.5 5s-5.7-2-6.5-5z'/><circle cx='8' cy='8' r='2'/>",
)

// Sticky, so a heading never ends a page apart from what it heads.
#let heading(title, aside: none) = block(sticky: true, above: section-gap, below: 9pt, grid(
  columns: (1fr, auto),
  text(weight: "medium", fill: muted, title), aside,
))

// The header: where the certificate comes from, the file, and the
// QR code to verify it.
#grid(
  columns: (1fr, auto),
  column-gutter: 18pt,
  align: horizon,
  stack(
    spacing: 9pt,
    {
      set text(small, fill: muted)
      let crumb = text(fill: faint)[ › ]
      if d.logo != none {
        box(baseline: 25%, clip: true, radius: 3.5pt, image(d.logo, width: 13.5pt, height: 13.5pt))
        h(6pt)
      }
      text(fill: ink, weight: "medium", d.issuer)
      if d.reference != none [#crumb Certificates #crumb #text(font: "JetBrains Mono", d.reference)]
    },
    text(19.5pt, weight: "semibold", tracking: -0.02em, d.file),
  ),
  if d.qr { image("/qr.svg", width: 45pt) },
)

// The status and the facts beside it.
#v(18pt)
#let fact(label, value) = stack(spacing: 7.5pt, text(small, fill: muted, label), value)
#grid(
  columns: (1fr, 1.1fr, 1.4fr, 1.2fr),
  column-gutter: 12pt,
  fact("Status", text(weight: "medium", if d.status == "superseded" [
    #superseded #h(1pt) Superseded
  ] else if d.status == "needs_review" [#warning #h(1pt) Needs review] else [#complete #h(1pt) Complete])),
  ..d.facts.map(f => fact(f.label, f.value)),
)
// Nothing else on the page says why a release was superseded.
#if d.status == "superseded" {
  v(10pt)
  text(small, fill: muted)[A later approved redaction of this document replaces this one.]
}

// The files, by digest.
#v(15pt)
#line(length: 100%, stroke: 0.75pt + hairline)
#v(10.5pt)
#grid(
  columns: (auto, 1fr),
  row-gutter: 7.5pt,
  ..d.hashes.map(h => (text(fill: muted, h.label), align(right, mono(h.value)))).flatten(),
)
#v(10pt)
#text(small, fill: muted)[The original's digest is sealed with a salt the issuer keeps; it can be checked only with that salt.]

// The activity: a date column showing each day once, the time, and
// one rail joining the events' dots.
#let activity(events) = layout(size => {
  let n = events.len()
  let gap = 6pt
  let rail-w = 10.5pt
  let day-w = calc.max(0pt, ..events.map(e => measure(text(small, e.day)).width))
  let time-w = calc.max(0pt, ..events.map(e => measure(text(small, e.time)).width))
  let text-w = size.width - day-w - time-w - rail-w - 3 * gap
  // The middle of the first line, where a dot sits.
  let dot-y = 3.6pt
  for (i, e) in events.enumerate() {
    let body = [#text(weight: "medium", e.who) #text(fill: muted, e.what)]
    let last = i == n - 1
    let h = measure(block(width: text-w, body)).height + if last { 0pt } else { 9pt }
    let top = if i == 0 { dot-y } else { 0pt }
    let bottom = if last { dot-y } else { h }
    block(spacing: 0pt, breakable: false, grid(
      columns: (day-w, time-w, rail-w, text-w),
      column-gutter: gap,
      pad(top: 0.55pt, text(small, fill: muted, e.day)),
      pad(top: 0.55pt, text(small, fill: muted, number-width: "tabular", e.time)),
      box(width: rail-w, height: h, {
        if bottom > top {
          place(dx: rail-w / 2, dy: top, line(end: (0pt, bottom - top), stroke: 0.75pt + rail))
        }
        place(dx: rail-w / 2 - 3pt, dy: dot-y - 3pt, circle(
          radius: 3pt,
          fill: if last { ink } else { rgb("#b8bbc2") },
          stroke: 1.5pt + white,
        ))
      }),
      body,
    ))
  }
})

#heading("Activity")
#activity(d.activity)

// The findings, counted by label; each one is at the verify link.
#heading(
  "Findings",
  aside: if d.verify != none { text(small, link(d.verify.url, text(fill: rgb("#5e6ad2"), d.verify.text))) },
)
#let group(glyph, name, g) = (
  table.cell(colspan: 3, fill: band, inset: (x: 7.5pt, y: 6.75pt), text(small, weight: "medium")[
    #glyph #h(2pt) #name #h(2pt) #text(fill: muted, weight: "regular", str(g.total))
  ]),
  ..g
    .rows
    .map(r => (
      [#box(width: 16.5pt, if r.flag { warning })#text(weight: "medium", r.label)],
      align(right, text(number-width: "tabular", str(r.count))),
      align(right, text(fill: if r.flag { amber } else { muted }, r.note)),
    ))
    .flatten(),
)
// Groups of rows under one table, each led by its band.
#let groups(..gs) = table(
  columns: (1fr, 36pt, 1.4fr),
  inset: (x: 7.5pt, y: 7.5pt),
  align: horizon,
  stroke: (_, y) => (
    top: if y == 0 { 0.75pt + hairline },
    bottom: 0.75pt + hairline,
  ),
  ..gs.pos().flatten(),
)
#if d.withheld.total + d.visible.total == 0 {
  text(fill: muted)[Nothing found.]
} else {
  groups(
    if d.withheld.total > 0 { group(hidden, "Withheld", d.withheld) } else { () },
    if d.visible.total > 0 { group(shown, "Visible", d.visible) } else { () },
  )
}

// Hidden content, counted by class: what the redacted file no longer
// shows, and what it keeps.
#if d.removed.total + d.kept.total > 0 {
  heading("Hidden content")
  groups(
    if d.removed.total > 0 { group(hidden, "Removed", d.removed) } else { () },
    if d.kept.total > 0 { group(shown, "Kept", d.kept) } else { () },
  )
}
