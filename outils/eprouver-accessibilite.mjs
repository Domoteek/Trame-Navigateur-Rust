/**
 * Compte les boutons qu'un lecteur d'écran ne saurait pas nommer, sur le vrai binaire
 * (2026-12-12, point 8 du plan d'amélioration).
 *
 * Trame cachée, profil jetable ; pour le rail, la barre, les Réglages et le Nouvel onglet, on lit
 * l'arbre d'accessibilité de Chromium (CDP `Accessibility.getFullAXTree`, exactement ce que lit
 * Narrateur ou NVDA) et on liste les éléments de rôle bouton (ou lien) sans nom.
 *
 * Usage : node outils/eprouver-accessibilite.mjs [--exe chemin] [--detail]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const DETAIL = args.includes("--detail");
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9351);

async function sansNom(cdp) {
  await cdp.envoyer("Accessibility.enable");
  const { nodes } = await cdp.envoyer("Accessibility.getFullAXTree");
  const roles = new Set(["button", "link", "menuitem", "tab", "checkbox", "switch", "combobox", "textbox"]);
  return nodes
    .filter((n) => !n.ignored && roles.has(n.role?.value) && !(n.name?.value || "").trim())
    .map((n) => `${n.role.value}#${n.backendDOMNodeId}`);
}
async function decrire(cdp, liste) {
  const sortie = [];
  for (const e of liste.slice(0, 40)) {
    const id = Number(e.split("#")[1]);
    try {
      const { node } = await cdp.envoyer("DOM.describeNode", { backendNodeId: id });
      const attr = Object.fromEntries((node.attributes || []).reduce((a, v, k, t) => (k % 2 ? a : [...a, [v, t[k + 1]]]), []));
      sortie.push(`${node.localName}${attr.id ? "#" + attr.id : ""}${attr.class ? "." + attr.class.split(" ").join(".") : ""}`);
    } catch {
      sortie.push(e);
    }
  }
  return sortie;
}

let total = 0;
async function principale() {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-a11y-"));
  const T = 1_700_000_000_000;
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({
      onglets: [
        { id: 1, url: "trame://localhost/newtab.html", titre: "Nouvel onglet", fil: 1, cree_le: T, dernier_focus: Date.now() },
        { id: 2, url: "https://example.com/a", titre: "Page A", fil: 1, cree_le: T + 1, dernier_focus: Date.now() },
        { id: 3, url: "https://example.com/b", titre: "Page A", fil: 1, cree_le: T + 2, dernier_focus: Date.now() },
        { id: 4, url: "trame://localhost/reglages.html", titre: "Réglages", fil: 2, cree_le: T + 3, dernier_focus: Date.now(), epingle: true },
      ],
      fils: [{ id: 1, nom: "Essai", auto_nom: false, cree_le: T }, { id: 2, nom: "Réglages", auto_nom: false, cree_le: T }],
      actif: 1,
      prochain_onglet: 5,
      prochain_fil: 3,
    }),
  );
  fs.writeFileSync(path.join(profil, "acces.json"), JSON.stringify([{ url: "https://example.com/", titre: "Exemple", ajoute_le: T, rail: true }]));
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  const ws = [];
  try {
    const cibles = [
      ["rail", "surface=rail"],
      ["barre", "surface=barre"],
      ["nouvel onglet", "newtab.html"],
      ["réglages", "reglages.html"],
    ];
    await pause(6000);
    for (const [nom, fragment] of cibles) {
      const cdp = await connecter((await attendreCible(PORT, fragment, 30000)).webSocketDebuggerUrl);
      ws.push(cdp);
      await cdp.envoyer("DOM.enable");
      const liste = await sansNom(cdp);
      // Puis comme après un passage de la souris : les infobulles de Trame déplacent le `title`
      // (qui servait de nom) vers `data-bulle` au survol, et ne le rendent pas.
      await cdp.evaluer(`(() => { for (const e of document.querySelectorAll("[title]")) e.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); return true; })()`);
      await pause(300);
      const apres = await sansNom(cdp);
      total += liste.length + apres.length;
      console.log(`${nom.padEnd(14)} ${liste.length} sans nom au départ, ${apres.length} après survol`);
      if (DETAIL && apres.length) console.log("   " + (await decrire(cdp, apres)).join("\n   "));
      if (nom === "barre") {
        // Un bouton nommé au survol dont la page change ensuite l'infobulle : le nom doit suivre.
        const suit = await cdp.evaluer(`(async () => {
          const b = document.getElementById("btn-reglages");
          b.title = "Essai de renommage";
          await new Promise((r) => setTimeout(r, 50));
          return b.getAttribute("aria-label");
        })()`);
        if (suit !== "Essai de renommage") total++;
        console.log(`  ${suit === "Essai de renommage" ? "ok  " : "RATE"} le nom suit un title réécrit — ${suit}`);
      }
    }
  } finally {
    for (const c of ws) {
      try {
        c.ws.close();
      } catch {
        /* deja ferme */
      }
    }
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    await pause(1500);
    try {
      fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    } catch (e) {
      console.warn(`(profil gardé : ${profil} — ${e.code || e.message})`);
    }
  }
  console.log(`\nTOTAL ${total} élément(s) sans nom`);
  return total === 0;
}

principale()
  .then((ok) => process.exit(ok ? 0 : 1))
  .catch((e) => {
    console.error(`ECHEC : ${e.message}`);
    process.exit(1);
  });
