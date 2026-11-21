# Handoff (état au 2026-11-21, après la revue live et le polish `f945d19`)

Lis `AGENTS.md` d'abord (règles, build, carte du code). Ce fichier est l'état des travaux et le backlog.
Mets-le à jour quand tu finis quelque chose ; reste court et vrai.
- Règle pour tous (agent) : sur toute décision UI/design, critique ta propre décision — deux ou trois
  objections concrètes, et ce qui te ferait changer d'avis — pas seulement une description.

## État du dépôt
- Branche `feat/fx-revamp`, HEAD `f945d19` (« Polish live-review findings across UI, voice and review mode »).
- Build QA `v1.2.0 #220` (issu de `9afc601*`) : la copie dans `run\` contient le mode `--review`, les cibles
  tactiles et les retouches de la revue live. **Rien de tout cela n'a été vu à l'écran par l'utilisateur.**
- Tests : **521 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`), deux suites complètes vertes.
- Rien n'est poussé. Build depuis PowerShell via `.\tools\build.ps1`, ton propre `CARGO_TARGET_DIR`, un seul à la fois.
- Workers sur `opencode-go/hy4-flash-free` ; modèles locaux `bc250` éteints à la demande de l'utilisateur.

### Commits récents (plus récent d'abord)
- `f945d19` — polish de la revue live : FX unique, cellule « 96 » accentuée, bandeau REVIEW lisible, bulle TK
  honnête, pill non bloqué, encre de survol corrigée, verrou partagé sur `settings.txt`.
- `9afc601` — cibles tactiles agrandies sans changer le look (TP-173b).
- `5d43bd8` — mode `--review` qui ne peut ni imprimer ni écrire les réglages (TP-172).
- `da8141d` — correctifs UI rapides issus des revues indépendantes (TP-171).
- Avant : `89def99` (scène snapshot App settings), `02f38a7` (galerie groupée + réglages), `79b62ca`,
  `e6fcd25` (invalidation au déplacement de fenêtre), `9d2fefa`.

## Ce qui marche (vérifié par snapshots et tests)
- Barre haute : marque + sélecteur d'appareil. Galerie repliable à gauche (rail 64 pt de quatre tuiles + caret,
  panneau 340 pt ouvert). Colonne droite : trois cartes repliables Theme / Print / App settings (fermées par défaut).
  Pas de cadres translucides.
- Aperçu = papier : la boîte de saisie montre la même coupe que le ticket ; `s.text_opts.px` pour un corps Plain,
  22 pt pour un corps thématé (coupé à son cadre), `(h * 0.62).clamp(15, 26)` pour les champs. Dessin dans
  `src/ui/write.rs` (`box_text_size`, `write_box`) — il n'y a pas de `body.rs`.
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
  7 palettes, Ctrl+P, drag and drop, formulaires idiots laissés vides à remplir, `tools/qa.ps1` et la checklist
  française `run\QA.md`.

### Galerie et réglages App (`02f38a7`)
- 96 vignettes par défaut (plafond 240), groupées Favoris → jour (7 jours) → mois.
- Deux réglages persistants dans App settings : « Gallery pictures » (nombre) et « Group by date ».

### Mode `--review` (`5d43bd8`, durci par `f945d19`)
- Lancer `run\tp-stable.exe --review` : aucun worker BLE / IPC / MCP / update, chaque `Cmd` refusé, aucune écriture
  de réglages ou de preset, bandeau « REVIEW MODE - printing disabled » visible. Bandeau et bulle en encre claire
  (une vraie erreur reste rouge) ; un clic refusé dit « Review mode keeps my paws off Bluetooth. », et ni
  « Scanning… » ni « Connecting… » ne restent bloqués.
- Vérifié par snapshots (`run\review-mode.png`, `run\tp181-*.png`) lus par l'orchestrateur — pas par l'utilisateur.
  C'est la porte de sûreté pour un agent-cliqueur cua-driver.

### Cibles tactiles (`9afc601`)
- Overlays de 36 pt sur les contrôles isolés ; exceptions à 28 pt de pas dans les grilles picker/palette et les
  bandes d'une ligne ; `stage-fav` laissé à 28 pt car Reset partage sa ligne.
- Captures lues : `run\tp173-text.png`, `run\tp173-app-settings.png`, `run\tp173-icon.png` — aucun décalage visuel.

## Revue UI : trois avis + clic réel cua-driver (21 nov.)
- **Trois revues indépendantes** : Mistral Large 4 a **vu** les dix captures `run\crit-*.png` (points forts : saisie
  sur le ticket, galerie groupée, étiquette frigo ; points notables : « Gallery pictures » en dim, double « FX »,
  tagline du reçu coupée, pastilles Font 4+1, barre « Write on » trop claire). DeepSeek Pro et GLM 5.3 **n'ont pas
  d'entrée image** ici : grilles d'audit ; DeepSeek a fait une revue statique du code (rayon carte 14 au lieu de 12,
  cibles 12–20 pt, gaps 10, hex en dur, ~19 boutons sans hover/pressed).
- **Clic-through live sur la vraie fenêtre `--review`** : Nemotron VL (`nemotron-3.5-super-vl-free`) avec **pixels**
  (5 captures `run\live-1..5.png`, 8 clics en background) ; GLM 5.3 (`glm-5.3`) via l'arbre **UIA textuel** (pas
  d'image, 5 snapshots, 4 clics). **Mistral indisponible** : `opencode/mistral-large-4` = solde insuffisant (payant),
  `mistral/mistral-large-4` = erreur de prefix — pas insisté sans accord de recharge.
- **Vrais défauts gardés et corrigés** (`f945d19`) : FX écrit une seule fois ; cellule « 96 » accentuée sans
  empoisonner l'encre de survol des autres cellules (texte quasi noir sur fond sombre dans 5 palettes sur 7) ;
  bandeau REVIEW en encre claire, vraie erreur rouge ; bulle TK honnête au lieu de « Something broke. It wasn't me. » ;
  `scanning` et `connect()` ne restent plus bloqués sur un `send()` refusé ; verrou `SETTINGS_TEST_LOCK` sur les tests
  qui touchent `settings.txt`.
- **Faux positifs rejetés après vérification** : « clic pill sans effet » (les PNG `live-4`→`live-5` montrent le
  toggle PRINTERS) ; « SCROLL FOR MORE » (choix délibéré du 17/11) ; « panneau PRINTERS ouvert au lancement » (état
  laissé par l'agent précédent) ; « touche Print absente de l'UIA » (`elements_complete` non vérifié, truncation possible).
- **Aucun correctif de scène lancé** : taille de l'imprimante et aurora FX demandent l'accord de l'utilisateur.

### Tests
- `.\tools\build.ps1 test` : **521 passés, 9 ignorés** (+ 32 `tronic-mcp`, 8 `tronic-print`). Deux suites complètes
  avant le dernier correctif, puis une après. Tests UI avec le vrai hit-test `Runtime::element_at` de Rune et les
  `pointer_*` réels.
- Limites honnêtes : pas d'écran ni de GPU réel dans les tests (hit-test headless, pas de pixels), pas d'impression
  physique — pictogrammes et bitmap composé vérifiés comme données, pas sur papier.

## Ce qui reste
- **Rien n'a été vu à l'écran par l'utilisateur** : tout ce qui précède vient de snapshots et de clics d'agents.
- Impression physique — **non faite** (aucune impression lancée depuis ces changements).
- Glisser réel de la fenêtre après le correctif d'invalidation (`e6fcd25`) — **non fait**.
- Clic de l'utilisateur lui-même — **non fait** (les clics live ont été pilotés par des agents).
- Lot hover / pressed sur ~19 boutons custom.
- Corrections de scène en attente d'accord : taille de l'imprimante, aurora FX.
- `DESIGN.md` dit LABEL 11 pt alors que le Rune épinglé fait 12 pt — doc à corriger.
- Le test `no_hex_literals_are_left_in_the_views` ne couvre pas `src/ui/ghost.rs` — son nom promet trop.
- Enregistrer un preset depuis les réglages courants : décidé, pas construit.
- `startup_chooser()` ouvre encore le tiroir au premier lancement (presque redondant avec l'auto-connexion).
- Avertissements dead-code restants : `contrast`, `invert`, `NAME`, `sort_printers`.

## Règles de travail
- Avant un point : `git worktree list` / `git branch -a`, lire `.opencode/domains/`, écrire un brief
  GOAL / SCOPE / ACCEPTANCE / PROOF / STOP, un point par domaine à la fois.
- Chaque agent : son worktree, son `CARGO_TARGET_DIR`, des fichiers exacts, un seul build à la fois.
  `opencode.json` (local, git-ignoré) règle le modèle par défaut ; `CLAUDE.md` importe `AGENTS.md`.
- Interdit : impression sur le vrai printer sans demande, commit/push sans demande, secrets dans les fichiers.
