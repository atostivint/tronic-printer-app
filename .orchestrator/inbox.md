# Inbox — Tronic Printer

File de travail réelle, remise à plat le 2026-11-08 à 15:35. Une ligne par item ; `done` = mergé sur
`main` et vérifié, `ready` = prêt à partir, `blocked` = attend une info de l'utilisateur.
Les décisions qui expliquent ces items sont dans `decisions.md`.

## Bilan de la nuit du 2026-11-08 (release v0.1.0 publiée)
`main` = `36eccd4`, **deux releases publiées** : `v0.1.0` puis **`v1.1.0`** (installateur + zip
portable, construits et testés par le workflow). Copie QA : `v1.1.0 #89 36eccd4`.

`v1.1.0` ajoute par rapport à `v0.1.0` : presets par thème, espace après l'impression (moteur + MCP,
pas encore de contrôle dans la fenêtre), et le CERFA devenu **demande d'autorisation d'utilisation
d'une intelligence artificielle**. Les échantillons du faux terminal et du thème Terminal prennent
désormais la version depuis la crate au lieu de l'écrire à la main.

Chantier enregistré pour la suite (page Hindsight `kp-842b22d4d31f4545b1b982db3da05b84`) : **sortir
les textes des thèmes du code** — un JSON par thème pour tous les libellés, les littéraux actuels en
repli, sur le modèle de `render/theme/custom.rs`. Objectif : rendre tous les textes éditables sans
recompiler, puis n'écrire les nouveaux thèmes qu'en données.


Mergé dans la soirée : fantôme déplaçable, bannière « file dialog », densité du tiroir, réglages sous
le papier, `qa.ps1` (version calculée avant le build), TK explique les onglets, ombre de TK, balancement
au glisser, Print/pastille sur le boîtier + jauge de batterie + barres de réception, frappe gelée,
rendu du thème pendant la frappe, rythme 60/120 fps, CERFA, presets par thème, espace après
l'impression, README, CI réparée (et rendue rare : plus de run à chaque push).

Encore ouvert, avec le code déjà écrit mais **non mergé** :
- ~~`tkerror` (TK annonce l'erreur)~~ : **mergé** `5b56382` — TK dit l'erreur dans sa bulle (une phrase par
  raison dans `voice::error_talk`), verre et papier tièdes au lieu d'un flash rouge, un clic efface
  l'erreur. Preuve : 290 tests verts + snapshot `error` lu (« The printer ghosted me. Again. »).
  Reste `qa.ps1` + `QA.md`.
- `collections` (navigateur de thèmes/images) : abandonné, à refaire après le découpage.
- ~~`ci` : `a_long_train_field_keeps_the_layout`~~ : **corrigé** `5df97ac`. Les deux assertions ne
  dépendent plus de la police installée : le test de `travel` épingle tous les autres champs pour ne
  comparer que les valeurs longues (même face, même processus), et celui de `banner` sonde d'abord le
  résolveur avant de supposer deux visages — sinon il s'arrête en disant pourquoi. Vérifié avec DejaVu,
  avec une seule police, et sans aucune police. Il reste à voir la CI Linux pour de vrai.
- `space` : le réglage existe et s'applique, mais **aucun contrôle dans la fenêtre** (à poser dans la bande de réglages).


## En cours (un seul par fichier partagé)
| id | item | fichier | état |
|---|---|---|---|
| TP-56b | Fermer les trous du garde-fou étiquette (`can_print`, `print_once`, `flush_terminal`, `run_job`) | `app.rs`, `jobs.rs` | **fait/mergé** (A1c, feat/fx-revamp non commité) : `print`/`drain_gallery_queue`/`flush_terminal` via `on_a_label_printer`, `tick_terminal` feed-only gardé, `send_job` en défense, tests label ajoutés. Build+tests verts. |
| TP-56c | Dire à quelle imprimante on parle (nom + type dans l'infobulle, pastille « label », Print éteint, scène `label-online`) | `ui/mod.rs`, `voice.rs`, `main.rs` | **fait/mergé** (A2, feat/fx-revamp non commité) : `label_online` unifié, help label `device_line`+refus, sélecteur `discovered`→`prefer`/`prefer_auto`, scène `label-online` réaliste. Build+tests verts. Écran/snapshot/QA non vérifiés ; `discovered` non alimenté par BLE (picker inerte en réel). |
| TP-57a | Fenêtre de recadrage 14:30 (`picture::crop_window` / `cropped`), pure et testée, pour le futur mode Étiquettes | `render/picture.rs`, `render/mod.rs`, `app.rs` | **fait/mergé** (A3, feat/fx-revamp non commité) : API crop/export/tests + câblage `compose_image` (`prepare_with`, crop dans clé cache) présents, `render::picture` et suite verts. Câblage UI `pic_opts.crop` (éditeur label/TP-57) non fait. |
| TP-34 | Une feuille Plain vide doit exister et être cliquable au démarrage | `app.rs`, `theme.rs` | in-flight (worker `blank`) |
| TP-32 | Bulle BD dimensionnée au texte + fantôme déplaçable à la souris | `ui.rs`, `app.rs` | branche `bubble`, 223 tests verts, merge en cours |
| BC250 | Analyses read-only relancées (audit/unwrap/BLE/IPC) | — | in-flight |

## Prêt, dans l'ordre où je le prends
| id | item | fichier | notes |
|---|---|---|---|
| TP-30 | La boîte d'édition du montant `fine` se pose en haut à gauche du papier | `ui.rs` + région | la zone du champ est fausse, pas le dessin |
| TP-28 | Une valeur générée par défaut ne doit pas s'afficher comme un hint ; l'encadré d'édition doit se poser **autour** de la zone, pas sur les glyphes | `theme.rs`, `ui.rs` | demandé deux fois |
| TP-33 | Barre haute allégée : la pastille de connexion descend sur la scène, Print passe sur le boîtier, les 7 pastilles de palette entrent dans Options | `ui.rs` | inclut TP-26 |
| TP-35 | Nom du thème en haut à gauche + bouton « thème au hasard » près de l'imprimante | `ui.rs` | dépend de TP-33 |
| TP-36 | Aperçu sur papier couleur : crème (défaut), bleu, rose, jaune | `ui.rs`, `settings.rs` | l'utilisateur a les trois rouleaux pastel ; c'est un réglage d'**affichage** : on teinte la feuille dans l'aperçu, l'encre reste noire, aucun changement de rendu ni d'impression. Garder les teintes claires (le contraste du texte doit tenir). |
| TP-37 | Un thème `codes` : plusieurs QR/barcodes dans le texte | render-themes | done | Merged `bd77cdc` : thème `codes`, lignes `qr:`, `code128:`, `code39:`, `ean13:` rendues en symboles avec légende, le reste en texte ; 44 thèmes. |
| TP-38 | Le fantôme ne se déplace pas malgré la main | `ui/ghost.rs`, `ui/mod.rs` | done | Mergé `63d5e33`. Deux causes empilées : `Drag::x/y` sont locaux à l'élément (le fantôme suivait le pointeur, delta nul) → on prend `Drag::dx/dy` ; puis `memo::layout("stage")` répond `None` hors d'un build de vue (`rune/src/memo.rs:438,475`) et le `if let` avalait chaque Move → la taille de scène arrive maintenant en paramètre depuis `paper()`. Tests : `dragged_to` + `a_press_a_move_and_a_release_carry_the_ghost_in_the_room_it_was_given`. Vérification souris par l'utilisateur en attente. |
| TP-39 | « a file dialog is already open » après avoir rouvert le sélecteur | `ui/mod.rs` | done | Mergé `e95ac48` : le refus vient de Rune (un seul dialogue), notre callback l'affichait comme une erreur ; `is_busy_dialog` n'affiche plus rien pour ce message, les vraies erreurs restent. Test `a_second_dialog_request_is_not_an_error_worth_a_banner`. |
| TP-40 | Densité et typographie du tiroir | `ui/mod.rs` | done | Mergé `aa68f8e` : légendes en taille corps, `choice_fit` (plus de débordement des cartes), « Medium » entier, interrupteurs avec libellé à gauche, noms de vignettes complets sur deux lignes, air entre sections + pied de scroll. |
| TP-41 | Sortir les réglages du tiroir et les poser sous le papier | `ui/mod.rs` | done | Mergé `a0f6a95` : le tiroir ne garde que les galeries ; Look / luminosité / contraste / espace / rotation / miroir / reset / inversion sont sur une bande sous la scène, mêmes widgets et mêmes handlers. |
| TP-42 | `qa.ps1` annonçait un commit que le binaire ne contenait pas | `tools/qa.ps1` | done | Mergé `1d7f1bd` + `74d91e2`. Le label est calculé **une fois, avant** le build, et réutilisé après ; `-NoBuild` n'invente plus de commit (heure du fichier + renvoi à la fenêtre) ; après `Stop-Process`, on attend la fin du processus et on réessaie la copie 3 fois (sinon l'app restait fermée). |
| TP-43 | TK : le rendre animé quand on le déplace | `ui/ghost.rs`, `app.rs`, `main.rs` | in-flight | Demande utilisateur : en glissant le petit bonhomme, il doit y avoir du mouvement (balancement selon le geste, retour souple au lâcher, yeux qui suivent). Pure fonction de swing + décroissance amortie, `tick` dédié pour redessiner le temps de l'amorti. |
| TP-44 | Bouton Print **à côté** de l'imprimante (elle rétrécit sur un long ticket) | `ui/mod.rs` | queued | Demande utilisateur : quand le ticket est long l'imprimante rétrécit et le bouton sur le boîtier devient minuscule. Le sortir du boîtier, posé sur le côté de la scène, à taille fixe. |
| TP-45 | Voir le **rendu** pendant la frappe, et arrêter le saut | `ui/mod.rs`, `ui/write.rs`, `app.rs` | queued | Bug + demande utilisateur : chaque touche fait sauter la page (re-fit + régions recalculées) et la boîte d'édition affiche une écriture d'interface au lieu du rendu du thème. Geler la géométrie pendant l'édition (re-fit au `stop_editing`), ancrer la boîte, et montrer l'encre du thème. |
| TP-46 | TK explique chaque onglet quand on y va | `voice.rs`, `app.rs`, `ui/mod.rs` | in-flight | Demande utilisateur : arriver sur Terminal ou Images doit faire dire à TK quoi faire là. `voice::mode_hint`, `App::switch_mode`, 12 s de conseil puis les vannes habituelles. |
| TP-47 | Une petite ombre sous TK | `ui/ghost.rs` | in-flight | Demande utilisateur (le mascotte s'appelle T-Kay / TK) : la bulle a une ombre, le visage en papier non. Ombre douce et discrète, sans rectangle visible derrière les bords déchirés. |
| TP-48 | README à jour | `README.md` | done | Mergé `f6e966a` : 44→45 thèmes, tiroir/galeries, bande de réglages sous le papier, TK, thème `codes`, `tools/*`, licence MIT, scripts `make_*` disparus. |
| TP-49 | Faire tourner les animations à 60/120 fps | `app.rs` | in-flight (preuve) | Cause : `tick_interval` ne redessinait qu'à 30 fps, et **12,5 fps** pour le simple flottement du fantôme. Paliers `frame_step` : 8 ms quand une main tient quelque chose, 16 ms pour le reste qui bouge, rien au repos. |
| TP-50 | CI rouge sur les trois systèmes | `.github/workflows/ci.yml`, `theme.rs` | in-flight | Trois bugs réels : `libxkbcommon` manquant sous Linux, un test de typographie qui dépend d'une police absente du runner Windows, panics en cascade sous macOS. Plus : la CI ne tourne plus à chaque push (PR + `workflow_dispatch` seulement, `concurrency`). |
| TP-51 | Release GitHub pour cette version | `gh`, tag `v0.1.0` | queued | Après CI verte : tag `v0.1.0`, `release.yml` fabrique l'installateur Inno + le zip portable et publie la release. `release.yml` et `installer/tronic-printer.iss` existent déjà et n'ont jamais tourné. |
| TP-52 | Un vrai navigateur de thèmes et d'images | `ui/mod.rs`, `app.rs`, `gallery.rs` | in-flight | Demande utilisateur : recherche, filtres par famille, tri (favoris / récents / A→Z), grandes vignettes, panneau au-dessus de la scène, états vides. |
| TP-53 | Print sur le boîtier, jauge de batterie, qualité de réception | `ui/mod.rs` | in-flight | Régression signalée : Print et la pastille sont toujours au pied de la scène. Ils retournent **sur le boîtier** par défaut, passent **à côté** quand l'imprimante devient petite, et glissent entre les deux (même clé de layout). Batterie dessinée (jauge colorée), 4 barres de signal depuis `s.rssi`. |
| TP-54 | Espace avant **et** après l'impression, pour tous les types | `settings.rs`, `app.rs`, `jobs.rs`, `mcp.rs` | in-flight | `space_before_mm` n'existe que pour les images ; on généralise : réglage persistant, rangées blanches en bas du bitmap composé (aperçu = impression), paramètre de job `space_after_mm` 0-50. Le contrôle dans la bande de réglages viendra après (dépend de `ui/mod.rs`). |
| TP-55 | Découper `src/ui/mod.rs` et `src/app.rs` pour travailler à plusieurs | `src/ui/*`, `src/app/*` | queued | Demande utilisateur : le programme doit être découpé pour que plusieurs agents travaillent en parallèle. Cible : `ui/{top_bar,stage,drawer,settings_strip}.rs` + `ui/mod.rs` réduit à l'assemblage et aux helpers partagés ; `app/` en blocs `impl App` séparés (ghost, print, gallery, themes). Socles A1c/A2 mergés dans main (non commité) sur `ui/mod.rs`/`app.rs` ; découpage toujours à faire, ordre inchangé (après TP-52, TP-53, TP-54). |
| TP-25 | La tagline sous TRONIC doit **monter du bas** (révélation verticale), pas se taper lettre à lettre | `ui.rs`, `app.rs` | jamais fait, deux échecs de workers |
| TP-29 | Typographie WYSIWYG par partie (police, taille, effet imprimable), **tous les thèmes**, par familles, poignées autour de la page | `theme.rs`, `theme/*`, `ui.rs` | le plus gros chantier |
| TP-21 | Boîtes d'écriture **tournées** pour `flight`, `train-old` (corps) et `banner` | `travel.rs`, `ui.rs` | décision utilisateur |
| TP-16 | États explicites restants : `TerminalSession`, `Link::Online { health }`, `McpEndpoint` | `term.rs`, `app.rs`, `mcp*.rs` | batches 3 à 5 de l'audit |
| TP-01 | XBackBone : galerie d'URLs de partage (lecture seule) | `xbackbone.rs`, galerie | PR #1 ouverte, jamais mergée |
| TP-02 | Linux/macOS : la CI a tourné, il manque un **vrai run** sur les deux systèmes | — | rien n'a jamais été lancé là-bas |
| TP-03 | Icône dans la zone de notification : statut de l'imprimante au survol, clic = rouvrir la fenêtre | plateforme (Windows) | ready | Décision utilisateur : pas de mini-fenêtre de dépôt pour l'instant. Icône de notification (Shell_NotifyIcon, le crate `windows` est déjà là pour `chrome.rs`) sur un thread dédié avec fenêtre cachée : infobulle = connecté/batterie, clic gauche = montrer et mettre au premier plan la fenêtre existante (`find_window`), clic droit = menu Ouvrir / Quitter. Si le X peut cacher au lieu de quitter sans casser Rune, on le fait ; sinon on le dit et on garde le X actuel. Windows uniquement. |
| TP-05 | Le petit espace résiduel entre deux lots du terminal live | `app.rs`, `term.rs` | branche `orch-live-gap`, à reprendre |
| TP-06 | Thèmes utilisateur : zones d'écriture déclarées (`"region": "champ"`) | `theme/custom.rs` | branche `orch-custom-regions` |
| TP-07 | Textures de ticket (trame, tache de café, tampon, perforation, coin corné) | `theme/*`, `fx.rs` | branche `orch-ticket-effects` |
| TP-10 | Docs : plus aucune mention des anciens scripts `tools/make_*` | `README.md`, `themes/README.md` | à vérifier, rien trouvé pour l'instant |
| TP-09 | Trouvailles des relecteurs (bugs, UI/UX, perf) | — | à répartir dans les items ci-dessus |
| TP-04 | Format de la réponse papier `10 FF 40` | `protocol.rs` | **bloqué** : il faut l'imprimante avec et sans papier, et l'utilisateur |
| TP-56 | Deuxième imprimante : découverte par type + choix de l'appareil | `ble.rs`, `protocol.rs`, `app.rs`, `voice.rs` | in-flight | Mergé : `a2f9790` (`Kind::{Pocket,Label}`, tous les appareils Tronic vus, tri par signal) puis `f982552` (`preferred`/`preferred_kind`, le worker se connecte à l'appareil choisi sans repli, `App::print` refuse une étiquette et TK le dit). **Trou restant réduit par A1c** (feat/fx-revamp non commité) : `flush_terminal` passe maintenant par `on_a_label_printer` ; restent `print_once` (CLI/MCP) et `can_print` (bouton Print non éteint). À fermer avant que le mode Étiquettes existe. |
| TP-57 | Mode Étiquettes : 112 × 240 points, coins arrondis, une étiquette par impression | `ui/*`, `render/*`, `app.rs` | queued | Décisions utilisateur : une impression = **une** étiquette (pas de série) ; la surface est un rectangle **à coins arrondis** donc le contenu est masqué dans une zone utile arrondie ; une image se recadre dans une fenêtre au format 14:30, déplaçable derrière la fenêtre dans l'aperçu, tramée en direct. Le boîtier a son propre dessin (galet, bouton rond à anneau LED, TRONIC vertical, tiroir au dos, barre crantée en haut). Socle A3 (crop 14:30) mergé dans main (non commité) ; câblage UI `pic_opts.crop` non fait ; mode complet (B/C/D) pas démarré. Dépend de TP-58. |
| TP-58 | Le profil papier remplace les 384 points codés en dur | `protocol.rs`, `render/*`, `app.rs` | queued | 13 références dans 8 fichiers. Objectif : une largeur par appareil (384 pour la 5890, 112 pour les étiquettes), un `Bitmap` qui porte sa largeur, et l'étiqueteuse en continu vs étiquette + entre-deux. Socles A1c (print-path) et A3 (render) mergés dans main (non commité) ; profil papier (largeur par appareil, Bitmap portant sa largeur) pas encore implémenté. Nécessaire avant TP-57. |
| TP-59 | Étiqueteuse : protocole de la DP-L13 | `protocol.rs`, sonde `examples/labelprobe.rs` (worktree `bleprobe`) | **protocole d'impression établi** ; calage encore ouvert ; socles A1c/A2/A3 mergés (non commité), B/C/D pas démarrés | Vérifié sur l'appareil, à l'impression : activation `10 FF F1 03` + 12 zéros, bandes de 24 lignes en `1D 76 30 00 0E 00 18 00` + 336 octets (112 points de large), un crédit par paquet de 180 B, stop `10 FF F1 45`. Mesure du motif `--ladder` (photo + règle 1:100, 14,2 px/mm) : blocs de 3,0 mm, blancs de 3,0 mm, pas de 6,0 mm → **8 points/mm confirmé**, contenu sur **une** étiquette, 1,3 mm de marge en haut, 3 mm en bas. Un seul défaut observé : l'entraînement a glissé de ~1,2 mm (10 lignes) sur le 5e bloc. **Calage : négatif, testé.** `1D 0C` et `1F 11 51`+`50` n'alignent pas ; `10 0C`+`1B 4A 28` en fin de job ramène le départ de 13,7 à 5,9 mm du bord ; `1F 11 11 nn` (recul) est accepté mais ne ferme pas l'écart. **`10 FF 40` ne voit pas l'interstice** : balayage `activated_gapscan --step 8 --count 60` (60 mm) → `00` sur les 60 pas, aucun basculement. Conclusion : pas de détection de bord possible par le capteur. Décision produit à prendre : calage manuel (bouton « avancer à l'étiquette ») + fin de job `10 0C`/`1B 4A 28` en best effort, ou mode Étiquettes assumant un offset. Voir `run\research_dpl13.md`. |

## Session « étiquettes » (2026-11-11) — TP-60 à TP-75
Suite de la fournée étiquettes, ajoutée sans rien retirer des tables ci-dessus. `session` entre parenthèses
quand un worker travaille déjà dessus.

| id | item | fichier | état |
|---|---|---|---|
| TP-60 | Découper `src/ui/mod.rs` et `src/app.rs` en modules pour que plusieurs agents travaillent sans se marcher dessus : `ui/{top_bar,stage,drawer,panels,settings,ghost,write}` + `ui/mod.rs` réduit à l'assemblage, `app/{mod,print,gallery,themes,device,editor,effects}` en blocs `impl App`. Reprend TP-55. | `src/ui/*`, `src/app/*` | **priorité haute**, queued — purement mécanique, tests verts à chaque lot |
| TP-61 | Trois zones dans la scène (Thèmes \| scène \| Printer+Print), suppression du tiroir latéral | `src/ui/mod.rs`, `src/app.rs` | **en cours** (`ses_e33541885`) |
| TP-62 | Refonte galerie/thèmes : grille 2 colonnes, noms de fichiers masqués, recherche, familles repliables, sections Favorites/Recent/All | `src/ui/mod.rs`, `src/gallery.rs`, `src/app.rs` | queued — reprend TP-52 |
| TP-63 | Effets graphiques des étiquettes (cadres, bandeaux, icônes étoile/cœur/feuille/flocon) | `src/render/theme/effects.rs`, `src/render/label.rs` | **en cours** (`ses_e33526cf0`) |
| TP-64 | Étiquette qui recouvre le flanc du boîtier (fente en retrait) — coller l'étiquette au bord droit du corps | `src/ui/*` | queued |
| TP-65 | Retour à une pocket avec un thème label sélectionné → doit reprendre un thème pocket | `src/app.rs`, `src/render/theme.rs` | queued — trou logique |
| TP-66 | Scène `label-online` affiche encore le statut « label unprintable » alors que les thèmes label s'impriment | `src/main.rs`, `src/ui/mod.rs`, `src/voice.rs` | queued |
| TP-67 | `run/QA.md` pas mis à jour pour la fournée étiquettes (checklist française) | `run/QA.md` | queued — `run/` est git-ignoré, à refaire à chaque passage |
| TP-68 | `retro.rs` (`dot-matrix`, `telegram`) imprime `today()` en dur ; le hash n'est stabilisé que par l'horloge épinglée en test | `src/render/theme/retro.rs` | queued |
| TP-69 | Ajouter les 4 étiquettes restantes (Wi-Fi, Prix, Ex libris, Avertissement) | `src/render/label.rs`, `src/render/theme.rs`, `src/jobspec.rs` | queued |
| TP-70 | Migration JSON de tous les thèmes (plan validé : parité pixel, schéma v2, registre d'ids, familles) — socle parité 52 + Rhai déjà fait | `src/render/theme.rs`, `src/render/theme/*`, `themes/*.json` | queued — gros chantier, reprend la page `kp-842b22d4d31f4545b1b982db3da05b84` |
| TP-71 | Merger `main` (`f43c9d5`, PR #4) dans `feat/fx-revamp` ; pousser la branche | branche `feat/fx-revamp` | queued — **accord utilisateur requis avant le push** |
| TP-72 | Nettoyer les restes `DrawerSpace` + documenter/retirer le drapeau dev `--print-label` | `src/app.rs`, `src/main.rs`, `src/ui/mod.rs` | queued — dépend de TP-61 |
| TP-73 | Thèmes label et texte vide (`body_optional`) — décider si Print refuse ou imprime les champs | `src/render/theme.rs`, `src/app.rs` | décision à prendre |
| TP-74 | Note longue du badge coupée par `Label::finish` (troncature à 112 lignes) | `src/render/label.rs` | queued — bug |
| TP-75 | Démarrage : chooser imprimante — scan automatique, état vide, ne jamais se connecter sans choix | `src/app.rs`, `src/ble.rs`, `src/ui/mod.rs` | **déjà fait, à vérifier à l'écran** |
| TP-76 | Convertir les 15 étiquettes restantes au moteur SVG | `assets/labels/*.svg`, `src/render/svg.rs`, `src/render/theme.rs` | **fait/mergé** `83a8215` : 17/17 étiquettes SVG + `svg_ticket` comme `Theme::Receipt` avec régions écrivables. 403 tests verts. |
| TP-77 | Mise en page demandée : thèmes au-dessus, cadres translucides supprimés, réglages Texte à droite, TK libre hors scène | `src/ui/mod.rs`, `src/ui/ghost.rs` | **fait/mergé** `ee913aa` : bande de thèmes au-dessus de la scène, colonne de réglages toujours visible, `Room` de TK dans la fenêtre hors touche Print. 403 tests verts. Écran non vérifié. |
| TP-78 | `run\QA.md` en français + `HANDOFF.md` remis à jour | `run\QA.md`, `HANDOFF.md` | **fait** (non commité, `run/` est git-ignoré) : checklist 2026-11-13 en trois sections + liste « Non vérifié ». |

## Fait et mergé (ne pas refaire)
TP-08, TP-11, TP-13, TP-14, TP-15, TP-17, TP-18, TP-19, TP-22, TP-27, et les lots
`ticket-formulaire` (31b50d5), `scène d'abord` (b145feb), `effets par famille` (ac55615),
`fantôme volant` (7f32f20), `version` (8e3c7f6 + 61928c0), `build verrouillé` (8bd6b06),
`veilleur` (0a6c8d7), `boarding` (19e14da), `papier qui monte` (fc48547).

## Avant de commencer un item
1. `git worktree list` : une branche porte peut-être déjà le travail.
2. Un seul agent par fichier partagé (`ui.rs`, `app.rs`, `main.rs`, `theme.rs`).
3. Brief court, code d'abord, preuve = `git diff` + commandes, jamais un résumé.
4. **Aucun worker ne lance `git reset`, `checkout`, `restore`, `stash` ni `clean`.** L'orchestrateur
   seul commit. Un `git reset` lancé le 2026-11-14 a effacé tout le travail non commité du jour.

## File du 2026-11-14 (refonte `feat/fx-revamp`, #166 `f24db06`)
- **Incident** : `git reflog` montre `reset: moving to HEAD` sur `f24db06`. Ont disparu : TP-100
  (`style.rs`, `ui/mod.rs`), ce que TP-99 avait écrit dans `app.rs`/`ble.rs`, et les notes de ce
  fichier. Rien de commité n'a bougé, la QA reste `#166`. Un diff vide n'est donc pas une preuve de
  fabrication : c'est le reflog qu'on lit d'abord.
- **TP-98 `done` (`21bb5d4`)** — `box_text_size` : `s.text_opts.px` pour le corps du thème Plain,
  `(h / 2.3).clamp(15, 40)` pour un corps dessiné par le thème, `(h * 0.62).clamp(15, 26)` pour les
  champs. C'était 22 pt fixes : l'aperçu montrait une ligne fine là où le papier en sortait deux,
  plus grosses. `src/ui/write.rs`.
- **TP-98b `done` (`21bb5d4`)** — le `mut` manquant du troisième test (E0596), corrigé seul.
- **TP-98c `done` (`b75a3e9`)** — la formule `h / 2.3` du corps dessiné donnait 40 pt sur Complaint :
  le texte du champ débordait sur l'encre du ticket. Retour à 22 pt fixe, et la boîte **découpe** son
  contenu (`.clip_rounded(4.0)`).
- **TP-100b `done` (`21bb5d4`)** — l'état « connecté » en **bleu** (`style::linked()`, `0x3a8bff`) au lieu de
  `mint()` : la LED du boîtier est bleue quand un client est connecté. `src/ui/mod.rs`, `src/style.rs`.
- **TP-99 `done` (`9793f17`)** — au démarrage, se connecter à la première imprimante détectée même sans
  imprimante mémorisée (`Cmd::Connect(None)`), et `pick_target` retombe sur le plus fort du scan quand
  aucun Pocket n'y est. `src/app.rs`, `src/ble.rs`.
- **TP-95 `done` (`6a309e7`)** — deux passes : la première baissait `dim()` à 4,6:1 pour ses cinquante
  usages (non) ; gardée : `dim()` inchangé, `dim_soft()` opaque calé au plancher 4,5:1 pour les deux
  seuls endroits qui fadaient (touche Print désactivée, numéro de version), et `control_border()`
  (blanc 16 %) posé dans le kit comme anneau des boutons sombres.
- **TP-101 `done` (`c15e73e`, QA `#171`)** — scène rééquilibrée par HY4 Flash : `STAGE_FOOT_GAP` (10 pt)
  remplace le padding bas de la scène, `stage_group_w`/`stage_pads`/`machine_scale` nomment la
  géométrie, le groupe prend la largeur du plus large des deux et se centre par `ml`, et le boîtier
  cède à la **largeur** de la scène autant qu'à la hauteur (le `fit` du ticket n'est jamais touché).
  Captures `run\z-*.png` (avant : `run\y-text.png`) : boîtier plus grand, ticket posé plus bas, écart
  boîtier → pied resserré. 416 tests verts, dont `the_group_is_centred_and_its_footer_stays_close`.
- **Reste sur TP-101** : `stage_foot_gap()` n'est utilisé que par son test (le champ `out.gap` prend
  `STAGE_FOOT_GAP` directement) — à raccorder pour éteindre l'avertissement dead-code.
- **Modèles (soir du 2026-11-16)** : HY4 Flash (`opencode-go/hy4-flash-free`) est le worker par défaut.
  **Le local `bc250` est arrêté sur demande de l'utilisateur** — s'il n'y a plus de gratuit, on s'arrête
  et on demande, au lieu de repartir sur le local.
- **TP-102 `done`** — `run\QA.md` réécrit pour `#170` (checklist française : aperçu = papier, connexion
  bleue et auto, lisibilité, invariants de mise en page).
- **QA `#170`** (`6a309e7`, 415 tests) — capture de saisie relue : boîte de 22 pt tenant deux lignes
  dans son cadre, encre du ticket intacte, pastille au-dessus à droite, lampe du boîtier bleue.
- **Modèles** : gratuits revenus (sonde `opencode/flint-40b-free`), ils passent devant ; le local
  `bc250/Qwen3.6-35B-A3B-UD-IQ2_XXS` reste le secours. Aucune session gratuite ou locale réutilisée.
- **2026-11-14 (soir)** : `opencode/flint-40b-free` a de nouveau rendu « Free usage limit reached » au
  milieu de TP-101 (rien n'a été écrit dans l'arbre, vérifié par `git status`). Retour au local pour
  cette tâche, et sonde de nouveau les gratuits avant l'item suivant au lieu de supposer.

## File du 2026-11-16 (HY4 Flash, `#171` `c15e73e`, 416 tests)
- **Modèle** : `opencode-go/hy4-flash-free` par défaut (choix utilisateur). **Local `bc250` arrêté sur
  demande de l'utilisateur** : s'il n'y a plus de gratuit, on s'arrête et on demande.
- **TP-101 `done`** — scène rééquilibrée : `STAGE_FOOT_GAP` remplace le padding bas, groupe calé sur le
  plus large de {boîtier, ticket} et centré par `ml`, boîtier qui cède à la largeur comme à la hauteur.
  Reste : `stage_foot_gap()` utilisé seulement par son test (avertissement dead-code).
- **TP-101b/101c** — le local avait rendu deux fois rien puis un no-op ; HY4 Flash a fait le vrai travail
  en une passe (avec un dépassement d'étapes, mais diff complet et tests verts).
- **TP-21 `rayé`** — vérifié sur `run\a-write-flight.png` : la boîte tombe juste sur le champ d'un billet
  tourné. Ce n'était pas un reste à faire.
- **TP-105 `done` (`b1d1e6b`)** — `HANDOFF.md` figé sur `#171` (état vrai, cinq commits, backlog à quatre
  items) et `run\QA.md` section `#171`. Coquille à corriger ligne 9 : « la cède la place à la scène ».
## Nuit du 2026-11-16 → 17 (étiquettes, ticket de caisse)
- **Constat sur les 17 étiquettes** (240 × 112 points, étiquette 30 × 14 mm, 1 point = 0,125 mm) :
  les légendes sont toutes entre **14 et 17 points** (1,7–2,1 mm) et les titres vont de **24 à 52**
  sans logique. Six designs n'ont aucun élément dominant : `exlibris` 24, `address` 19/18/18,
  `frozen` 28, `financial` 28, `soy` 30, `ticket` 30. C'est la critique à retenir : sur 14 mm de haut,
  il faut un seul gros mot (≥ 40 points = 5 mm) et au plus une légende lisible (≥ 20 points = 2,5 mm).
- **Règle de design posée** : titre ≥ 40 et ≤ 52, légende ≥ 20 ou supprimée, rien à moins de 8 points
  d'un bord, aucun trait sous 3 points, une seule décoration, personnalité du thème conservée.
- **TP-107** — test `label_sheets` : planche contact des 17 étiquettes en orientation de lecture
  (240 × 112 à 2×), pour les juger côte à côte. Avant ça, aucune revue visuelle n'existait.
- **TP-108a / 108b** — application de la règle sur les 17 fichiers, en deux lots de fichiers disjoints.
- **TP-104b `fait`, à vérifier** — ticket de caisse : PAID flotte entre TOTAL et le montant, le pied
  passe au-dessus de la dentelure, l'adresse a sa boîte. Reste **TP-104c** : « SELF-CHECKOUT 07 »,
  la ligne de chiffres et « THANK YOU » sont à 10–12 points (1,2–1,5 mm) et se lisent comme des taches.

## Pictogrammes sur les tickets (2026-11-17, suite)
- **Décision utilisateur** : réutiliser un jeu existant, pas inventer. `assets/icons/` porte 24 SVG de
  **Bootstrap Icons** (MIT, `LICENSE` incluse, variantes pleines). Six ont été échangées pour passer
  la porte d'encre 8–70 % en 1 bit (`arrow-right` → `arrow-right-circle`, `book-fill` → `book-half`,
  `clock-fill`/`check-circle-fill`/`emoji-smile-fill`/`x-circle-fill` → variantes cerclées).
- **Correction de fond** : la ligne « aucun glyphe Unicode comme icône » de `DESIGN.md` venait de moi,
  pas de l'utilisateur. Remplacée : icônes d'interface depuis `rune_kit`, icônes imprimées depuis
  `assets/icons/`, une fonte système n'étant qu'un secours.
- **Moteur** : `svg::ICONS` (24 paires `include_str!`), `icon_bitmap(name, dots)` (8–128 points, erreur
  propre), `Page::icon(name, dots)` centré entre les marges. **426 tests** puis 428.
- **Emplacement libre** : clé `_icon` sur tous les tickets de poche — une ligne de 40 points sous le
  ticket, 4 points d'air, jamais sur l'encre ; rien sur étiquettes, Image, Codes, feuille blanche.
- **UI** : pastilles d'images dans la carte Theme settings (mode Texte) + croix « aucun ». Deux passes
  de correction : vignettes ajustées dans la pastille (elles étaient rognées), 22 puis 24 points de
  large pour tenir en trois lignes au lieu de quatre, et la croix repassée en encre papier (elle était
  blanche sur crème, donc invisible).
- **Reste** : les cases déclarées par thème (reçu près du TOTAL, coupon près du titre) ; et l'inspiration
  à reprendre des captures de l'utilisateur, qu'il doit ré-envoyer (elles ont été perdues à la compaction).
## Bilan des étiquettes (`b237fc8`)
- **TP-107 `done`** — test ignoré `label_sheets` dans `src/render/svg.rs` : planche contact des 17
  étiquettes en orientation de lecture, 240 × 112 à 2×, une colonne. Commande :
  `THEME_SHEETS=dir` + `test label_sheets -- --ignored` (en PowerShell, passer les args en tableau,
  sinon le `--` est avalé). C'est l'outil de revue qui manquait.
- **TP-108a/b `done`** — les 17 SVG : grande ligne 40–52, légende ≥ 20, traits ≥ 3 points, marges 8.
  Six designs n'avaient aucun dominant (exlibris 24, address 19/18/18, frozen 28, financial 28,
  soy 30, ticket 30).
- **TP-110 `done`** — agrandir a fait déborder les mots longs (`SOURDOUGH` → « SOURDOUGI », etc.).
  `render_svg` lit maintenant `data-fit="x0,y0,x1,y1"` sur le `<text>`, dessine la ligne seule sur
  papier blanc, et descend par paliers (1.0, 0.92, 0.85, 0.78, 0.72, plancher 22) jusqu'à ce que
  l'encre quitte les bords de la boîte. Résultat mesuré : SOURDOUGH 34, Alex Dupont 28,8,
  SOY SAUCE 31,2, GREEN PEAS 28,8 ; MILK garde ses 46. 419 tests verts, dont 3 sur ces mots.
- **TP-111 `done` (`f1f0194`)** — `DESIGN.md` a sa section « Stickers » : canevas et unités, planchers
  de taille, marge 8, trait ≥ 3, une seule décoration, rétrécir plutôt que couper, planche contact.
- **TP-112 `en cours`** — `danger` : rayures + triangle + FRAGILE + « Do not drop » = quatre niveaux
  sur 14 mm ; il en reste au plus deux.
- **Reste à faire après** : rebuild QA (le ticket de caisse n'a pas encore été vu avec ses légendes
  à 16/14/14), puis `HANDOFF.md`/`run\QA.md` sur la nouvelle build.
