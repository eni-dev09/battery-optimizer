# Battery Optimizer

Optimiseur d'autonomie pour ordinateurs portables, conçu pour **prolonger la batterie sans
abîmer, casser ou dégrader la stabilité** du PC. Application desktop
[Tauri](https://tauri.app/) + moteur **Rust** pur et testé, interface **React/TypeScript**.

> Optimisations système réelles sur **Windows** et **macOS** (partiel). **Linux** : lecture de la
> batterie uniquement, aucune optimisation appliquée. Voir [Ce qui est réellement appliqué](#ce-qui-est-réellement-appliqué).

---

## Ce que fait le logiciel

- Analyse la machine et construit un plan d'optimisation **en lecture seule** (aucune modification).
- Lit la **télémétrie batterie** (capacité, santé) en lecture seule. Si une valeur ne peut pas être
  lue, l'interface affiche « — » avec une explication ; aucune valeur n'est inventée.
- Propose des actions standard, **sûres et réversibles**, selon la plateforme :
  - éteindre l'écran après 5 min sur batterie (Windows, macOS) ;
  - mettre le PC en veille après 10 min sur batterie (Windows, macOS) ;
  - plancher de performance processeur prudent (Windows uniquement) ;
  - passer au schéma d'alimentation « Économie » (Windows uniquement).
- **Applique uniquement après action explicite**, en sauvegardant chaque valeur modifiée.
- En cas d'échec ou d'invite, **annule automatiquement** les modifications (rollback).
- Fournit un **rollback manuel** pour restaurer les valeurs sauvegardées.
- Affiche le résultat détaillé réglage par réglage (appliqué / ignoré / échec / annulé).

### Ce que le logiciel ne fait jamais
- Aucune modification du **BIOS/firmware**.
- Aucun **undervolting / overclocking / underclocking** matériel.
- Aucune désactivation de **services système critiques**.
- Aucun changement **irréversible** (toutes les actions sont réversibles).

---

## Sécurité et fiabilité

- **Validation de sécurité** : liste blanche des clés de réglage ; toute clé inconnue ou
  interdite (BIOS, firmware, undervolt, service critique, bootloader…) est refusée.
- **Snapshot / rollback** : avant chaque application, les valeurs actuelles sont mémorisées ;
  un échec entraîne le retour à l'état initial.
- **Idempotence** : réappliquer ne modifie pas les réglages déjà à la cible.
- **Mode simulation** : « Analyser » ne modifie rien ; « Appliquer » est explicite.
- **Journal persistant** : chaque scan, application et rollback est écrit en JSONL (append-only)
  dans le dossier de données de l'application (`logs/journal.jsonl`), avec rotation à 5 Mo
  (10 fichiers au maximum) et permissions restreintes sous Unix. Un échec d'écriture est affiché.
- **Rollback après redémarrage** : le snapshot est conservé en mémoire. Après redémarrage de
  l'application, le rollback automatique n'est plus disponible ; utilisez les options d'alimentation
  du système.
- **Confirmation** : « Appliquer » et « Annuler » demandent une confirmation explicite.

---

## Installation

### Depuis les Releases (recommandé)
Téléchargez l'installeur correspondant à votre système depuis la page
**Releases** du dépôt (produit par la CI) :

- Windows : installeur `.exe`/`.msi` (x64, et ARM64 si disponible).
- macOS : `.dmg` (Apple Silicon / Intel, ou universel selon build).
- Linux : `.AppImage`, `.deb` et/ou `.rpm`.

> Windows/macOS : certaines optimisations nécessitent des droits d'administrateur.
> Lancez l'application **en tant qu'administrateur** pour appliquer les réglages système.

### Depuis les sources
Prérequis : Rust (MSRV 1.77+), Node 20+, npm.

```bash
npm ci
npm run build          # construit le frontend (dist/)
cargo test --workspace # moteur (29 tests) + journal (6 tests)
cargo build -p battery-optimizer
```

Sous Linux, `cargo` a besoin des bibliothèques GTK/WebKit2 (`libgtk-3-dev`,
`libwebkit2gtk-4.1-dev`, `librsvg2-dev`, `libayatana-appindicator3-dev`).

Pour l'installeur/emballage :

```bash
npm run tauri build
# ou
npx tauri build
```

---

## Utilisation

1. Lancez l'application.
2. Cliquez sur **Analyser** (lecture seule).
3. Revoyez les actions, les badges **Sûr / Modéré** et **Réversible**.
4. Cliquez sur **Appliquer les optimisations**.
5. En cas de problème : **Annuler (rollback)** pour restaurer les valeurs sauvegardées.

Le résultat détaillé indique, par réglage, s'il a été appliqué, ignoré (non pris en charge par
l'adaptateur), échoué, ou annulé.

---

## Développement

### Structure
```
BatteryOptimizer/
├─ Cargo.toml                  # workspace Rust
├─ battery-core/               # moteur pur (testé, sans dépendance système)
│  ├─ src/model.rs             # faits système, actions, plan
│  ├─ src/plan.rs              # construction du plan (par plateforme)
│  ├─ src/safety.rs            # liste blanche / clés dangereuses
│  ├─ src/engine.rs            # apply + snapshot + rollback (trait Adapter)
│  ├─ src/telemetry.rs         # parseurs purs de la télémétrie batterie
│  └─ tests/                   # core_tests.rs (11) + telemetry_tests.rs (18)
├─ src-tauri/                  # application Tauri
│  ├─ src/platform.rs          # sondes et adaptateurs Windows / macOS / Linux
│  ├─ src/journal.rs           # journal JSONL, rotation, permissions
│  ├─ src/commands.rs          # IPC scan/apply/rollback/get_logs
│  ├─ tauri.conf.json
│  └─ capabilities/
├─ src/                        # frontend React + TypeScript + Vite
├─ scripts/generate-icons.mjs  # génération des icônes
├─ .github/workflows/          # CI + Releases multi-plateforme
└─ README.md
```

### Architecture
- **battery-core** : logique pure (plan, sécurité, exécution, rollback) via un trait `Adapter`
  abstrait. Aucun appel système : entièrement testé.
- **src-tauri** : adaptateurs plateforme (`powercfg` sur Windows, `pmset` sur macOS) et
  commandes IPC. L'état mémorise le dernier snapshot pour le rollback.
- **Frontend** : tableau de bord, appliquer/annuler, affichage des résultats.

### Tests
- `core_tests.rs` (11) : plan non vide avec batterie, plan vide sans batterie, omission du
  changement de schéma si déjà Économie, refus des clés dangereuses/inconnues/irréversibles,
  validation du plan généré, application, rollback, idempotence, rollback automatique après échec.
- `telemetry_tests.rs` (18) : fixtures Windows, macOS et Linux ; champs manquants ou invalides
  (jamais 0 ni 100 par défaut) ; retrait de Wi-Fi/Bluetooth/multimédia du plan et de la liste blanche.
- `journal.rs` (6) : dates RFC 3339, aller-retour JSON avec caractères échappés, ordre et limite
  de lecture, rotation, lignes corrompues ignorées, permissions 0600/0700 (Unix).

**Limite de vérification** : ces tests ne couvrent pas les sondes PowerShell, `ioreg` et `pmset`
sur de vraies machines. Elles restent à valider sur Windows et macOS.

---

## Ce qui est réellement appliqué

| Réglage | Windows | macOS | Linux |
|---|---|---|---|
| Schéma d'alimentation « Économie » | oui (powercfg) | non | non |
| Extinction de l'écran sur batterie | oui (powercfg) | oui (pmset) | non |
| Veille sur batterie | oui (powercfg) | oui (pmset) | non |
| Plancher de performance processeur | oui (powercfg) | non | non |
| Wi-Fi, Bluetooth, multimédia | **non pris en charge** | non | non |

- **Wi-Fi / Bluetooth / multimédia** : retirés du plan. Aucun mécanisme fiable et réversible
  n'est implémenté ; couper le Bluetooth peut déconnecter des périphériques, il n'est donc pas
  proposé par défaut.
- **Linux** : lecture de la batterie (`/sys/class/power_supply`) uniquement. Aucune action
  n'est appliquée ; le bouton « Appliquer » l'indique sans rien modifier.
- **Télémétrie** : Windows (PowerShell/CIM, délai 5 s), macOS (`ioreg`, `pmset`), Linux (sysfs).
  Santé = pleine charge / capacité de conception. Une valeur absente reste « — ».

## Limites et roadmap

- **Signatures et auto-update** : non configurés. Les builds sont **non signés** tant qu'aucun
  certificat ni aucune clé n'est fourni.
- **Vérification des plateformes** : la compilation Windows et macOS et les sondes n'ont pas été
  exécutées sur de vraies machines dans la version actuelle ; la CI doit les confirmer.
- **Alimentation** : les actions sont proposées sur batterie, quelle que soit la source détectée.
- **Visuel** : pas de refonte graphique dans cette version ; le responsive sous 768 px n'est pas garanti.
- **Builds ARM64 / macOS universel** : gérés par la CI selon les runners disponibles.
- **Sécurité des dépendances** : `npm audit` signale des vulnérabilités du serveur de développement
  Vite 5 (esbuild, vite). Elles ne concernent pas le bundle livré. Le correctif impose Vite 8
  (changement majeur), à valider séparément.

---

## Licence

MIT. Voir `LICENSE`.