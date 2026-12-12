/**
 * Éprouve le journal de Trame sur le **vrai binaire** (2026-12-11) :
 *
 *   1. un `trame.log` de 3 Mo dans le profil devient `trame.log.1` au démarrage ;
 *   2. ouvrir une page interne (Réglages) ne journalise plus « 404 … favicon.ico » ;
 *   3. fenêtre réduite (ShowWindowAsync SW_SHOWMINNOACTIVE : réduite SANS prendre le focus),
 *      la ligne « taille de fenetre » n'est plus écrite chaque seconde.
 *
 * Trame tourne cachée (`TRAME_CACHEE`) puis seulement réduite : elle ne vole jamais le focus.
 * Usage : node outils/eprouver-journal.mjs [--exe chemin]
 */
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

let reussis = 0;
let rates = 0;
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

/** Réduit (sans l'activer) chaque fenêtre de premier niveau du processus. */
function reduire(pid) {
  const script = `
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Fen {
  public delegate bool Rappel(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Rappel r, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c);
}
"@
$n = 0
[Fen]::EnumWindows({ param($h, $p) $q = 0; [void][Fen]::GetWindowThreadProcessId($h, [ref]$q)
  if ($q -eq ${pid} -and [Fen]::GetWindow($h, 4) -eq [IntPtr]::Zero) { [void][Fen]::ShowWindowAsync($h, 7); $script:n++ }; $true }, [IntPtr]::Zero) | Out-Null
"REDUITES=$n"`;
  return execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
}

async function principale() {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-journal-"));
  const journal = path.join(profil, "trame.log");
  fs.writeFileSync(journal, "ancienne ligne\n".repeat(220_000)); // ~3 Mo
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({
      onglets: [{ id: 1, url: "trame://localhost/reglages.html", titre: "Réglages", fil: 1, cree_le: 1 }],
      fils: [{ id: 1, nom: "Réglages", cree_le: 1 }],
      actif: 1,
      prochain_onglet: 2,
      prochain_fil: 2,
    }),
  );
  const enfant = spawn(EXE, [], { cwd: RACINE, env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1" }, stdio: "ignore" });
  const lire = () => (fs.existsSync(journal) ? fs.readFileSync(journal, "utf8") : "");
  try {
    const fin = Date.now() + 30000;
    while (Date.now() < fin && !/premier chargement termine/.test(lire())) await pause(300);
    await pause(2500);
    const ancien = path.join(profil, "trame.log.1");
    verifier(fs.existsSync(ancien) && fs.statSync(ancien).size > 2 * 1024 * 1024, "le journal de 3 Mo est passé en trame.log.1");
    verifier(fs.statSync(journal).size < 200_000 && /Trame demarre/.test(lire()), "un journal neuf a commencé", `${fs.statSync(journal).size} octets`);
    verifier(/premier chargement termine/.test(lire()), "la page Réglages s'est chargée");
    verifier(!/404 pour .*favicon\.ico/.test(lire()), "plus de « 404 favicon.ico » pour la page interne");

    console.log(`  (${reduire(enfant.pid)})`);
    await pause(1500);
    const avant = (lire().match(/taille de fenetre/g) || []).length;
    await pause(6000);
    const apres = (lire().match(/taille de fenetre/g) || []).length;
    verifier(apres - avant === 0, "fenêtre réduite : aucune ligne « taille de fenetre » en 6 s", `${apres - avant} ligne(s)`);
  } finally {
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    await pause(1500);
    try {
      fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    } catch (e) {
      console.warn(`(profil gardé : ${profil} — ${e.code || e.message})`);
    }
  }
  console.log(`\n${reussis}/${reussis + rates} vérifications`);
  return rates === 0;
}

principale()
  .then((ok) => process.exit(ok ? 0 : 1))
  .catch((e) => {
    console.error(`ECHEC : ${e.message}`);
    process.exit(1);
  });
