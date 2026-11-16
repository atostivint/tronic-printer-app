# Registry — Tronic Printer

One row per domain. `session` is the `sessionID` returned by the subagent tool; pass it back to
continue that domain instead of starting from scratch. `files` is the current conflict surface.

| domain | session | last item | files in play | status |
|---|---|---|---|---|
| ui | ses_e28dd13e7ffeeOk0iLc3j9GoO0 | **Refonte + système de design.** Mergé sur `feat/fx-revamp` : `832f5ff` (trois panneaux), `dc6b9a4` (tiroir unique, cartes), `700df4c` (carte de titre au-dessus du ticket), `3080b50` (passe de fit : colonne 320, rail 72, contrôles empilés, pastille fusionnée ; 405 tests). **Nouveaux fichiers racine** : `PRODUCT.md` (mode Operate, ton ludique, contraintes) et `DESIGN.md` (palette/tokens, échelle de texte, 3 rayons, rythme 8, règles de contrôles, motion, craft floor) — écrits d'après les réponses utilisateur (ludique partout, palette conservée, accent largement utilisé). **Skills installés** : `ui-ux-pro-max` et `pbakaus/impeccable@impeccable` (contexte projet chargé, mode Operate). **En cours TP-82** : Font en pastilles au-delà de 4 choix, plus de carte dans *Print settings*, pastille+caret en un seul contrôle, carte de titre dans tous les modes. Boucle de vérification : snapshot `--snap` lu par l'orchestrateur avant chaque merge. | src/ui/mod.rs, PRODUCT.md, DESIGN.md | TP-82 en cours |
| orchestrator | — | **TP-60** : découper `src/ui/mod.rs` et `src/app.rs` (`ui/{top_bar,stage,drawer,panels,settings,ghost,write}`, `app/{mod,print,gallery,themes,device,editor,effects}`) pour que plusieurs agents travaillent en parallèle. Priorité haute, purement mécanique, tests verts à chaque lot ; reprend TP-55. Nouvelle session à ouvrir au premier lot. | src/ui/*, src/app/* | à lancer, priorité haute |
| print-path | ses_e34c1b134ffeo9R03XjBkvl9AJ | Thème label en mode Texte : **fait** (sélection d'un thème 14×30 en Texte, un job = une étiquette, pas de série). Avant : A1c mergé/vérifié dans main (feat/fx-revamp, non commité) — `print`/`drain_gallery_queue`/`flush_terminal` via `on_a_label_printer()`, `tick_terminal` feed-only gardé, `send_job` en défense, tests label ajoutés, revue faite. Reste à trancher côté print : TP-73 (thème label + texte vide) et TP-65 (retour pocket avec un thème label). | src/app.rs, src/jobs.rs | mergé, revu ; TP-73/TP-65 ouverts |
| ~~print-path (archive)~~ | ses_e39da8580ffeAWvXfaAfcS9n20 | `a2f9790` (worker `beam-free`, sent back once): discovery sees every Tronic advertiser, `Kind::{Pocket,Label}` from the name prefix, dedup + RSSI sort, auto-connect still the strongest Pocket. `App::discovered` holds the list, nothing draws it yet | src/ble.rs, src/protocol.rs, src/app.rs | merged, UI selector next |
| render-themes | ses_e29bbaa16ffeXXnl7jMCr4jh8V | **TP-76 mergé dans `feat/fx-revamp`** (`09ced67` + merge `83a8215`) : 17/17 étiquettes SVG, `svg_label`/`svg_label3` ({{name}}/{{note}}/{{extra}}, XML-échappés), `svg_ticket` branché comme `Theme::Receipt` avec régions écrivables (store, address, date, body), `shop::receipt` gardé en `allow(dead_code)`. Feuilles relues par moi une par une (frozen recalé à 28, bandeau magasin à 30). 403 tests verts dans l'arbre principal. Le constructeur `Label` de label.rs n'est plus utilisé hors de ses propres tests. Reste : migrer les autres thèmes pocket (diner, pharmacy, coupon, fine…), décider du contenu perdu (adresse, CASH/CHANGE, tampon PAID, zigzag). | assets/labels/*.svg, assets/tickets/receipt.svg, src/render/svg.rs, src/render/theme.rs, src/render/theme/shop.rs | mergé, suite à décider |
| mcp-cli | ses_e489636aaffe5u1cKXLADxXhrI | TP-11 published: README + 6 screenshots, repo public, main pushed | README.md, docs/img/, LICENSE | done |
| platform | ses_e39f0f97dfferZu8YJECPwxL1d | `5df97ac` (worker `longcat-2.5-free`): the two font-dependent assertions now skip with a measured reason instead of failing — the travel layout test pins every other field so only the long values differ, the banner test probes the resolver before assuming two faces exist. Proven against DejaVu, a one-font folder and an empty font folder | src/render/theme/travel.rs, src/render/theme/banner.rs (tests only) | merged, real Linux runner still untested |
| infra (hors dépôt) | ses_e44e90116ffe3MgyBi27qNKdmv | TP-21 provider `bc250` migré en forme native v2 `providers` (13 modèles, timeouts, défaut `bc250/gpt-oss-20b-MXFP4`) | none (config globale OpenCode) | done |

## Model pool (decided with the user, 2026-11-08)
- **Orchestrator**: `opencode/deepseek-v4.1-flash-free` — triage, briefs, proof review, merges.
- **Workers**: the other free models, never a DeepSeek one. Free and tool-capable: `opencode/flint-40b-free`,
  `opencode/longcat-2.5-free`, `opencode/minimax-m3.1-flash-free`, `opencode/mimo-v2.6-flash-free`,
  `opencode/beam-free`, `opencode/inkling-2-small-free`, `opencode/iceman-free`,
  `opencode/nemotron-3.5-super-vl-free`, plus `opencode-go/{longcat-2.5,beam}-free`.
- Rotation, not habit: a proof-less or fabricated report means that model is not used again for the same
  kind of task (local models have fabricated both edits and green test output before).
- Paid models only if the user asks for them by name.
- **2026-11-14, the free quota came back**: probed with `opencode/flint-40b-free` (session
  `ses_e210406b4ffeNIejZgS3snsvqe`, `git log` + `git status` only) and it answered. Every new item
  starts on a free model; the local `bc250/Qwen3.6-35B-A3B-UD-IQ2_XXS` stays the fallback. Free and
  local children are never reused: a warm cache saves nothing on a model that bills no tokens.
- **2026-11-14, lost work**: `git reflog` shows `reset: moving to HEAD` on `f24db06` — a worker ran a
  destructive `git reset`, wiping every uncommitted edit (TP-100's `style.rs`/`ui/mod.rs`, TP-99's
  `app.rs`/`ble.rs`, this table's own notes). Nothing was committed away: the QA build stays `#166`.
  A report whose diff is empty is therefore not proof of fabrication until the reflog is read.
- **No worker may run `git reset`, `checkout`, `restore`, `stash` or `clean`.** They edit and build;
  only the orchestrator commits. Say it in every brief.

## Rules
- Fill `session` as soon as the first worker returns its `sessionID`.
- **Default worker model since 2026-11-16: `opencode-go/hy4-flash-free` ("HY4 Flash", free, variants
  none/high).** Chosen by the user. `opencode/hy4-flash-free` is the same model on the other provider.
  Free ⇒ never reuse a child session; launch a fresh child per task.
- **The local `bc250` models are off (user's call, 2026-11-16 evening).** Do not launch a `bc250/...`
  child again tonight, not even as a fallback. If every free model refuses, stop and ask the user
  instead of reaching for the local box. History: it returned three empty or no-op runs on TP-101.
- A dead or wrong session: clear the cell and start a new one. Never guess an ID.
- One active item per domain. Queue the rest in `inbox.md`.
- Update the row before replying to the user.
- After a compaction, this table is the memory: read it before triaging anything.
