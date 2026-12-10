# Lumen Faces brand guide

For designers and developers building the landing page (a separate Astro repo), social posts, slides and any other material. It extends the real design tokens of the app (`ui/src/styles.css`); it does not replace them. When the app and this guide disagree, the app wins and this file should be fixed.

Contents: [1 Essence](#1-essence) · [2 Voice and tone](#2-voice-and-tone) · [3 Visual identity](#3-visual-identity) · [4 Logo](#4-logo) · [5 Imagery and illustration](#5-imagery-and-illustration) · [6 Landing-page brief](#6-landing-page-brief) · [7 Tokens: CSS and Tailwind](#7-tokens-css-and-tailwind)

Asset files live in [`docs/assets/`](assets/):

| File | Use |
|---|---|
| `banner.svg` (1280x400) | README banner |
| `social-preview.svg` / `.png` (1280x640) | GitHub social preview, link cards. The PNG is a render of the SVG |
| `logo-mark.svg`, `logo-mark-dark.svg`, `logo-mark-mono.svg` | Symbol only (square) |
| `logo.svg`, `logo-dark.svg`, `logo-mono.svg` | Symbol plus wordmark (horizontal) |

---

## 1. Essence

**Positioning (one line).** Lumen Faces finds everyone in your event photos, privately, on your own PC.

**Mission.** Let a camp, a youth group or any small organization give each family the photos of their own child, without handing the photos or the faces to anybody else.

**Three pillars**

| Pillar | What it means | Proof we can point to (from [ABOUT.md](ABOUT.md)) |
|---|---|---|
| **Privacy** | Everything happens on the organizer's computer. | Offline by default, no accounts, no cloud, no analytics. The window blocks external connections; the only connection is an optional, consent-based update check that sends no photos or personal data. Models come pretrained; there is no training code. |
| **Care for people and families** | Faces are sensitive. A person, not the program, has the last word on doubtful matches. | Human review of doubtful cases; written consent is part of the recommended workflow; the face data can be deleted. |
| **Simplicity** | Volunteers with no technical background can use it. | Three steps (People, Photos, Results) plus sharing; no jargon. |

**Personality.** Warm, steady, plain-spoken. Like a careful volunteer who has done this before: patient, a little proud of the craft, never salesy. It is the light on the table at the end of a camp, not a security system. "Lumen" means light: we use light to mean *clarity and care*, never to mean *scanning*.

**Honesty rule.** We say what is verified and what is not. The guides already do this (for example, they say that closed Microsoft components cannot be audited, and that matching can make mistakes). The brand never promises "100% accurate", "totally anonymous" or "guaranteed safe".

---

## 2. Voice and tone

### 2.1 Rules

1. **Plain words first.** Write for a volunteer, a parent or a grandparent. Say "find a person in photos", not "run face recognition inference". If a technical word is needed (for example "embedding"), explain it in the same sentence.
2. **Warm, not cute.** Friendly and calm. No exclamation marks in running text, no emoji in the product or the site, no jokes about privacy.
3. **Name the person, not the data.** "Each family gets their own photos", not "subjects are matched to identities".
4. **Say what it does and what it does not do.** Pair every promise with its limit when the limit matters.
5. **Never use surveillance vocabulary.** Avoid: *scan, track, monitor, surveil, identify people, subjects, targets, biometric database, harvest, profile*. Prefer: *find, sort, group, share, review, enroll, reference photos, consent*. (The word "biometric" appears only in the legal context, where it is accurate and required.)
6. **Spanish is primary.** Use neutral Spanish (no regional slang) and the formal "usted", as the guides do. Colombian usage for hardware: "computador". English is the secondary language and follows the same warmth.
7. **Consent is part of the story.** Mention written consent when talking about real events; never imply the app removes the organizer's duty to ask.

### 2.2 Do and don't

| Do | Don't |
|---|---|
| EN: "Find everyone in your event photos. Privately, on your own PC." | "Next-generation AI facial recognition for mass photo tagging." |
| ES: "Encuentre a cada persona en las fotos de su evento. En privado, en su propio computador." | "Reconocimiento facial con inteligencia artificial de última generación." |
| EN: "Doubtful matches go to a person to check." | "Our AI is highly accurate." |
| ES: "Los casos dudosos los revisa una persona." | "Nuestra IA casi nunca se equivoca." |
| EN: "Your photos never leave your computer." (and link to the guide for the limits) | "Military-grade, unbreakable privacy." |
| ES: "Sus fotos no salen de su computador." | "Privacidad total garantizada." |
| EN: "Each family receives only their own photos." | "Track every child across the whole event." |
| ES: "Cada familia recibe solo sus propias fotos." | "Rastree a cada niño durante todo el evento." |
| EN: "Delete the face data when the event ends." | "We keep your data safe." (we do not keep it at all) |
| ES: "Borre los datos de las caras al terminar el evento." | "Guardamos sus datos de forma segura." |

### 2.3 Approved taglines

| Use | English | Spanish |
|---|---|---|
| **Primary** | Find everyone in your event photos. Privately, on your own PC. | Encuentre a cada persona en las fotos de su evento. En privado, en su propio computador. |
| Short | Sort event photos by person. Offline. | Las fotos de su evento, ordenadas por persona. Sin conexión. |
| Family angle | Every family gets their own photos. | Cada familia recibe sus propias fotos. |
| Privacy angle | Your photos stay on your computer. | Sus fotos se quedan en su computador. |

### 2.4 Short descriptions

**10 words**

- EN: Sort event photos by person, offline, free and open source.
- ES: Fotos del evento ordenadas por persona, sin conexión y gratis.

**25 words**

- EN: Lumen Faces for Windows finds each person in your event photos and prepares one folder, collage or zip per person. Offline, free and open source.
- ES: Lumen Faces encuentra a cada persona en las fotos de su evento y prepara una carpeta por persona. Sin conexión, gratis y de código abierto.

**60 words**

- EN: Lumen Faces is a free, open-source program for Windows. Load a few reference photos of each participant and it finds that person in all your event photos. Any doubtful match goes to a quick human review. Then it prepares one folder, collage or zip per person. Everything happens on your own Windows computer, offline, with no accounts and no cloud.
- ES: Lumen Faces es un programa gratuito y de código abierto para Windows. Cargue algunas fotos de referencia de cada participante y el programa lo busca en todas las fotos del evento. Los casos dudosos pasan por una revisión humana rápida. Luego prepara una carpeta, un collage o un zip por persona. Todo ocurre en su computador, sin conexión ni cuentas.

### 2.5 Privacy promise block

Reuse this block as is (site, README, flyers). Every statement is backed by [ABOUT.md](ABOUT.md) section 3, 4 or 8. Keep the link to the guide next to it, because the guide also lists the limits.

**English**

> **Our privacy promise**
> 1. **It works offline.** No accounts, no cloud, no analytics. The program's window blocks connections to outside sites, and your photos and faces stay on your computer. The only connection it can make is an optional check for new versions, only if you agree: it reads the latest version number from GitHub and sends no photos or personal data. You can turn it off in Settings.
> 2. **Your photos never train an AI.** The recognition models come already trained, and the program has no code to train or change them.
> 3. **A person checks the doubtful cases.** Only clear matches and matches a person confirmed are exported.
> 4. **Your originals are never changed.** The program only reads your photos. Each person gets copies or links.
>
> Read the plain-language guide, including what we cannot guarantee: [About Lumen Faces](ABOUT.md).

**Spanish**

> **Nuestra promesa de privacidad**
> 1. **Funciona sin conexión.** Sin cuentas, sin nube, sin analítica. La ventana del programa bloquea las conexiones a sitios externos, y sus fotos y caras se quedan en su computador. La única conexión que puede hacer es una búsqueda opcional de nuevas versiones, solo si usted lo acepta: lee de GitHub el número de la última versión y no envía fotos ni datos personales. Puede desactivarla en Configuración.
> 2. **Sus fotos nunca entrenan una IA.** Los modelos de reconocimiento ya vienen entrenados, y el programa no tiene código para entrenarlos ni modificarlos.
> 3. **Una persona revisa los casos dudosos.** Solo se exportan las coincidencias claras y las que una persona confirmó.
> 4. **Sus fotos originales no se modifican.** El programa solo las lee. Cada persona recibe copias o enlaces.
>
> Lea la guía en lenguaje sencillo, con lo que no podemos garantizar: [Acerca de Lumen Faces](ACERCA-DE.md).

**Claims we must not make**, because the guides say they are not verified: that closed Microsoft components (`DirectML.dll`, WebView2) never send data (we only say our code does not, and that they cannot be audited); that recognition is accurate (the thresholds are not calibrated on a large set); that the project folder is encrypted (it is not); anything about the legal compliance of a specific organization.

---

## 3. Visual identity

### 3.1 Principle

The app already defines the identity: **warm paper, one deep teal for the action, a touch of gold as the glow**. The brand keeps those exact values. The only additions are the colors needed for marketing surfaces (a deep teal "night" for hero areas and a few gold shades). Teal carries meaning and actions; gold is light, used for emphasis and decoration.

### 3.2 Palette

All ratios below were **computed** with the WCAG 2.x relative-luminance formula, not estimated. Text pairs listed as used must reach 4.5:1 (AA, normal text). Non-text pairs (borders, graphics) need 3:1.

**App tokens (unchanged, from `ui/src/styles.css`)**

| Token | Light | Dark | Role |
|---|---|---|---|
| `bg` | `#faf6ef` | `#181512` | Page background (warm paper / warm night) |
| `surface` | `#ffffff` | `#221e1a` | Cards, dialogs |
| `sunken` | `#f3ede2` | `#2b2620` | Inset areas |
| `border` | `#ddd3c3` | `#4a4237` | Decorative dividers |
| `border-strong` | `#8c7f6c` | `#8f8472` | Input and control outlines |
| `ink` | `#26211b` | `#f2ebdf` | Body text |
| `ink-muted` | `#5e5547` | `#bdb2a0` | Secondary text |
| `primary` | `#0e5e5b` | `#5fc7c0` | Actions, links, brand teal |
| `primary-hover` | `#0a4a47` | `#7ad6d0` | Hover |
| `on-primary` | `#ffffff` | `#06201f` | Text on `primary` |
| `primary-soft` | `#ddf0ee` | `#17393a` | Tinted panels |
| `on-primary-soft` | `#0a4543` | `#bdebe7` | Text on `primary-soft` |
| `glow` | `#f4b942` | `#f4b942` | Gold light. Decorative only |
| `success` / `success-soft` / `success-ink` | `#2b6b3c` / `#e3f1e5` / `#1e5030` | `#7fcb8f` / `#1e3324` / `#bde6c6` | Confirmations |
| `warn-soft` / `warn-ink` | `#fff1d2` / `#6e4300` | `#4a3612` / `#f3d18b` | Cautions |
| `danger` / `danger-soft` / `danger-ink` | `#a12a2a` / `#fbe6e3` / `#8c1f1f` | `#f08a82` / `#3c1d1b` / `#f7b7b0` | Errors, destructive actions |

**Brand additions (new, marketing surfaces only)**

| Token | Hex | Role |
|---|---|---|
| `night` | `#0b2f2e` | Deep teal hero and banner background |
| `night-deep` | `#06201f` | Gradient end of `night` |
| `mist` | `#bfe3df` | Secondary text on `night` |
| `glow-soft` | `#fde7b0` | Light gold for sparkles and rays on `night` |
| `glow-deep` | `#8a5a00` | The only gold allowed as text on light backgrounds |

**Computed contrast ratios** (all text pairs below pass AA; most pass AAA 7:1)

| Pair | Foreground / background | Ratio |
|---|---|---|
| Body text, light | `ink` `#26211b` on `bg` `#faf6ef` | 14.82:1 |
| Body text on cards, light | `ink` on `surface` `#ffffff` | 15.96:1 |
| Secondary text, light | `ink-muted` `#5e5547` on `bg` | 6.80:1 |
| Secondary text on sunken, light | `ink-muted` on `sunken` `#f3ede2` | 6.29:1 |
| Links and teal text, light | `primary` `#0e5e5b` on `bg` | 7.04:1 |
| Teal text on cards, light | `primary` on `surface` | 7.58:1 |
| Primary button, light | `on-primary` `#ffffff` on `primary` | 7.58:1 |
| Primary button hover, light | `#ffffff` on `primary-hover` `#0a4a47` | 10.08:1 |
| Soft teal panel, light | `on-primary-soft` `#0a4543` on `primary-soft` `#ddf0ee` | 9.14:1 |
| Error text, light | `danger` `#a12a2a` on `bg` | 6.77:1 |
| Error panel, light | `danger-ink` `#8c1f1f` on `danger-soft` `#fbe6e3` | 7.52:1 |
| Caution panel, light | `warn-ink` `#6e4300` on `warn-soft` `#fff1d2` | 7.61:1 |
| Success text, light | `success` `#2b6b3c` on `bg` | 5.96:1 |
| Gold text on light (`glow-deep`) | `#8a5a00` on `bg` | 5.50:1 |
| Dark button text on gold | `ink` `#26211b` on `glow` `#f4b942` | 9.02:1 |
| Body text, dark | `ink` `#f2ebdf` on `bg` `#181512` | 15.35:1 |
| Body text on cards, dark | `ink` on `surface` `#221e1a` | 13.97:1 |
| Secondary text, dark | `ink-muted` `#bdb2a0` on `bg` | 8.69:1 |
| Secondary text on cards, dark | `ink-muted` on `surface` | 7.91:1 |
| Teal text, dark | `primary` `#5fc7c0` on `bg` | 9.02:1 |
| Primary button, dark | `on-primary` `#06201f` on `primary` `#5fc7c0` | 8.44:1 |
| Soft teal panel, dark | `on-primary-soft` `#bdebe7` on `primary-soft` `#17393a` | 9.63:1 |
| Error text, dark | `danger` `#f08a82` on `bg` | 7.50:1 |
| Gold on dark | `glow` `#f4b942` on `bg` | 10.27:1 |
| Hero title on `night` | `ink` (dark value) `#f2ebdf` on `night` `#0b2f2e` | 12.14:1 |
| Hero secondary on `night` | `mist` `#bfe3df` on `night` | 10.46:1 |
| Teal on `night` | `primary` (dark value) `#5fc7c0` on `night` | 7.13:1 |
| Gold on `night` | `glow` `#f4b942` on `night` | 8.13:1 |
| Button on gold, `night` text | `night` `#0b2f2e` on `glow` `#f4b942` | 8.13:1 |
| Light gold on `night` | `glow-soft` `#fde7b0` on `night` | 11.80:1 |
| Chip text on `night` chip `#123f3d` | `#f2ebdf` on `#123f3d` | 9.82:1 |

**Non-text pairs**

| Pair | Ratio | Note |
|---|---|---|
| `border-strong` on `bg`, light | 3.63:1 | Passes 3:1 for control outlines |
| `border-strong` on `bg`, dark | 4.95:1 | Passes |
| `glow` on `bg`, light | 1.64:1 | **Fails.** Gold is decoration on light backgrounds, never a boundary, icon or text |

**Rules.** Gold (`glow`) never carries text or meaning by itself on a light background; use `glow-deep` for gold text there, and `ink` text on gold fills. Never put `primary` (light value) text on `night`; use the dark value. Do not invent new pairs without computing them.

### 3.3 Typography

| Role | Font | License | Notes |
|---|---|---|---|
| Body and UI | **Atkinson Hyperlegible Next** (400, 600, 700) | SIL OFL 1.1 | Same as the app. Designed for legibility, which suits the audience. Self-host it |
| Display (headlines on the site and materials) | **Fraunces** (variable; use weights 600-700, "soft" optical settings) | SIL OFL 1.1 | A warm, slightly playful serif that echoes "paper and light". Use only for hero and section titles, never for UI or long text |

Self-hosting is required, not optional: the site must not call Google Fonts or any CDN (see [6.6](#66-the-site-must-stay-private)). Download the font files from the projects' repositories and serve them from the site.

Fallback stacks:

```css
--font-body: "Atkinson Hyperlegible Next", "Segoe UI", system-ui, sans-serif;
--font-heading: "Fraunces", Georgia, "Times New Roman", serif;
```

If Fraunces is dropped (weight budget, simplicity), headlines simply use Atkinson 700; the brand still works.

**Type scale** (the app uses 16 px as the minimum; keep that on the site)

| Step | Size | Line height | Use |
|---|---|---|---|
| `display` | 3.5rem (56 px), 2.5rem on mobile | 1.1 | Hero title |
| `3xl` | 2.5rem (40 px) | 1.15 | Page titles (app value) |
| `2xl` | 2rem (32 px) | 1.2 | Section titles (app value) |
| `xl` | 1.5rem (24 px) | 1.3 | Sub-sections (app value) |
| `lg` | 1.25rem (20 px) | 1.5 | Lead paragraph (app value) |
| `base` | 1.0625rem (17 px) | 1.6 | Body (app value) |
| `sm` | 1rem (16 px) | 1.5 | Captions, chips. Nothing smaller |

Headlines use balanced wrapping (`text-wrap: balance`) and paragraphs `text-wrap: pretty`, as in the app. Keep lines to about 65 characters.

### 3.4 Spacing, radius, shadow

- **Spacing:** 4 px base unit, with sections spaced in multiples of 8 (64-96 px between landing sections on desktop, 48 px on mobile). Generous whitespace: the product is calm.
- **Radius:** `sm` 0.5rem (8 px) for inputs and small chips, `md` 0.75rem (12 px) for buttons and cards, `lg` 1.25rem (20 px) for large panels and the hero card. Pills (chips) are fully rounded. Do not mix sharp corners in.
- **Shadow:** one soft, warm card shadow only: `0 1px 2px rgb(60 40 10 / 0.06), 0 6px 20px -8px rgb(60 40 10 / 0.12)` (light) and the black equivalent in dark. No hard or colored shadows. A faint gold glow from the top of the page (as in the app body) is the only decoration; do not stack gradients.
- **Focus:** a 3 px `primary` outline with 3 px offset on every interactive element. It is part of the brand: keyboard users are first-class.

### 3.5 Motion

Calm and quick: **150 to 240 ms**, ease-out (`cubic-bezier(0.22, 1, 0.36, 1)` for things entering, `cubic-bezier(0.4, 0, 1, 1)` for things leaving, exits shorter than entrances). Animate only `transform` and `opacity`. Motion explains a change (something appeared, something finished); it never decorates. Everything must be neutralized under `prefers-reduced-motion: reduce`. The hero may slowly breathe the glow, but only if it stops under reduced motion.

### 3.6 Light and dark

Both are first-class and follow `prefers-color-scheme`, exactly as the app. The banner and social preview use the dark `night` panel on purpose, so they read on any GitHub theme.

---

## 4. Logo

### 4.1 Concept

The symbol is a **camera aperture that is also a lamp**: a teal ring with six fine iris blades closing in on a warm gold core. "Lumen" is the gold light at the center; the iris says "photos" and "focus", and the ring says "contained, kept in". There is no face, eye or person in it.

It extends the current app icon (`src-tauri/icons`, a gold orb in a dark ring): same idea (a gold light inside a ring), but the ring becomes the app's teal, and the iris blades are added so it reads as photography. The app icon is not changed by this guide; replacing it with this symbol is a suggested follow-up.

### 4.2 Files

| File | When |
|---|---|
| `logo-mark.svg` | Symbol on light backgrounds (avatars, favicon source, app tile) |
| `logo-mark-dark.svg` | Symbol on dark backgrounds (`bg` dark, `night`) |
| `logo-mark-mono.svg` | One color (`ink`), for stamps, engraving, one-color print |
| `logo.svg` | Symbol plus wordmark, on light |
| `logo-dark.svg` | Symbol plus wordmark, on dark |
| `logo-mono.svg` | Symbol plus wordmark, one color |

The wordmark in the SVGs is live text using the system stack (Segoe UI first), so that the files have no external dependency. Before print or a final site build, convert the wordmark to outlines (or set it in Fraunces 700) so it does not depend on the viewer's fonts.

### 4.3 Clear space and minimum size

- **Clear space:** keep a margin of at least **one core diameter** (about one third of the symbol's width) on every side. Nothing enters it: no text, no edges, no other logos.
- **Minimum size:** symbol alone **16 px** (the thin blades fade into the ring at this size, which is fine: ring plus gold core still reads). Symbol plus wordmark **24 px tall** (about 120 px wide). Below 24 px tall use the symbol alone.
- **Favicon:** use the symbol on a transparent background; a dark-mode variant is `logo-mark-dark.svg`.
- **Large:** the symbol is vector and holds up to 512 px and beyond; at large sizes the gold core keeps its soft radial gradient.

### 4.4 Misuse

Do not:

- Stretch, squash, rotate or skew it.
- Recolor it outside the variants (for example a purple ring, or a gold ring).
- Put the light-background logo on a dark or busy photo (use the dark variant).
- Add drop shadows, outlines, glows or 3D effects.
- Rebuild the wordmark in another typeface, or change the spacing between "Lumen" and "Faces".
- Place a face, eye, fingerprint or camera icon inside or next to it.
- Use the gold core on its own as the logo, or crop the ring.
- Use the dark variant on a light background, or the reverse.

---

## 5. Imagery and illustration

**No real faces, ever.** Not stock photos of smiling children, not screenshots of real events, not blurred faces, not "realistic" avatars. The product handles sensitive images and the brand does not use them. This also keeps the site free of consent questions.

**What we use instead**

- **Abstract light:** soft radial glows, thin rays, an aperture, constellations of small dots joined by hairlines (the banner is the reference). Teal and gold on `night` or on warm paper.
- **Abstract placeholders for people and photos:** circles and rounded shapes, never anatomy. A "person" is a filled circle (head) over a half-circle (shoulders) in `primary-soft` or `sunken`, with no features. A "photo" is a rounded rectangle.
- **Real UI:** screenshots of the app are welcome, **only with the test data in the repository's fixtures or placeholder images**, never real people. Check each screenshot for names and thumbnails.

**Showing a photo grid.** Build it from placeholders: a 4 x 3 grid of rounded rectangles (radius `md`) in `primary-soft` / `sunken`, each containing one or two abstract person shapes of different tints. Highlight one person by giving their shape a gold ring (`glow`) and a `primary` check mark; the other tiles dim to 60 percent. That reads as "found this person in every photo" with no faces.

**Icon style.** Line icons, 2 px stroke at 24 px, rounded caps and joins, `primary` or `ink` color, one optional gold accent dot. Simple metaphors: a folder, a zip, a check, a lock, a plug with a slash (offline), a trash can (delete data). Avoid eyes, cameras with lenses that look like eyes, fingerprints, radar, targets, crosshairs and scan lines: they all say "surveillance".

**Illustrations** are flat shapes with the card shadow, never glossy. Photos and video: none on the site.

---

## 6. Landing-page brief

A single, fast, static page (Astro), Spanish by default with an English version. Primary audience: an organizer or volunteer. Secondary: a parent who wants to know what happens with their child's photos.

### 6.1 Section order

1. Hero
2. How it works, in 3 steps
3. Privacy promise
4. FAQ
5. Download
6. Open source and license

Navigation: only a logo, language switch (ES / EN) and a "Download" button. Footer: license, link to the repository, link to the plain-language guide.

### 6.2 Primary CTA

**ES:** Descargar para Windows. **EN:** Download for Windows. The button is the `primary` button, one per screen at most; it links to the latest release page of the repository (`https://github.com/Shuh3n/lumen-faces/releases/latest`). Secondary action, as a text link: "Leer la guía en lenguaje sencillo" / "Read the plain-language guide" (pointing to ACERCA-DE / ABOUT).

### 6.3 Copy

All claims come from [ABOUT.md](ABOUT.md) / [ACERCA-DE.md](ACERCA-DE.md) or from the README (marked "README").

#### 1. Hero

| | ES | EN |
|---|---|---|
| Title | Encuentre a cada persona en las fotos de su evento. | Find everyone in your event photos. |
| Subtitle | En privado, en su propio computador. Sin cuentas, sin nube, gratis y de código abierto. | Privately, on your own PC. No accounts, no cloud, free and open source. |
| CTA | Descargar para Windows | Download for Windows |
| Note under CTA | Para Windows 10 y 11. | For Windows 10 and 11. |
| Chips | Sin conexión · Sin entrenar IA · Código abierto | Offline by default · No AI training · Open source |

Visual: the aperture on `night` (see `banner.svg`), or the abstract photo grid on warm paper.

#### 2. How it works, in 3 steps

| | ES | EN |
|---|---|---|
| Section title | Tres pasos, sin tecnicismos | Three steps, no jargon |
| Step 1 | **Personas.** Cargue unas pocas fotos de referencia de cada participante, con su autorización. | **People.** Load a few reference photos of each participant, with their consent. |
| Step 2 | **Fotos.** Elija las carpetas con las fotos del evento. El programa busca a cada persona; si cierra el programa, continúa donde quedó. | **Photos.** Choose the folders with the event photos. The program looks for each person; if you close it, it picks up where it left off. |
| Step 3 | **Resultados.** Una persona revisa los casos dudosos. Después, exporte una carpeta, un collage o un zip por persona. | **Results.** A person checks the doubtful cases. Then export one folder, collage or zip per person. |
| Footnote | Una foto con varias personas se exporta a la carpeta de cada una. | A photo with several people is exported to each of their folders. |

#### 3. Privacy promise

Use the block from [section 2.5](#25-privacy-promise-block) verbatim, in the visitor's language, on a `primary-soft` panel. Add the link "Qué podemos y qué no podemos garantizar" / "What we can and cannot guarantee" to the guide's section 4.1.

#### 4. FAQ

Use the questions already answered in the guides, as accordions (native `<details>`, motion-safe). Suggested set, text taken from section 8 of the guides:

| ES | EN |
|---|---|
| ¿Suben mi cara a internet? | Do you upload my face to the internet? |
| ¿Entrenan una IA con mis fotos? | Do you train an AI with my photos? |
| ¿Se modifican las fotos originales? | Are the original photos modified? |
| ¿Se equivoca el programa? | Can the program make mistakes? |
| ¿Mis hijos menores pueden participar? | Can my minor children take part? |
| ¿Qué pasa con los datos cuando termina el evento? | What happens to the data when the event ends? |
| ¿Cómo pido que borren mis datos? | How do I ask for my data to be deleted? |

Short answers: ES "No. El programa no tiene ninguna función que envíe fotos o datos por internet, y su ventana tiene bloqueadas las conexiones externas. La única conexión es una búsqueda opcional de nuevas versiones, que no envía nada sobre usted." / EN "No. The program has no feature that sends photos or data over the internet, and its window blocks external connections. The only connection is an optional check for new versions, which sends nothing about you." The rest are copied from the guides; link each to the full answer.

#### 5. Download

| | ES | EN |
|---|---|---|
| Title | Descargue Lumen Faces | Get Lumen Faces |
| Text | Gratis, para Windows 10 y 11 (64 bits). Instalador de un solo clic, o una versión portátil en zip. (README) | Free, for Windows 10 and 11 (64-bit). One-click installer, or a portable zip. (README) |
| CTA | Descargar para Windows | Download for Windows |
| Honest note | Mientras el instalador no esté firmado, Windows puede mostrar "Windows protegió su PC": pulse "Más información" y luego "Ejecutar de todas formas". (README) | Until the installer is signed, Windows may show "Windows protected your PC": press "More info", then "Run anyway". (README) |
| Verify | Compruebe la descarga con el archivo `.sha256` que la acompaña. (README) | Check the download against the `.sha256` file next to it. (README) |

Show the status honestly (first release candidate, 0.1.0) near the download.

#### 6. Open source and license

| | ES | EN |
|---|---|---|
| Title | Código abierto, sin sorpresas | Open source, no surprises |
| Text | Lumen Faces se distribuye con licencia MIT, "tal cual", sin garantía. Cualquiera puede revisar el código. Los modelos y bibliotecas incluidos tienen sus propias licencias, listadas en el repositorio; el único componente que no es de código abierto es `DirectML.dll` de Microsoft. | Lumen Faces is distributed under the MIT license, "as is", without warranty. Anyone can read the code. The bundled models and libraries have their own licenses, listed in the repository; the only component that is not open source is Microsoft's `DirectML.dll`. |
| Legal note | Quien usa el programa es el responsable del tratamiento de los datos. Esto no es asesoría legal. | Whoever uses the program is the data controller. This is not legal advice. |
| Links | Ver el código · Guía en lenguaje sencillo | View the code · Plain-language guide |

### 6.4 SEO

| | ES | EN |
|---|---|---|
| Title (under 60 chars) | Lumen Faces: fotos de su evento ordenadas por persona | Lumen Faces: sort event photos by person, offline |
| Meta description (under 160 chars) | Programa gratuito y de código abierto para Windows que encuentra a cada persona en las fotos de su evento. Sin conexión: sus fotos no salen de su computador. | Free, open-source Windows app that finds each person in your event photos and exports one folder per person. Offline by default: your photos never leave your PC. |

Use `hreflang` between the two versions, a social card from `social-preview.png`, and a short, honest `alt` on every image (for abstract art: "Abstract aperture glowing gold").

### 6.5 Layout notes

- Hero on `night` with the aperture; the rest on `bg` with `surface` cards. Max content width about 72rem; text columns about 40rem.
- Mobile first. Tap targets at least 44 px. No horizontal scroll at 320 px.
- Both color schemes, following the system.
- Performance budget: no JavaScript is needed except the language link. Fonts self-hosted, subsetted to Latin, `font-display: swap`.

### 6.6 The site must stay private

The site is itself part of the promise: **no trackers, no analytics, no cookies, no third-party scripts, fonts or embeds, no social widgets, no newsletter form**. No CDN-loaded assets; everything is served from the same origin. No cookie banner is needed because nothing is stored; keep it that way. If download counts are ever wanted, they come from the repository's release statistics, not from the page. Set a strict `Content-Security-Policy` (`default-src 'self'`) as the app does.

---

## 7. Tokens: CSS and Tailwind

### 7.1 CSS custom properties

The first block is identical to the app's tokens; the brand additions follow. Paste both.

```css
:root {
  color-scheme: light;

  /* App tokens (ui/src/styles.css) */
  --bg: #faf6ef;
  --surface: #ffffff;
  --sunken: #f3ede2;
  --border: #ddd3c3;
  --border-strong: #8c7f6c;
  --ink: #26211b;
  --ink-muted: #5e5547;
  --primary: #0e5e5b;
  --primary-hover: #0a4a47;
  --on-primary: #ffffff;
  --primary-soft: #ddf0ee;
  --on-primary-soft: #0a4543;
  --glow: #f4b942; /* decorative; never text on light */
  --success: #2b6b3c;
  --success-soft: #e3f1e5;
  --success-ink: #1e5030;
  --warn-soft: #fff1d2;
  --warn-ink: #6e4300;
  --danger: #a12a2a;
  --danger-soft: #fbe6e3;
  --danger-ink: #8c1f1f;
  --ring: #0e5e5b;
  --card-shadow: 0 1px 2px rgb(60 40 10 / 0.06), 0 6px 20px -8px rgb(60 40 10 / 0.12);

  /* Brand additions (marketing surfaces) */
  --night: #0b2f2e;
  --night-deep: #06201f;
  --mist: #bfe3df;
  --glow-soft: #fde7b0;
  --glow-deep: #8a5a00; /* gold allowed as text on light: 5.50:1 on --bg */

  /* Type */
  --font-body: "Atkinson Hyperlegible Next", "Segoe UI", system-ui, sans-serif;
  --font-heading: "Fraunces", Georgia, "Times New Roman", serif;

  /* Shape */
  --radius-sm: 0.5rem;
  --radius-md: 0.75rem;
  --radius-lg: 1.25rem;

  /* Motion */
  --ease: cubic-bezier(0.22, 1, 0.36, 1);
  --ease-in: cubic-bezier(0.4, 0, 1, 1);
  --duration-micro: 150ms;
  --duration: 220ms;
  --duration-expand: 240ms;
}

@media (prefers-color-scheme: dark) {
  :root {
    color-scheme: dark;
    --bg: #181512;
    --surface: #221e1a;
    --sunken: #2b2620;
    --border: #4a4237;
    --border-strong: #8f8472;
    --ink: #f2ebdf;
    --ink-muted: #bdb2a0;
    --primary: #5fc7c0;
    --primary-hover: #7ad6d0;
    --on-primary: #06201f;
    --primary-soft: #17393a;
    --on-primary-soft: #bdebe7;
    --success: #7fcb8f;
    --success-soft: #1e3324;
    --success-ink: #bde6c6;
    --warn-soft: #4a3612;
    --warn-ink: #f3d18b;
    --danger: #f08a82;
    --danger-soft: #3c1d1b;
    --danger-ink: #f7b7b0;
    --ring: #5fc7c0;
    --card-shadow: 0 1px 2px rgb(0 0 0 / 0.4), 0 6px 20px -8px rgb(0 0 0 / 0.5);
    --glow-deep: #f4b942; /* on dark backgrounds gold text is fine: 10.27:1 */
  }
}

@media (prefers-reduced-motion: reduce) {
  *,
  *::before,
  *::after {
    animation-duration: 0.001ms !important;
    transition-duration: 0.001ms !important;
    scroll-behavior: auto !important;
  }
}
```

### 7.2 Tailwind v4 `@theme`

Same names as the app, so components can be shared. Put it after the `:root` block above.

```css
@import "tailwindcss";

@theme inline {
  --font-sans: var(--font-body);
  --font-display: var(--font-heading);

  --color-bg: var(--bg);
  --color-surface: var(--surface);
  --color-sunken: var(--sunken);
  --color-border: var(--border);
  --color-border-strong: var(--border-strong);
  --color-ink: var(--ink);
  --color-muted: var(--ink-muted);
  --color-primary: var(--primary);
  --color-primary-hover: var(--primary-hover);
  --color-on-primary: var(--on-primary);
  --color-primary-soft: var(--primary-soft);
  --color-on-primary-soft: var(--on-primary-soft);
  --color-glow: var(--glow);
  --color-success: var(--success);
  --color-success-soft: var(--success-soft);
  --color-success-ink: var(--success-ink);
  --color-warn-soft: var(--warn-soft);
  --color-warn-ink: var(--warn-ink);
  --color-danger: var(--danger);
  --color-danger-soft: var(--danger-soft);
  --color-danger-ink: var(--danger-ink);
  --color-ring: var(--ring);

  /* Brand additions */
  --color-night: var(--night);
  --color-night-deep: var(--night-deep);
  --color-mist: var(--mist);
  --color-glow-soft: var(--glow-soft);
  --color-glow-deep: var(--glow-deep);

  --shadow-card: var(--card-shadow);
}

@theme {
  --radius-sm: 0.5rem;
  --radius-md: 0.75rem;
  --radius-lg: 1.25rem;

  --text-sm: 1rem;
  --text-sm--line-height: 1.5;
  --text-base: 1.0625rem;
  --text-base--line-height: 1.6;
  --text-lg: 1.25rem;
  --text-lg--line-height: 1.5;
  --text-xl: 1.5rem;
  --text-xl--line-height: 1.3;
  --text-2xl: 2rem;
  --text-2xl--line-height: 1.2;
  --text-3xl: 2.5rem;
  --text-3xl--line-height: 1.15;
  --text-display: 3.5rem;
  --text-display--line-height: 1.1;
}
```

