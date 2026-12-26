# Handoff (état au 2026-11-29, après les trois lots interface et le lot connexion)

Lis `AGENTS.md` d'abord. Ce fichier est l'état des travaux et le backlog ; reste court et vrai.
Règle pour tous les agents : sur toute décision UI, critique ta propre décision — deux ou trois
objections concrètes et ce qui te ferait changer d'avis, pas seulement une description.

## État du dépôt
- Branche `feat/fx-revamp`, HEAD `be7099a` (lot connexion : première imprimante détectée, Label inclus, reconnexion auto). Rien n'est poussé.
- Tests : **563 passés, 9 ignorés** (+ 33 `tronic-mcp`, 8 `tronic-print`) ; suite verte.
- Copie QA `#241` construite sur `be7099a`, rien n'a été vu à l'écran par l'utilisateur.
- Workers sur `opencode-go/hy4-flash-free` ; modèles locaux `bc250` éteints ; un seul build à la fois, via `.\tools\build.ps1`, `CARGO_TARGET_DIR` dédié.

### Commits récents (plus récent d'abord)
- `be7099a` — connexion : première imprimante (DP-L13 incluse), reconnexion auto, silence en auto.
- `58e63bc` — correctif Corners : quatre crochets orientés, test non vacue.
- `bc8f0f9` — lot C1 : 15 polices, aperçu et ligne de repli.
- `9548486` — lot B2 : sélecteur FRAME et presets rétrocompatibles.
- `6a3b0b5` — lot B1 : catalogue post-render de cinq cadres.
- `0f79ed3` — lot A : sélection des tickets simplifiée.
- `618bcee` — documentation des quatre stickers Gemini ; `c461c0c` — les quatre stickers.
- `314204b`, `b626db5` — handoff et test discriminatoire des correctifs de machines à états.

## Les trois lots interface (29 nov.)
### A — sélection des tickets (`0f79ed3`)
- Favoris dédupliqués **par id** : un ticket étoilé n'apparaît qu'une fois, sous « ★ Favorites », jamais dans sa famille.
- Familles courtes : Plain, Shops, Travel, Old world, Papers, Forms, Retro, My themes.
- Tuile choisie : filet corail 2 pt + nom en gras 600 + `focus_selected`. 3 tests.
- Captures lues : `run\tp204-text.png`, `-gallery.png`, `-form.png`, `-theme.png`.

### B — cadres imprimables (`6a3b0b5`, `9548486`)
- Catalogue **post-render** de cinq motifs : `double`, `corners`, `perforated`, `stamp`, `lace`. Traits ≥ 3, jamais dans une zone d'écriture, hors seed (le texte ne change pas le cadre), golden intacts.
- Sélecteur **FRAME** dans Theme settings : cinq pastilles sur deux lignes (3 puis 2), presets rétrocompatibles via `frame=`, re-clic = retrait, masqué sur Plain.
- Test clé : `clicking_a_frame_pill_inks_the_ticket_and_clicking_it_again_clears_it`. Capture lue : `run\tp206-frame-theme.png` (et `-text.png` après build release, tampon `#235`). Le cadre appliqué n'est prouvé que par test headless.

### C1 — polices (`bc8f0f9`)
- 15 polices au lieu de 5, noms clairs ; ids et présélections inchangés (Sans par défaut).
- Aperçu « Aa » par le **même résolveur fontdue** que le rendu ; ligne « Rendered with: <face> » avec `(fallback)` quand la face d'origine manque.
- Capture lue : `run\tp207-text.png` — 15 pastilles sur 8 lignes, carte Theme settings plus haute, aucun chevauchement vu à cette taille de fenêtre.

## Suite (29 nov.) — Corners et diagnostic connexion
- `58e63bc` — `FrameId::Corners` (`src/render/frame.rs`) dessine quatre crochets `┌ ┐ └ ┘` au lieu de quatre `┌` ; test d'orientation non vacue, revue sans must-fix, 556 tests verts. Démo 1:1 lue : `run\_frames-demo.png` + deux zooms. Réserves non corrigées : marge 2 pt, cadre posé après rotation/masquage, pas de régions d'exclusion pour les thèmes SVG.
- TP-209a (lecture seule) — la bulle « The printer ghosted me. Again. » n'est **pas** une déconnexion BLE mais un `Event::Error` « not found » de `pick_target` en auto-connexion Pocket-only (`ble.rs:297-299`, `ble.rs:1068-1087`) : un Label seul est détecté puis refusé. Question tranchée depuis : oui, autoriser l'auto-connexion au Label (voir ci-dessous).

### Lot connexion (`be7099a`)
- Décision utilisateur du 29 nov. : au démarrage, auto-connexion à la **première imprimante détectée, étiqueteuse DP-L13 comprise**. Cela **remplace** la règle TP-194 / `3f7fe3c` « jamais de Label auto-connecté ».
- Reconnexion automatique après une déconnexion subie ; un **choix explicite** devient la cible de reconnexion ; **Disconnect** arrête la reconnexion jusqu'à **Connect**.
- Si aucune connexion n'est possible, on reste **offline en silence** : plus de bulle « The printer ghosted me. Again. » en auto.
- Garde d'impression Label intacte (`on_a_label_printer` / `send_job`) ; le gros correctif BLE de `3f7fe3c` (lien vidé avant `Disconnected`, `min_by` pour le Pocket le plus fort) reste inchangé pour l'impression.
- 7 tests, revue sans bloquant après renforcement de 2 tests non vacuous. QA d'abord bloquée par `tronic-mcp.exe` (PID 77624, Antigravity) qui verrouillait `target\mine\release\tronic-mcp.exe` ; arrêt autorisé par l'utilisateur, puis `qa.ps1` exit 0 → `#241`.

## Revues et QA
- Les trois lots ont été relus par agents sur captures PNG ; aucun clic utilisateur, aucun déplacement de fenêtre, aucune impression physique.
- `run\QA.md` contient les listes à regarder : favoris uniques et tuile choisie, FRAME et ses allers-retours, 15 polices avec aperçu et ligne de repli.

## Ce qui marche (snapshots et tests)
- Barre haute : marque + sélecteur d'appareil. Galerie repliable à gauche (rail 64 pt, quatre tuiles + caret, panneau 340 pt). Colonne droite : trois cartes repliables Theme / Print / App settings, une seule ouverte.
- Aperçu = papier : boîte de saisie coupée comme le ticket (`src/ui/write.rs`, `box_text_size` / `write_box`) ; 22 pt pour un corps thématé, `(h * 0.62).clamp(15, 26)` pour les champs.
- Connexion : lampe bleue, Print grisé en `dim_soft()`, contrôles sombres à `control_border()`. Auto-connexion à la première imprimante détectée (Label inclus) ; reconnexion après déconnexion subie ; Disconnect l'arrête jusqu'à Connect ; silence si aucune connexion.
- Le ticket est le formulaire : champs dans `App::theme_edits` tapés sur le papier (`App::edit_for`), pas de champs latéraux dupliqués. Une impression = un état `Printing` avec garde-fou ; 5 copies max.
- 67 thèmes intégrés, dont 22 étiquettes ; billets de train à quatre champs (`MAX_FIELDS = 8`), même texte = même ticket (`Ctx::seed`), longs billets mis à l'échelle.
- Étiquettes 30 × 14 mm, page 240 × 112 points ; `render_svg` lit `data-fit` et descend la police (1.0 → 0.72, plancher 22). Planches : `THEME_SHEETS=dir` + `cargo test label_sheets -- --ignored` (args en tableau sous PowerShell).
- Pictogrammes : 42 icônes monochromes, placements `{name, x, y}` ajoutés par pastilles, déplaçables (poignée 40 × 40), retirables par croix ; pas sur étiquettes / Codes / Image / feuille blanche.
- Mode `--review` : aucun worker BLE / IPC / MCP / update, aucun écrit de réglage ou preset, bandeau clair et clic refusé honnête.
- Inchangé : impression matérielle (texte, images à 4 dithers, QR/code-barres, terminal one-shot et live tail), battery/model/firmware (papier en hex brut), CLI `tronic-print`, MCP (stdio + HTTP), 7 palettes, Ctrl+P, drag and drop, formulaires idiots laissés vides.

## Performance et structure (déjà livrées)
- `TP_PROFILE=1` : timings par phase sur stderr ; sans variable, silence. Setup réel ~79–84 ms, premier poll ~1165 ms ; le coût est wgpu/Rune, pas notre setup.
- Release exe 32,9 → 30,25 Mo (−8,1 %) avec `codegen-units = 1` ; `strip` retiré (2 Ko), `panic=abort` refusé. TP-192 (mutualiser les scans de polices) abandonné : ordre des polices non garanti.
- `app.rs` et `ui/mod.rs` : tests déplacés mot pour mot dans `src/app/tests.rs` / `src/ui/tests.rs` ; lot 3 (scènes) abandonné.

## Ce qui reste
- Recherche / familles repliables dans la galerie, sélecteur papier explicite, familles personnalisables, cadre pour Plain, `focus_selected` sur les pastilles, CLI/jobs limité aux 5 anciens slugs de police.
- Duplications cohérentes mais redondantes à trancher : `review_mode` (App + global + texte), palette (`PaletteId` + `AtomicU8` + `App.palette`), garde Label dans `jobs.rs`.
- BLE : aucune vérification matérielle ; en auto, plus de bulle « Printer not found » quand rien n'est joignable (silence) ; fin de lecteur pendant un print détectée avec délai.
- Impression physique, glisser réel de la fenêtre (`e6fcd25`), clic de l'utilisateur, deux imprimantes connectées, ressenti au démarrage : **non vérifiés**.
- Hover / pressed sur ~19 boutons custom ; corrections de scène en attente d'accord (taille de l'imprimante, aurora FX).
- `DESIGN.md` dit LABEL 11 pt alors que le Rune épinglé fait 12 pt ; `no_hex_literals_are_left_in_the_views` ne couvre pas `src/ui/ghost.rs`.
- Preset enregistré depuis les réglages courants : décidé, pas construit ; `startup_chooser()` ouvre encore le tiroir au premier lancement.
- Avertissements dead-code restants : `contrast`, `invert`, `NAME`, `sort_printers`.

## Règles de travail
- Avant un point : `git worktree list` / `git branch -a`, lire `.opencode/domains/`, écrire un brief GOAL / SCOPE / ACCEPTANCE / PROOF / STOP, un point par domaine.
- Un worktree et un `CARGO_TARGET_DIR` par agent, fichiers exacts, un seul build à la fois. `opencode.json` (local, git-ignoré) fixe le modèle par défaut.
- Interdit : impression sur le vrai printer sans demande, commit/push sans demande, `git reset` / `checkout` / `restore` / `stash` / `clean` par un worker, secrets dans les fichiers.
