#!/usr/bin/env node
/**
 * Banc des IMAGES MANQUANTES (2026-12-28, src/app/images.rs), sur le vrai binaire, fenêtre cachée,
 * sans réseau. Gmail restait sans icônes et F5 n'y changeait rien : après chaque chargement, Trame
 * regarde si les images sont là, le note au journal, et recharge UNE fois sans cache.
 *
 * Vérifie la relance, et surtout quand elle ne doit PAS avoir lieu : peu d'images absentes, page
 * lente, saisie en cours, page issue d'un formulaire, site déjà relancé pour rien.
 *
 * Les cas passent par groupes, chacun dans son Trame caché, en même temps : environ une minute.
 *
 * Usage : node outils/eprouver-images-manquantes.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19531);
const PORT_HTTP = 19533;
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64"
);
const suite = (n) => [...Array(n).keys()];
const pages = {}; // site -> demandes du document, par méthode
const pendues = [];
const serveur = createServer((req, res) => {
  const hote = req.headers.host.split(":")[0];
  const image = (genre, n) => `http://img-${hote}:${PORT_HTTP}/${genre}/${n}.png`;
  const fonds = (genre, n, de = 0) =>
    suite(n).map((k) => `<i style="display:inline-block;width:20px;height:20px;background-image:url('${image(genre, de + k)}')"></i>`).join("");
  const png = () => {
    res.writeHead(200, { "Content-Type": "image/png", "Cache-Control": "max-age=3600" });
    res.end(PNG);
  };
  const [, genre, nom] = req.url.split("/");
  if (genre === "bonne") return png();
  if (genre === "cassee") return res.writeHead(404).end();
  if (genre === "pendue") return void pendues.push(res);
  if (genre === "lente") return void setTimeout(png, 2000 + parseInt(nom, 10) * 1500);
  if (req.url !== "/page") return res.writeHead(404).end();
  const cle = `${hote.split(".")[0]} ${req.method}`;
  pages[cle] = (pages[cle] || 0) + 1;
  const premiere = pages[cle] === 1;
  const corps = {
    saine: () => fonds("bonne", 8),
    // Comme Gmail : les icônes sont des fonds CSS, absents de `document.images`.
    reparee: () => fonds(premiere ? "cassee" : "bonne", 8),
    toujours: () => fonds("cassee", 8),
    peu: () => fonds("bonne", 12) + fonds("cassee", 6, 50),
    lente: () => `<div id="z"></div><script>onload = () => { z.innerHTML = ${JSON.stringify(fonds("lente", 6))}; };</script>`,
    saisie: () => `<textarea id="t"></textarea>` + fonds("cassee", 8),
    formulaire: () => `<form method="post" action="/page"><button id="b">ok</button></form>` + (req.method === "POST" ? fonds("cassee", 8) : ""),
    // Le chargement ne finit jamais.
    pendante: () => suite(5).map((k) => `<img src="${image(premiere ? "pendue" : "bonne", k)}">`).join(""),
  }[hote.split(".")[0]];
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-cache" });
  res.end(`<!doctype html><title>${hote}</title><body>${corps ? corps() : ""}`);
});
await new Promise((r) => serveur.listen(PORT_HTTP, "127.0.0.1", r));

/** Un Trame caché, sur son profil, qui déroule ses cas l'un après l'autre. */
async function groupe(numero, cas) {
  const profil = mkdtempSync(join(tmpdir(), "trame-images-"));
  const port = PORT_CDP + 10 * numero;
  const enfant = spawn(BINAIRE, [], {
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      TRAME_CACHEE: "1",
      TRAME_NAV: `http://depart${numero}.localhost:${PORT_HTTP}/page`,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1`,
    },
    stdio: "ignore",
  });
  const journal = () => readFileSync(join(profil, "trame.log"), "utf8").split(/\r?\n/).filter((l) => /images (manquantes|revenues)|relance/.test(l));
  const ligne = async (motif, delai) => {
    const fin = Date.now() + delai;
    while (Date.now() < fin) {
      const l = journal().find((x) => motif.test(x));
      if (l) return l;
      await pause(300);
    }
    return null;
  };
  try {
    const page = await connecter((await attendreCible(port, `depart${numero}.localhost`)).webSocketDebuggerUrl);
    const aller = async (site) => {
      // La réponse ne vient pas si des images bloquent le chargement : ne pas l'attendre.
      page.envoyer("Page.navigate", { url: `http://${site}.localhost:${PORT_HTTP}/page` }).catch(() => {});
      await pause(1200);
    };
    await pause(2500);
    await cas({ page, aller, ligne, journal });
    page.fermer();
  } catch (e) {
    ok(false, `groupe ${numero} : ${e.message}`);
  }
  console.log(`\n-- journal du groupe ${numero}\n${journal().join("\n")}\n`);
  try {
    execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
  await pause(1500);
  try {
    rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  } catch {
    console.log(`      (profil gardé : ${profil})`);
  }
}

const reparation = async ({ aller, ligne, journal }) => {
  await aller("saine");
  await pause(10500);
  ok(pages["saine GET"] === 1 && journal().length === 0, `page saine : ni relance ni ligne au journal (${pages["saine GET"]} demande)`);

  await aller("reparee");
  ok(!!(await ligne(/relance sans cache de reparee/, 12000)), "fonds CSS cassés : relance sans cache");
  ok(!!(await ligne(/images revenues sur reparee/, 15000)), "les images revenues sont constatées");
  ok(pages["reparee GET"] === 2, `une seule relance (${pages["reparee GET"]} demandes)`);
  const releve = journal().find((l) => l.includes("images manquantes sur reparee")) || "";
  ok(releve.includes("8 sur 8") && releve.includes("cassees 8 (img-reparee.localhost×8)"), "le journal nomme le site des images");
  ok(!!releve && !/\/cassee|\/page/.test(releve), "aucune adresse complète au journal");

  await aller("peu");
  await pause(10500);
  ok(pages["peu GET"] === 1, "6 images absentes sur 18 : pas de relance");
};

const retenue = async ({ page, aller, ligne }) => {
  await aller("toujours");
  ok(!!(await ligne(/n'a rien change sur toujours/, 25000)), "images toujours absentes : l'échec est noté");
  await page.envoyer("Page.reload");
  await pause(10500);
  ok(pages["toujours GET"] === 3, `après un F5, pas de nouvelle relance (${pages["toujours GET"]} demandes : départ, relance, F5)`);

  await aller("saisie");
  await page.evaluer(`t.value = "brouillon"`);
  ok(!!(await ligne(/pas de relance sans cache \(saisie/, 14000)), "saisie en cours : relance retenue");
  ok(pages["saisie GET"] === 1 && (await page.evaluer(`t.value`)) === "brouillon", "le texte saisi est toujours là");

  await aller("formulaire");
  await page.evaluer(`b.click()`);
  ok(!!(await ligne(/pas de relance sans cache \(page issue/, 16000)), "page issue d'un formulaire : relance retenue");
  ok(pages["formulaire POST"] === 1, "le formulaire n'est pas renvoyé");
};

const lenteur = async ({ aller, ligne }) => {
  await aller("lente");
  await pause(20000);
  ok(pages["lente GET"] === 1, "images lentes mais qui arrivent : pas de relance");

  await aller("pendante");
  const l = await ligne(/images manquantes sur pendante/, 40000);
  ok(!!l && l.includes("en attente 5 (img-pendante.localhost×5)"), "images sans réponse, chargement jamais fini : relevé quand même");
  ok(!!(await ligne(/images revenues sur pendante/, 20000)) && pages["pendante GET"] === 2, `réparée par une seule relance (${pages["pendante GET"]} demandes)`);
};

await Promise.all([reparation, retenue, lenteur].map((cas, i) => groupe(i, cas)));
for (const r of pendues) r.destroy();
serveur.close();
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
