/**
 * Tous les essais de Trame d'un coup (2026-12-12, plan n°2 point 2) : avant, chaque banc se
 * lançait à la main avant une publication — un oubli suffisait pour publier une régression.
 *
 * Lance, l'un après l'autre (ils ouvrent chacun un Trame caché et un port de débogage) :
 *   - les tests d'interface (`tester-ui.mjs`, navigateur invisible, sans binaire) ;
 *   - les bancs du vrai binaire qui n'ont besoin que de la machine (serveurs locaux, sondes) ;
 *   - avec `--reseau`, ceux qui vont sur de vrais sites (icônes des accès…).
 * Affiche un tableau, et rend 1 si un seul essai rate. `faire-setup.mjs` l'appelle avant de signer.
 *
 * Un essai qui échoue est relancé UNE fois : certains bancs dépendent d'un geste simulé qui ne
 * prend pas toujours (le clic droit du rail replié d'`eprouver-bulles`, un plein écran quand un
 * jeu occupe l'écran) — mesuré le 2026-12-12, même instabilité sur 0.4.144. Une vraie régression
 * échoue deux fois ; un essai bon au second passage est signalé « instable ».
 *
 * Usage : node outils/tout-eprouver.mjs [--exe chemin\trame.exe] [--reseau]
 */
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ICI = path.dirname(fileURLToPath(import.meta.url));
const RACINE = path.resolve(ICI, "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const RESEAU = args.includes("--reseau");

/** [fichier, a-t-il besoin du binaire, a-t-il besoin d'Internet] */
const ESSAIS = [
  ["tester-ui.mjs", false, false],
  ["eprouver-filtre-rail.mjs", true, false],
  ["eprouver-epingles-favoris.mjs", true, false],
  ["eprouver-depot-nouveau-fil.mjs", true, false],
  ["eprouver-teinte-dynamique.mjs", true, false],
  ["eprouver-plein-ecran-modes.mjs", true, false],
  ["eprouver-journal.mjs", true, false],
  // Moteur WebView2 tué : relance avec la session, renoncement, sortie de pause.
  ["eprouver-moteur-arrete.mjs", true, false],
  ["eprouver-accessibilite.mjs", true, false],
  // Page Historique : Ctrl+H, pages sans rechargement, vrais titres, effacement.
  ["eprouver-historique.mjs", true, false],
  ["eprouver-rangement.mjs", true, false],
  ["eprouver-ajuster.mjs", true, false],
  ["eprouver-nouveautes.mjs", true, false],
  // Clic droit sur un onglet : menu entier, barre occupée ou extension ouverte comprises.
  ["eprouver-menu-onglet.mjs", true, false],
  // Chaque bouton et chaque raccourci promis par la Notice, deux fois, clic dans la page entre les deux.
  ["eprouver-fonctions.mjs", true, false],
  // Tous les menus, à quatre tailles de fenêtre : entiers, jamais coupés ni empilés.
  ["eprouver-menus.mjs", true, false],
  ["eprouver-bulles.mjs", true, false],
  ["eprouver-rappel-revue.mjs", true, false],
  ["eprouver-sans-cache.mjs", true, false],
  // Images absentes après un chargement : une relance sans cache, jamais au prix d'une saisie.
  ["eprouver-images-manquantes.mjs", true, false],
  // Onglet affiché vu par la fenêtre d'une extension, cookies factices, permissions, privé exclu.
  ["eprouver-cookies-extension.mjs", true, false],
  // Le même onglet vu par son service worker (Bitwarden), fenêtre ouverte puis refermée.
  ["eprouver-onglet-worker.mjs", true, false],
  ["eprouver-epingle-hors-site.mjs", true, true],
  ["eprouver-fenetre-autorisee.mjs", true, true],
  ["eprouver-icones-acces.mjs", true, true],
  // Serveur MCP : verrous, lecture, actions, navigation privée jamais vue (example.*).
  ["eprouver-mcp.mjs", true, true],
];

const resultats = [];
const debut = Date.now();
for (const [fichier, binaire, reseau] of ESSAIS) {
  if (reseau && !RESEAU) {
    resultats.push([fichier, "ignoré (sans --reseau)", 0]);
    continue;
  }
  const t0 = Date.now();
  process.stdout.write(`${fichier.padEnd(32)} … `);
  const lancer = () =>
    spawnSync(process.execPath, [path.join(ICI, fichier), ...(binaire ? ["--exe", EXE] : [])], {
      cwd: RACINE,
      env: { ...process.env, TRAME_BINAIRE: EXE },
      encoding: "utf8",
      timeout: 8 * 60_000,
      maxBuffer: 64 * 1024 * 1024,
    });
  // Dernière ligne utile : sur un plantage de Node, la ligne de l'erreur, pas « Node.js v25… ».
  const fin = (r) => {
    const lignes = `${r.stdout || ""}${r.stderr || ""}`.trim().split("\n").filter(Boolean);
    const erreur = lignes.findLast((l) => /^\w*Error\b|ECHEC/.test(l.trim()));
    return (r.status !== 0 && erreur) || lignes.pop() || "";
  };
  let r = lancer();
  let etat = r.status === 0 ? "ok" : null;
  let premier = "";
  if (!etat) {
    premier = fin(r);
    r = lancer();
    etat = r.status === 0 ? "ok (instable : bon au 2e passage)" : `ÉCHEC (code ${r.status ?? "délai dépassé"}, deux fois)`;
  }
  const duree = Math.round((Date.now() - t0) / 1000);
  const derniere = fin(r) + (premier && r.status === 0 ? ` — 1er passage : ${premier}` : "");
  resultats.push([fichier, etat, duree, derniere]);
  console.log(`${etat} (${duree} s) — ${derniere.slice(0, 120)}`);
}
const echecs = resultats.filter(([, etat]) => etat.startsWith("ÉCHEC"));
console.log(`\n${resultats.length - echecs.length}/${resultats.length} essais bons en ${Math.round((Date.now() - debut) / 1000)} s (binaire : ${EXE})`);
if (echecs.length) {
  console.log("Essais en échec :");
  for (const [f, etat, , derniere] of echecs) console.log(`  - ${f} : ${etat} — ${derniere}`);
}
process.exit(echecs.length ? 1 : 0);
