# Handoff (état au 2026-11-26, après les lots performance et structure)

Lis `AGENTS.md` d'abord (règles, build, carte du code). Ce fichier est l'état des travaux et le backlog.
Mets-le à jour quand tu finis quelque chose ; reste court et vrai.
- Règle pour tous (agent) : sur toute décision UI/design, critique ta propre décision — deux ou trois
  objections concrètes, et ce qui te ferait changer d'avis — pas seulement une description.

## État du dépôt
- Branche `feat/fx-revamp`, HEAD `b4d6fa5` (« Measure startup and shrink the release binary »).
- Build QA `v1.2.0 #224` (issu de `b4d6fa5*`) : la copie `run\` contient le mode `--review`, les cibles tactiles,
  la revue live et les lots structure/performance. **Rien de tout cela n'a été vu à l'écran par l'utilisateur.**
- Tests : **522 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`), deux suites complètes vertes.
- Rien n'est poussé. Build depuis PowerShell via `.\tools\build.ps1`, ton propre `CARGO_TARGET_DIR`, un seul à la fois.
- Workers sur `opencode-go/hy4-flash-free` ; modèles locaux `bc250` éteints à la demande de l'utilisateur.

### Commits récents (plus récent d'abord)
- `b4d6fa5` — timings `TP_PROFILE` optionnels (silencieux par défaut) + `codegen-units = 1` en release ;
  `strip` essayé puis retiré (2 Ko seulement), `panic=abort` refusé.
- `c03f7dd`, `6fe8eef` — tests ui/app déplacés mot pour mot vers `src/ui/tests.rs`, `src/app/tests.rs`.
- `608a430`, `f945d19` — handoff refresh puis polish de la revue live : FX unique, cellule « 96 » accentuée,
  bandeau REVIEW lisible, bulle TK honnête, pill non bloqué, encre de survol corrigée, verrou sur `settings.txt`.
- `9afc601` — cibles tactiles agrandies sans changer le look (TP-173b).
- `5d43bd8` — mode `--review` qui ne peut ni imprimer ni écrire les réglages (TP-172).
- `da8141d` — correctifs UI rapides issus des revues indépendantes (TP-171).

## Ce qui marche (vérifié par snapshots et tests)
- Barre haute : marque + sélecteur d'appareil. Galerie repliable à gauche (rail 64 pt de quatre tuiles + caret,
  panneau 340 pt ouvert). Colonne droite : trois cartes repliables Theme / Print / App settings (fermées par défaut).
- Aperçu = papier : la boîte de saisie montre la même coupe que le ticket ; `s.text_opts.px` pour un corps Plain,
  22 pt pour un corps thématé (coupé à son cadre), `(h * 0.62).clamp(15, 26)` pour les champs. Dessin dans
  `src/ui/write.rs` (`box_text_size`, `write_box`) — il n'y a pas de `body.rs`. Pas de cadres translucides.
- Connexion : lampe bleue `style::linked()` ; Print grisé et version en `dim_soft()` (plancher 4,5:1) ;
  contrôles sombres avec `control_border()`. Auto-connexion au plus fort signal (`Cmd::Connect(None)`),
  Disconnect l'arrête jusqu'à Connect.
- Le ticket est le formulaire : champs de thème dans `App::theme_edits`, tapés sur le papier (`App::edit_for`) ;
  pas de champs latéraux dupliqués. Une impression = un état `Printing` avec garde-fou ; `JobKind`,
  `MAX_CM` / `MAX_COPIES` dans `jobs.rs` (5 copies max).
- 43 thèmes intégrés dont `greentext` et `banner`. Billets de train : `operator`, `train`, `price`, `class`
  (`MAX_FIELDS = 8`), chacun avec une région writable et un fallback généré ; même texte = même ticket (`Ctx::seed`).
- Billets longs mis à l'échelle pour tenir entiers ; le fantôme se tient à côté de l'imprimante ; cliquer une partie
  pour écrire ramène le ticket à 100 %.
- Étiquettes : 30 × 14 mm sur une page 240 × 112 points lue couchée (1 point = 0,125 mm), 17 modèles dans
  `assets/labels/`, grande ligne 40–52, légende 20, traits 3 points, marges 8. `render_svg` (`src/render/svg.rs`)
  lit `data-fit` et descend la police (1.0 → 0.72, plancher 22) jusqu'à ce que l'encre quitte la boîte.
  Planches : `THEME_SHEETS=dir` + `cargo test label_sheets -- --ignored` (args en tableau sous PowerShell).
- Pictogrammes : 42 icônes monochrome de Bootstrap Icons (MIT) dans `assets/icons/`. Placements = liste
  `{name, x, y}` en points papier (`App.placements`), ajoutés par pastilles, déplaçables (poignée 40 × 40),
  retirables par croix ; tout ticket pocket Texte les accepte, pas les étiquettes / Codes / Image / feuille blanche.
- Inchangé et toujours vrai : impression sur matériel réel (texte, images avec 4 dithers, QR/code-barres, terminal
  one-shot et live tail, thèmes), battery/model/firmware (papier en hex brut), CLI `tronic-print`, MCP (stdio + HTTP),
  7 palettes, Ctrl+P, drag and drop, formulaires idiots laissés vides, `tools/qa.ps1` et la checklist `run\QA.md`.

### Galerie et réglages App (`02f38a7`)
- 96 vignettes par défaut (plafond 240), Favoris → jour (7 jours) → mois ; réglages persistants : « Gallery pictures » et « Group by date ».

### Mode `--review` (`5d43bd8`, durci par `f945d19`)
- `run\tp-stable.exe --review` : aucun worker BLE / IPC / MCP / update, chaque `Cmd` refusé, aucune écriture de
  réglages ou de preset, bandeau « REVIEW MODE - printing disabled » clair (une vraie erreur reste rouge), clic refusé
  honnête, ni « Scanning… » ni « Connecting… » bloqués. Porte de sûreté du clic cua-driver, vue par agents, pas par l'utilisateur.

### Cibles tactiles (`9afc601`)
- Overlays de 36 pt sur les contrôles isolés ; exceptions à 28 pt de pas dans les grilles picker/palette et les
  bandes d'une ligne ; `stage-fav` laissé à 28 pt car Reset partage sa ligne. Captures lues : `run\tp173-*.png`.

## Performance (`b4d6fa5`, 26 nov.)
- `TP_PROFILE` (toute valeur, ex. `TP_PROFILE=1`) imprime sur stderr `tp-profile: <phase>: <ms> ms`, une ligne par
  phase (`art`, `themes`, `thumbs`, `settings`, `palette`, `tray`, `setup-done`, `first-poll`) ; sans la variable,
  silence total. Le format est couvert par un test pur, sans stderr.
- Mesures : setup d'une vraie fenêtre `--review` **79–84 ms**, premier poll **1165 ms** depuis le départ du processus ;
  release headless : vignettes 539–618 ms (tête seulement), init gpu 1079–1115 ms, première image 267–269 ms,
  534 instances.
- Exe release **32 900 096 → 30 251 008 octets (−8,1 %)**, build release 180 → 263 s ; pixels identiques, seul le
  tampon de build (horodatage) change. `strip` : 2 Ko gagnés, retiré ; `panic=abort` refusé.
- Conclusion : notre setup est déjà rapide ; le coût est dans wgpu/Rune. Pas de micro-optimisation à courir après.
- Candidat du prochain lot : mutualiser les deux scans du dossier de polices (`src/render/text.rs:157` `font_index`,
  `src/render/svg.rs:343` `fonts()`) — **l'ordre des polices doit rester identique**, sinon le texte SVG change.

## Structure (plans Mistral Large 4 + GLM 5.3, exécution DeepSeek Flash)
- Lots 1 et 2 : tests de `app.rs` → `src/app/tests.rs`, de `ui/mod.rs` → `src/ui/tests.rs` (`6fe8eef`, `c03f7dd`),
  déplacements **mot pour mot**, aucune logique changée ; 521 tests après ces deux lots, 522 avec le profiler.
- Lot 3 (scènes) **abandonné** : aucune autre découpe décidée pour l'instant.

## Revue UI : trois avis + clic réel cua-driver (21 nov.)
- Mistral Large 4 a **vu** dix captures `run\crit-*.png` ; DeepSeek Pro et GLM 5.3, sans entrée image, ont fait une
  revue statique du code. Points notables : « Gallery pictures » en dim, double « FX », tagline du reçu coupée,
  pastilles Font 4+1, barre « Write on » trop claire, rayon carte 14, cibles 12–20 pt, ~19 boutons sans hover/pressed.
- Clic-through sur la vraie fenêtre `--review` : Nemotron VL en **pixels** (5 captures, 8 clics), GLM 5.3 en arbre
  **UIA textuel** (5 snapshots, 4 clics). Mistral indisponible (solde insuffisant / erreur de prefix) — pas insisté
  sans accord de recharge.
- Vrais défauts corrigés (`f945d19`) et faux positifs rejetés (clic pill, « SCROLL FOR MORE », panneau PRINTERS, touche
  Print absente de l'UIA) : détails dans les commits et `run\QA.md`. Aucun correctif de scène lancé : taille de
  l'imprimante et aurora FX demandent l'accord de l'utilisateur.

### Tests
- `.\tools\build.ps1 test` : **522 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`). Tests UI avec le vrai
  hit-test `Runtime::element_at` et les `pointer_*` réels ; profiler testé comme fonction pure. Limites : pas de pixels
  ni d'impression physique — pictogrammes et bitmap composé vérifiés comme données, pas sur papier.

## Ce qui reste
- **Rien n'a été vu à l'écran par l'utilisateur** : tout ce qui précède vient de snapshots et de clics d'agents.
- Impression physique — **non faite** (aucune impression lancée depuis ces changements).
- Glisser réel de la fenêtre après le correctif d'invalidation (`e6fcd25`) — **non fait**.
- Clic de l'utilisateur lui-même — **non fait** (les clics live ont été pilotés par des agents).
- Démarrage tel que l'utilisateur le perçoit — **non vérifié** (mesures headless et `--review` seulement).
- Lot hover / pressed sur ~19 boutons custom.
- Corrections de scène en attente d'accord : taille de l'imprimante, aurora FX.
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
