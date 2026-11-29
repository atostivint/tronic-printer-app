# Handoff (état au 2026-11-29, après les quatre nouveaux stickers TP-199)

Lis `AGENTS.md` d'abord (règles, build, carte du code). Ce fichier est l'état des travaux et le backlog.
Mets-le à jour quand tu finis quelque chose ; reste court et vrai.
- Règle pour tous (agent) : sur toute décision UI/design, critique ta propre décision — deux ou trois
  objections concrètes, et ce qui te ferait changer d'avis — pas seulement une description.

## État du dépôt
- Branche `feat/fx-revamp`, HEAD `c461c0c` (« Add four printable sticker designs drawn by Gemini 4 Argon »).
- Tests : **532 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`), suite verte.
- Rien n'est poussé. Build depuis PowerShell via `.\tools\build.ps1`, ton propre `CARGO_TARGET_DIR`, un seul à la fois.
- Copie QA reconstruite `#232` : elle contient `c461c0c` et les correctifs de machines à états.
  **Rien n'a été vu à l'écran par l'utilisateur.**
- Workers sur `opencode-go/hy4-flash-free` ; modèles locaux `bc250` éteints à la demande de l'utilisateur.

### Commits récents (plus récent d'abord)
- `c461c0c` — quatre étiquettes dessinées par Gemini 4 Argon ; BUILTIN 67, dont 22 étiquettes. Détail ci-dessous.
- `314204b` — rafraîchissement du handoff après les correctifs de machines à états.
- `b626db5` — test de réalignement rendu discriminatoire (il échoue si `fda19df` est retiré).
- `3f7fe3c` — BLE : lien vidé avant `Disconnected` (un seul événement, état cohérent) ; plus de repli auto
  sur Label ; `best_pocket_index` `max_by` → `min_by` car le comparateur trie `strongest-first` —
  l'auto-connexion prenait le Pocket **le plus faible**.
- `a55bffa` — trois tests headless des transitions de tiroirs : galerie, section droite, pilule/caret
  des imprimantes.
- `fda19df` — une seule réponse `active_kind()` pour Pocket/Label ; `Event::Connected` réaligne `preferred_kind`.
- `083e5d5` — refresh handoff après les lots performance et structure.
- `b4d6fa5` — timings `TP_PROFILE` optionnels + `codegen-units = 1` en release (exe −8,1 %).

Les quatre commits de machines à états viennent de l'inventaire TP-193 (21 machines, principalement
implicites). **Revus l'un après l'autre, sans must-fix.** Aucune vérification matérielle BLE.

### Quatre nouveaux stickers (`c461c0c`, 29 nov.)
- Dessins de Gemini 4 Argon : `label-spice` (Spice jar, CUMIN), `label-cable` (Cable flag, ROUTER),
  `label-luggage` (Luggage tag, PAR), `label-meeting` (Appointment, TUE 14:30). SVG dans
  `assets/labels/{spice,cable,luggage,meeting}.svg`, intégrés dans `theme.rs` (BUILTIN **67**, champs,
  sample, golden), `jobspec.rs` et `svg.rs`. **22 thèmes étiquette** au total (18 avant).
- Règles tenues : 240 × 112 points, grande ligne 40–52, au plus une légende 20, marge 8, trait ≥ 3,
  une seule décoration ; `data-fit` vérifié par la hauteur d'encre de la ligne seule. Le test générique
  `long_big_lines_shrink_before_touching_the_box` couvre maintenant les quatre avec de vrais mots longs.
- Planches-contact relues en 1× et 2× (`target/sticker-sheets2/labels-sheet.png`, `-1x.png`) : les
  quatre sont lisibles, sans chevauchement ni coupure. Checklist dans `run\QA.md` (build `#232`).
- **Non vérifié** : impression physique ; sélection des thèmes à l'écran par l'utilisateur. Pas de capture
  UI pour eux : les étiquettes n'ont pas de scène de snapshot dédiée (comme les 18 précédentes).

## Ce qui marche (vérifié par snapshots et tests)
- Barre haute : marque + sélecteur d'appareil. Galerie repliable à gauche (rail 64 pt, quatre tuiles + caret,
  panneau 340 pt ouvert). Colonne droite : trois cartes repliables Theme / Print / App settings (fermées par défaut).
- Aperçu = papier : boîte de saisie = même coupe que le ticket ; `s.text_opts.px` pour un corps Plain,
  22 pt pour un corps thématé (coupé à son cadre), `(h * 0.62).clamp(15, 26)` pour les champs. Dessin dans
  `src/ui/write.rs` (`box_text_size`, `write_box`), pas de `body.rs`, pas de cadres translucides.
- Connexion : lampe bleue `style::linked()` ; Print grisé en `dim_soft()` (plancher 4,5:1) ; contrôles sombres
  avec `control_border()`. Auto-connexion au Pocket le plus fort signal (`Cmd::Connect(None)`) ;
  Disconnect l'arrête jusqu'à Connect. Un Label seul reste visible mais n'est jamais auto-connecté.
- Le ticket est le formulaire : champs de thème dans `App::theme_edits`, tapés sur le papier (`App::edit_for`) ;
  pas de champs latéraux dupliqués. Une impression = un état `Printing` avec garde-fou ; `JobKind`,
  `MAX_CM` / `MAX_COPIES` dans `jobs.rs` (5 copies max).
- 67 thèmes intégrés dont `greentext` et `banner`. Billets de train : `operator`, `train`, `price`, `class`
  (`MAX_FIELDS = 8`), chacun avec une région writable et un fallback généré ; même texte = même ticket (`Ctx::seed`).
- Billets longs mis à l'échelle ; fantôme à côté de l'imprimante ; cliquer une partie pour écrire ramène le ticket à 100 %.
- Étiquettes : 30 × 14 mm sur page 240 × 112 points lue couchée (1 point = 0,125 mm), 22 modèles dans
  `assets/labels/`, grande ligne 40–52, légende 20, traits 3 points, marges 8. `render_svg` (`src/render/svg.rs`)
  lit `data-fit` et descend la police (1.0 → 0.72, plancher 22) jusqu'à ce que l'encre quitte la boîte.
  Planches : `THEME_SHEETS=dir` + `cargo test label_sheets -- --ignored` (args en tableau sous PowerShell).
- Pictogrammes : 42 icônes monochrome de Bootstrap Icons (MIT) dans `assets/icons/`. Placements = liste
  `{name, x, y}` en points papier (`App.placements`), ajoutés par pastilles, déplaçables (poignée 40 × 40),
  retirables par croix ; tout ticket pocket Texte les accepte, pas les étiquettes / Codes / Image / feuille blanche.
- Inchangé : impression matériel réel (texte, images avec 4 dithers, QR/code-barres, terminal one-shot et live tail),
  battery/model/firmware (papier en hex brut), CLI `tronic-print`, MCP (stdio + HTTP), 7 palettes, Ctrl+P,
  drag and drop, formulaires idiots laissés vides, `tools/qa.ps1` et la checklist `run\QA.md`.

### Galerie et réglages App (`02f38a7`)
- 96 vignettes par défaut (plafond 240), Favoris → jour (7 jours) → mois ; réglages persistants :
  « Gallery pictures » et « Group by date ».

### Mode `--review` (`5d43bd8`, durci par `f945d19`)
- `run\tp-stable.exe --review` : aucun worker BLE / IPC / MCP / update, chaque `Cmd` refusé, aucune écriture de
  réglages ou de preset, bandeau « REVIEW MODE - printing disabled » clair (une vraie erreur reste rouge),
  clic refusé honnête, ni « Scanning… » ni « Connecting… » bloqués. Porte de sûreté du clic cua-driver,
  vue par agents, pas par l'utilisateur.

### Cibles tactiles (`9afc601`)
- Overlays de 36 pt sur les contrôles isolés ; exceptions à 28 pt de pas dans les grilles picker/palette et les
  bandes d'une ligne ; `stage-fav` laissé à 28 pt. Captures lues : `run\tp173-*.png`.

## Performance (`b4d6fa5`, 26 nov.)
- `TP_PROFILE` (ex. `TP_PROFILE=1`) imprime `tp-profile: <phase>: <ms> ms` sur stderr, une ligne par phase
  (`art`, `themes`, `thumbs`, `settings`, `palette`, `tray`, `setup-done`, `first-poll`) ; silence sans la variable.
- Mesures : setup vraie fenêtre `--review` 79–84 ms, premier poll 1165 ms ; release headless : vignettes
  539–618 ms, init gpu 1079–1115 ms, première image 267–269 ms.
- Exe release **32 900 096 → 30 251 008 octets (−8,1 %)** ; `strip` (2 Ko) retiré, `panic=abort` refusé.
- Conclusion : le coût est dans wgpu/Rune, pas dans notre setup. Candidat : mutualiser les deux scans du
  dossier de polices (`src/render/text.rs:157`, `src/render/svg.rs:343`) **sans changer leur ordre**.

## Structure (plans Mistral Large 4 + GLM 5.3, exécution DeepSeek Flash)
- Lots 1 et 2 : tests de `app.rs` → `src/app/tests.rs`, de `ui/mod.rs` → `src/ui/tests.rs` (`6fe8eef`, `c03f7dd`),
  déplacements **mot pour mot**, aucune logique changée ; 532 tests aujourd'hui.
- Lot 3 (scènes) **abandonné** : aucune autre découpe décidée.

## Revue UI : trois avis + clic réel cua-driver (21 nov.)
- Mistral Large 4 a **vu** dix captures `run\crit-*.png` ; DeepSeek Pro et GLM 5.3, sans image, revue statique
  du code. Points notables : « Gallery pictures » en dim, double « FX », tagline du reçu coupée, cibles 12–20 pt.
- Clic-through sur la vraie fenêtre `--review` : Nemotron VL en **pixels**, GLM 5.3 en arbre **UIA textuel**.
  Vrais défauts corrigés (`f945d19`) et faux positifs rejetés. Aucun correctif de scène lancé (accord requis).

### Tests
- `.\tools\build.ps1 test` : **532 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`). Tests UI avec le
  vrai hit-test `Runtime::element_at` et les `pointer_*` réels. Limites : pas de pixels ni d'impression physique.

## Ce qui reste
- **Rien n'a été vu à l'écran par l'utilisateur** : tout vient de snapshots et de clics d'agents.
- Quatre nouveaux stickers (`c461c0c`) : non imprimés, non choisis à l'écran par l'utilisateur.
- Machines à états / duplications à trancher : `review_mode` (App + global `settings::REVIEW_MODE` + texte) et
  palette (`PaletteId` + `AtomicU8` + `App.palette`) — cohérentes mais redondantes ; `jobs.rs` a encore sa
  propre garde Label.
- BLE : aucune vérification matérielle ; erreur générique « Printer not found » quand seul un Label est visible ;
  détection d'une fin de lecteur pendant un print différée.
- Impression physique — **non faite** ; glisser réel de la fenêtre (`e6fcd25`) — **non fait** ; clic de
  l'utilisateur lui-même — **non fait** ; deux imprimantes connectées — **non vérifié** ; ressenti au
  démarrage — **non vérifié** (mesures headless et `--review` seulement).
- Lot hover / pressed sur ~19 boutons custom ; corrections de scène en attente d'accord (taille de
  l'imprimante, aurora FX).
- `DESIGN.md` dit LABEL 11 pt alors que le Rune épinglé fait 12 pt — doc à corriger.
- Le test `no_hex_literals_are_left_in_the_views` ne couvre pas `src/ui/ghost.rs` — son nom promet trop.
- Enregistrer un preset depuis les réglages courants : décidé, pas construit.
- `startup_chooser()` ouvre encore le tiroir au premier lancement (presque redondant avec l'auto-connexion).
- Avertissements dead-code restants : `contrast`, `invert`, `NAME`, `sort_printers`.
- Prochain lot perf : scans de polices à mutualiser sans changer leur ordre.

## Règles de travail
- Avant un point : `git worktree list` / `git branch -a`, lire `.opencode/domains/`, écrire un brief
  GOAL / SCOPE / ACCEPTANCE / PROOF / STOP, un point par domaine à la fois.
- Chaque agent : son worktree, son `CARGO_TARGET_DIR`, des fichiers exacts, un seul build à la fois.
  `opencode.json` (local, git-ignoré) règle le modèle par défaut ; `CLAUDE.md` importe `AGENTS.md`.
- Interdit : impression sur le vrai printer sans demande, commit/push sans demande, secrets dans les fichiers.
