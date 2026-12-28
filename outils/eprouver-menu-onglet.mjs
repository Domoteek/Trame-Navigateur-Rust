#!/usr/bin/env node
/**
 * Banc d'essai du MENU D'UN ONGLET, sur le vrai binaire : plusieurs clics droits de suite.
 *
 * Le 2026-11-23, Clement a signale qu'apres plusieurs clics droits le menu se dessinait ecrase :
 * fond absent, coupe au milieu des lignes. La mesure a donne la cause : le clic droit vient du
 * RAIL, et la regle « fermer le panneau des qu'on agit ailleurs que dans la barre » le refermait
 * — la barre retombait de 886 a 76 px, puis le menu s'y dessinait dans 76 px.
 *
 * Ce banc ouvre le menu TROIS fois (trois hauteurs de clic differentes) et exige :
 *   1. la barre ne se referme pas entre deux clics (sa hauteur reste celle du menu) ;
 *   2. le menu ne deborde jamais de la webview qui le porte ;
 *   3. le menu reste visible a chaque clic.
 *
 * Depuis le 2026-12-28 (0.4.161, « le clic droit sur un onglet ne fonctionne plus ») : un VRAI clic
 * droit a la souris, barre occupee (un etat « panneau ferme », parti avant l'ouverture, cachait le
 * menu en laissant un grand rectangle vide), fenetre d'extension ouverte, et bouton « … ».
 *
 * Usage : node outils/eprouver-menu-onglet.mjs
 * Code de retour : 0 si les trois tiennent, 1 sinon.
 */
import { spawn, execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import { createServer } from "node:http";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19462);
// TRAME_BINAIRE : un autre binaire (construit ailleurs quand target\release est verrouille).
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-menu-onglet-"));

let echecs = 0;
const ok = (condition, quoi) => {
  console.log(`  ${condition ? "ok  " : "ECHEC"} ${quoi}`);
  if (!condition) echecs += 1;
};

// Une extension d'essai, pour ouvrir sa fenetre avant le clic droit.
const cle = generateKeyPairSync("rsa", { modulusLength: 2048 }).publicKey.export({ type: "spki", format: "der" });
const EXTENSION = [...createHash("sha256").update(cle).digest("hex").slice(0, 32)]
  .map((c) => String.fromCharCode(97 + parseInt(c, 16))).join("");
const dossierExt = join(profil, "extensions-chrome", EXTENSION);
mkdirSync(dossierExt, { recursive: true });
writeFileSync(join(dossierExt, "manifest.json"), JSON.stringify({
  manifest_version: 3, name: "essai menu", version: "1.0", key: cle.toString("base64"), action: { default_popup: "popup.html" },
}));
writeFileSync(join(dossierExt, "popup.html"), `<!doctype html><body style="width:300px;height:200px">essai</body>`);

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1", // ne prend pas le focus de Clement
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
  },
  stdio: "ignore",
});

try {
  const rail = await connecter((await attendreCible(PORT, "surface=rail")).webSocketDebuggerUrl);
  await rail.envoyer("Runtime.enable");
  const barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");

  const mesurer = () =>
    barre.evaluer(`(() => {
      const zone = document.getElementById("menu-page");
      const col = zone && zone.querySelector(".menu-colonne");
      const r = col ? col.getBoundingClientRect() : null;
      return {
        viewport: window.innerHeight,
        visible: !!(zone && !zone.hidden),
        haut: r ? Math.round(r.height) : 0,
        bas: r ? Math.round(r.bottom) : 0,
        defile: col ? col.scrollHeight > col.clientHeight + 1 : false,
      };
    })()`);

  // Sur un profil neuf, le premier clic droit peut arriver avant que la barre ait recu l'etat :
  // le menu s'ouvrait alors sur une colonne vide (0 px), et la barre retombait a 76 px. Ce n'est
  // pas un defaut du menu mais de la mesure : on attend la barre prete, comme le fait un vrai
  // demarrage.
  for (let i = 0; i < 60; i += 1) {
    const pret = await barre.evaluer(
      "typeof etat !== 'undefined' && !!etat && (etat.onglets || []).length > 0 && typeof replies === 'object'"
    );
    if (pret) break;
    await pause(150);
  }
  await pause(600);
  const hauteurs = [];
  const menus = [];
  // Au demarrage, l'hote refermait le panneau sur les MESURES de la page : le menu s'ouvrait puis
  // disparaissait 200 ms plus tard. Cause trouvee et corrigee le 2026-12-12 (`largeurPage` exclue
  // de la regle « on agit ailleurs », `src/app/messages.rs`). L'essai de plus reste, en assurance :
  // il ne coute rien quand le premier clic tient, et il nomme la panne si elle revient.
  const ouvrir = async (y) => {
    let m = null;
    for (let essai = 0; essai < 3; essai += 1) {
      await rail.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "menuPage", id: 1, y: ${y} }))`);
      await pause(800);
      m = await mesurer();
      if (m.haut > 100) return m;
      await pause(900);
    }
    return m;
  };
  for (const y of [600, 650, 300]) {
    const m = await ouvrir(y);
    hauteurs.push(m.viewport);
    menus.push(m.haut);
    ok(m.visible, `clic à y=${y} : le menu est visible`);
    ok(m.haut > 100, `clic à y=${y} : le menu a une hauteur réelle (${m.haut} px)`);
    ok(m.bas <= m.viewport, `clic à y=${y} : le menu tient dans la barre (${m.bas} ≤ ${m.viewport})`);
    // Depuis le 2026-12-12 le menu d'un onglet tient dans la fenetre : il ne doit plus defiler.
    ok(!m.defile, `clic à y=${y} : le menu ne défile pas (${m.haut} px)`);
  }
  // Le coeur du defaut : la barre se refermait entre deux clics (886 -> 76). Depuis que le menu
  // tient, la barre epouse l'endroit ou il se pose — sa hauteur change donc d'un clic a l'autre,
  // et c'est le MENU qui doit rester constant.
  ok(
    hauteurs.every((h) => h >= 200),
    `la barre ne se referme pas d'un clic à l'autre (${hauteurs.join(" → ")} px)`
  );
  ok(
    menus.every((h) => h === menus[0] && h > 100),
    `le menu garde sa hauteur d'un clic à l'autre (${menus.join(" → ")} px)`
  );

  // ---- fermer puis rouvrir le MEME menu (defaut du 2026-11-23, 0.4.57 chez Clement) : le
  // message d'ouverture sans zone effacait la zone cote hote, et la mesure identique a celle
  // d'avant la fermeture n'etait jamais renvoyee -> barre plafonnee a 72 % de la fenetre, menu
  // coupe net a mi-hauteur.
  for (let essai = 1; essai <= 2; essai += 1) {
    // Comme un clic dans la page : l'hote referme le panneau, l'etat pousse le dit a la barre.
    await barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "panneau", open: false }))`);
    await pause(700);
    await rail.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "menuPage", id: 1, y: 300 }))`);
    await pause(1000);
    const m = await mesurer();
    ok(
      m.visible && m.haut > 100 && m.bas <= m.viewport && m.viewport >= 200,
      `réouverture ${essai} : le menu tient dans la barre (${m.bas} ≤ ${m.viewport})`
    );
  }

  // ---- 2026-12-28 : un vrai clic droit, dans les conditions qui le cassaient.
  const refermer = async () => {
    await barre.evaluer(`fermerPanneau(), true`);
    await pause(500);
  };
  const clicDroit = async () => {
    const pt = await rail.evaluer(`(() => {
      const r = document.querySelector(".onglet").getBoundingClientRect();
      return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await rail.envoyer("Input.dispatchMouseEvent", { type, ...pt, button: "right", buttons: type === "mousePressed" ? 2 : 0, clickCount: 1 });
    }
  };
  const menuTient = async (quoi) => {
    const m = await mesurer();
    ok(m.visible && m.haut > 100 && m.bas <= m.viewport, `${quoi} : le menu est dessiné en entier (menu ${m.haut} px, barre ${m.viewport} px)`);
  };
  await refermer();
  await clicDroit();
  await pause(900);
  await menuTient("vrai clic droit");
  for (let essai = 1; essai <= 3; essai += 1) {
    await refermer();
    // La barre calcule pendant 500 ms : tout ce que Trame lui envoie l'attend, dans l'ordre.
    await barre.evaluer(`setTimeout(() => { const fin = Date.now() + 500; while (Date.now() < fin); }, 0), true`);
    await clicDroit();
    await pause(1500);
    await menuTient(`barre occupée, essai ${essai}`);
  }
  await refermer();
  ok((await barre.evaluer("window.innerHeight")) < 120, "menu refermé : la barre reprend sa hauteur");

  const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");
  for (let i = 0; i < 60 && !journal().includes(`Ajout de ${EXTENSION} fait`); i += 1) await pause(200);
  const extensionAffichee = () => barre.evaluer("!!(etat && etat.panneauExtension)");
  for (const [quoi, geste] of [
    ["clic droit, fenêtre d'extension ouverte", clicDroit],
    ["bouton « … », fenêtre d'extension ouverte", () => barre.evaluer(`document.getElementById("btn-page").click(), true`)],
  ]) {
    await barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "chromePopup", id: "${EXTENSION}" })), true`);
    await pause(1200);
    ok(await extensionAffichee(), "la fenêtre de l'extension est ouverte");
    await geste();
    await pause(1200);
    await menuTient(quoi);
    ok(!(await extensionAffichee()), "et la fenêtre de l'extension s'est fermée");
    await refermer();
  }

  // ---- 2026-12-28 (0.4.163) : le bouton « … » ne repondait plus apres un clic dans la page. C'est
  // l'hote qui fermait alors le menu, et la barre le croyait encore ouvert.
  const cliquer = async (cdp, x, y) => {
    for (const type of ["mousePressed", "mouseReleased"]) {
      await cdp.envoyer("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
    }
  };
  const boutonBarre = async (id) => {
    const b = await barre.evaluer(`(() => { const r = document.getElementById("${id}").getBoundingClientRect();
      return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);
    await cliquer(barre, b.x, b.y);
    await pause(900);
  };
  const serveur = createServer((q, r) => { r.writeHead(200, { "Content-Type": "text/html" }); r.end("<!doctype html><title>page du banc</title><p>bonjour"); });
  await new Promise((r) => serveur.listen(PORT + 2, "127.0.0.1", r));
  for (const [quoi, geste, adresse] of [
    ["page web", { m: "nouvelOnglet", url: `http://banc-menu.localhost:${PORT + 2}/` }, "banc-menu.localhost"],
    ["Notice", { m: "raccourci", action: "aide" }, "aide.html"],
  ]) {
    await barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(geste))}), true`);
    const page = await connecter((await attendreCible(PORT, adresse)).webSocketDebuggerUrl);
    await pause(1500);
    for (let essai = 1; essai <= 3; essai += 1) {
      await boutonBarre("btn-page");
      await menuTient(`bouton « … » sur une ${quoi}, clic ${essai}`);
      await cliquer(page, 200, 300);
      await pause(700);
      ok((await barre.evaluer("window.innerHeight")) < 120, "un clic dans la page referme le menu");
    }
    await boutonBarre("btn-ext");
    ok(await barre.evaluer(`!document.getElementById("panneau").hidden && !!document.querySelector("#extensions .menu-colonne")`), `puzzle des extensions sur une ${quoi} : il s'ouvre`);
    await cliquer(page, 200, 300);
    await pause(700);
    await boutonBarre("btn-ext");
    ok(await barre.evaluer(`!document.getElementById("panneau").hidden`), "et se rouvre après un clic dans la page");
    await refermer();
    page.fermer();
  }
  serveur.close();

  // ---- la hauteur choisie a la poignee : ni un clic ne l'enregistre, ni une valeur perimee
  // ne doit plafonner le menu (defaut du 2026-11-23 : 250 px pour un contenu de 893).
  const lireHauteur = () =>
    barre.evaluer(`(() => { const c = document.querySelector("#menu-page .menu-colonne");
      return { choix: localStorage.getItem("trame.menuPage.hauteur.v2"),
               ancienne: localStorage.getItem("trame.menuPage.hauteur"),
               haut: c ? Math.round(c.getBoundingClientRect().height) : 0 }; })()`);

  // Une valeur sous l'ANCIENNE cle (celle des versions d'avant la 0.4.57) doit etre ignoree.
  await barre.evaluer(`localStorage.setItem("trame.menuPage.hauteur", "250")`);
  await barre.evaluer(`document.getElementById("menu-page").hidden = true`);
  await rail.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "menuPage", id: 1, y: 300 }))`);
  await pause(1000);
  const apresAncienne = await lireHauteur();
  // 500 px etait le seuil du menu de 915 px (2026-11-23). Le menu d'un onglet fait desormais
  // environ 500 px, donc le seuil descend avec lui : ce qui compte, c'est qu'il ne soit PAS
  // plafonne a 250 px par la vieille cle.
  ok(
    apresAncienne.haut > 400,
    `une hauteur enregistrée sous l'ancienne clé est ignorée (menu ${apresAncienne.haut} px)`
  );

  // Un CLIC sur la poignee — sans glisser — ne doit rien enregistrer.
  const pt = await barre.evaluer(`(() => {
    const p = document.querySelector("#menu-page .menu-poignee");
    const r = p.getBoundingClientRect();
    return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + 4) };
  })()`);
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: pt.x, y: pt.y, button: "left", buttons: 1, clickCount: 1 });
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: pt.x, y: pt.y, button: "left", buttons: 0, clickCount: 1 });
  await pause(500);
  const apresClic = await lireHauteur();
  ok(apresClic.choix === null, `un clic sur la poignée n'enregistre rien (valeur : ${apresClic.choix})`);

  // Une vraie traction, elle, doit enregistrer la hauteur choisie.
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: pt.x, y: pt.y, button: "left", buttons: 1, clickCount: 1 });
  for (let dy = 10; dy <= 120; dy += 10) {
    await barre.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: pt.x, y: pt.y - dy, button: "left", buttons: 1 });
    await pause(30);
  }
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: pt.x, y: pt.y - 120, button: "left", buttons: 0, clickCount: 1 });
  await pause(700);
  const apresTraction = await lireHauteur();
  ok(
    apresTraction.choix !== null && apresTraction.haut < 795,
    `une traction de 120 px enregistre la hauteur (${apresTraction.choix} px, menu ${apresTraction.haut} px)`
  );

  rail.fermer();
  barre.fermer();
} finally {
  try {
    // /F : une fenetre cachee (TRAME_CACHEE) ignore la demande polie et restait en vie.
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* le menage de Windows reprendra le dossier d'essai */
  }
}

console.log(echecs === 0 ? "\nMenu d'un onglet : il tient sous les clics repetes." : `\n${echecs} verification(s) en echec.`);
process.exitCode = echecs === 0 ? 0 : 1;
