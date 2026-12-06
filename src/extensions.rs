//! Moteur d'extensions : manifeste, correspondance d'URL, injection CSS/JS, stockage.
//!
//! Perimetre assume et documente (cf. `docs/FORMAT-EXTENSION.md`) : scripts de contenu
//! injectes en fin de chargement, une API `chrome` reduite mais reelle (`storage.local`,
//! `runtime.id`, `runtime.getManifest`, `dom.style`). Il n'y a pas de page d'arriere-plan,
//! pas de `webRequest`, pas de `tabs` : mieux vaut une API petite et honnete qu'une API
//! imitee qui ment sur ses capacites.

use std::fs;
use std::path::Path;

use crate::model::{Extension, Manifeste, Motif};
use crate::{alerte, info};

/// Amorce installee au demarrage de chaque document (avant les scripts de la page).
/// Elle fabrique l'objet `chrome` remis a chaque extension : un objet par extension, pour
/// que `chrome.runtime.id` et le stockage soient cloisonnes.
pub const AMORCE: &str = r#"(() => {
  if (window.__trame_amorce) return;
  window.__trame_amorce = true;
  const envoi = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (e) {} };
  window.__trame_attente = {};
  window.__trame_seq = 0;
  window.__trame_appel = (ext, op, payload) => new Promise((res) => {
    const rid = ext + ':' + (++window.__trame_seq);
    window.__trame_attente[rid] = res;
    envoi({ m: 'extCall', rid, ext, op, payload });
    setTimeout(() => {
      if (window.__trame_attente[rid]) { delete window.__trame_attente[rid]; res(null); }
    }, 5000);
  });
  window.__trame_reponse = (rid, data) => {
    const f = window.__trame_attente[rid];
    if (f) { delete window.__trame_attente[rid]; f(data); }
  };
  window.__trame_make = (id, manifeste) => {
    const appel = (op, payload) => window.__trame_appel(id, op, payload);
    return {
      runtime: { id: id, getManifest: () => manifeste, lastError: null },
      storage: {
        local: {
          get(cles, cb) { const p = appel('storage.get', cles); if (cb) p.then(cb); return p; },
          set(obj, cb) { const p = appel('storage.set', obj); if (cb) p.then(cb); return p; },
          remove(cles, cb) { const p = appel('storage.remove', cles); if (cb) p.then(cb); return p; },
          clear(cb) { const p = appel('storage.clear', null); if (cb) p.then(cb); return p; }
        }
      },
      dom: {
        style(css) {
          const s = document.createElement('style');
          s.setAttribute('data-trame-ext', id);
          s.textContent = css;
          (document.head || document.documentElement).appendChild(s);
          return s;
        }
      }
    };
  };
})();"#;

/// Charge toutes les extensions d'un dossier. Une extension cassee n'empeche pas les autres.
pub fn charger(dossier: &Path) -> Vec<Extension> {
    let mut out = Vec::new();
    let Ok(lecture) = fs::read_dir(dossier) else {
        return out;
    };
    let mut dossiers: Vec<_> = lecture.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dossiers.sort();
    for chemin in dossiers {
        let id = chemin
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let manifeste_path = chemin.join("manifest.json");
        let Ok(texte) = fs::read_to_string(&manifeste_path) else {
            continue;
        };
        let manifeste: Manifeste = match serde_json::from_str(&texte) {
            Ok(m) => m,
            Err(e) => {
                alerte!("extension {id} : manifeste invalide ({e})");
                continue;
            }
        };
        if manifeste.run_at != "document_end" {
            info!(
                "extension {id} : run_at=\"{}\" ignore, injection en fin de chargement",
                manifeste.run_at
            );
        }
        let mut js = Vec::new();
        for fichier in &manifeste.js {
            match fs::read_to_string(chemin.join(fichier)) {
                Ok(contenu) => js.push(contenu),
                Err(e) => alerte!("extension {id} : {fichier} illisible ({e})"),
            }
        }
        let mut js_debut = Vec::new();
        for fichier in &manifeste.js_debut {
            match fs::read_to_string(chemin.join(fichier)) {
                Ok(contenu) => js_debut.push(contenu),
                Err(e) => alerte!("extension {id} : {fichier} illisible ({e})"),
            }
        }
        let bloque: Vec<(String, Motif)> = manifeste
            .bloquer
            .iter()
            .filter_map(|m| compiler_motif(m).map(|c| (m.clone(), c)))
            .collect();
        let mut css = String::new();
        for fichier in &manifeste.css {
            match fs::read_to_string(chemin.join(fichier)) {
                Ok(contenu) => {
                    css.push_str(&contenu);
                    css.push('\n');
                }
                Err(e) => alerte!("extension {id} : {fichier} illisible ({e})"),
            }
        }
        let motifs: Vec<Motif> = manifeste
            .matches
            .iter()
            .filter_map(|m| compiler_motif(m))
            .collect();
        if motifs.is_empty() {
            alerte!("extension {id} : aucun motif d'URL exploitable, elle ne s'appliquera jamais");
        }
        info!(
            "extension chargee : {id} v{} ({} script(s), {} au debut, {} motif(s), {} blocage(s), active={})",
            manifeste.version,
            js.len(),
            js_debut.len(),
            motifs.len(),
            bloque.len(),
            manifeste.enabled_by_default
        );
        out.push(Extension {
            id,
            dossier: chemin,
            // Une extension qui touche a l'apparence d'un site doit etre livree eteinte :
            // `enabled_by_default: false` dans le manifeste, sinon allumee.
            active: manifeste.enabled_by_default,
            manifeste,
            js,
            js_debut,
            css,
            motifs,
            bloque,
        });
    }
    out
}

/// Compile `*://*.exemple.fr/chemin*` en motif comparable.
pub fn compiler_motif(motif: &str) -> Option<Motif> {
    let (schema, reste) = motif.split_once("://")?;
    let (hote, chemin) = match reste.find('/') {
        Some(pos) => (&reste[..pos], &reste[pos..]),
        None => (reste, "/*"),
    };
    if hote.is_empty() {
        return None;
    }
    Some(Motif {
        tout_schema: schema == "*",
        schema: schema.to_string(),
        hote: hote.to_string(),
        chemin: chemin.to_string(),
    })
}

/// L'URL correspond-elle au motif ?
pub fn correspond(motif: &Motif, url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    correspond_hote(motif, &u) && correspond_glob(&motif.chemin, u.path())
}

/// Glob `*` simple (sans `?` ni classes), iteratif, sans allocation.
fn correspond_glob(motif: &str, texte: &str) -> bool {
    let m: Vec<char> = motif.chars().collect();
    let t: Vec<char> = texte.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut etoile, mut reprise) = (None::<usize>, 0usize);
    while j < t.len() {
        if i < m.len() && (m[i] == t[j]) {
            i += 1;
            j += 1;
        } else if i < m.len() && m[i] == '*' {
            etoile = Some(i);
            reprise = j;
            i += 1;
        } else if let Some(e) = etoile {
            i = e + 1;
            reprise += 1;
            j = reprise;
        } else {
            return false;
        }
    }
    while i < m.len() && m[i] == '*' {
        i += 1;
    }
    i == m.len()
}

/// Code JS injecte dans une page pour une extension donnee.
pub fn injection(ext: &Extension) -> String {
    let id = serde_json::to_string(&ext.id).unwrap_or_else(|_| "\"\"".to_string());
    let manifeste = serde_json::json!({
        "name": ext.manifeste.name,
        "version": ext.manifeste.version,
        "description": ext.manifeste.description,
        "author": ext.manifeste.author,
    });
    let manifeste = serde_json::to_string(&manifeste).unwrap_or_else(|_| "{}".to_string());
    let css = serde_json::to_string(&ext.css).unwrap_or_else(|_| "\"\"".to_string());
    let corps = ext.js.join("\n;\n");
    format!(
        r#"(function () {{
  if (!window.__trame_make) return;
  window.__trame_ext = window.__trame_ext || {{}};
  if (window.__trame_ext[{id}]) return;
  window.__trame_ext[{id}] = true;
  var chrome = window.__trame_make({id}, {manifeste});
  try {{
    var css = {css};
    if (css && css.length) chrome.dom.style(css);
  }} catch (e) {{ console.error('[trame] css {id}', e); }}
  // Corps asynchrone : `await` au premier niveau du script, comme le montrent la notice et
  // FORMAT-EXTENSION.md. Avec une fonction ordinaire, ce `await` etait une erreur de syntaxe
  // et l'extension ne s'executait jamais, sans un mot (constate le 2026-12-06).
  (async function (chrome) {{
{corps}
  }})(chrome).catch(function (e) {{ console.error('[trame] {id}', e); }});
}})();"#
    )
}

/// Extensions actives qui doivent s'appliquer a cette URL.
pub fn applicables<'a>(extensions: &'a [Extension], url: &str) -> Vec<&'a Extension> {
    // Les pages internes de Trame ont tous les droits sur l'application : aucune extension n'y
    // entre, quel que soit son motif (`trame://…`, ou sa forme reecrite par wry).
    if url.starts_with("trame:") || url::Url::parse(url).is_ok_and(|u| u.host_str() == Some("trame.localhost")) {
        return Vec::new();
    }
    extensions
        .iter()
        .filter(|e| e.active && e.motifs.iter().any(|m| correspond(m, url)))
        .collect()
}

/// Traduit un motif en expression rationnelle JavaScript (texte de `new RegExp(...)`),
/// avec la meme regle que `correspond` : `*.exemple.fr` couvre aussi `exemple.fr`.
pub fn motif_en_regex(m: &Motif) -> String {
    fn echapper(t: &str, etoile: &str) -> String {
        let mut out = String::new();
        for c in t.chars() {
            match c {
                '*' => out.push_str(etoile),
                '.' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' | '/' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }
    let schema = if m.tout_schema { "https?".to_string() } else { echapper(&m.schema, "") };
    let hote = if m.hote == "*" {
        "[^/:]+".to_string()
    } else if let Some(base) = m.hote.strip_prefix("*.") {
        format!(r"(?:[^/:]+\.)?{}", echapper(base, "[^/:]*"))
    } else {
        echapper(&m.hote, "[^/:]*")
    };
    // Dans le chemin, `*` traverse les `/` (comme `correspond_glob`).
    let chemin = echapper(&m.chemin, ".*");
    format!(r"^{schema}:\/\/{hote}(?::\d+)?{chemin}")
}

/// Script ajoute au debut de chaque document d'un onglet : les `js_debut` des extensions
/// allumees, chacun garde par ses motifs (le script de debut s'applique a tous les documents,
/// cadres compris). Vide si aucune extension n'en a.
pub fn script_de_debut(extensions: &[Extension]) -> String {
    let mut out = String::new();
    for e in extensions.iter().filter(|e| e.active && !e.js_debut.is_empty()) {
        let regex: Vec<String> = e
            .motifs
            .iter()
            .map(|m| serde_json::to_string(&motif_en_regex(m)).unwrap_or_default())
            .collect();
        out.push_str(&format!("/* extension {} (debut) */\n", e.id));
        out.push_str("(() => {\n  try {\n    const href = String(location.href);\n");
        out.push_str(&format!(
            "    if (![{}].some((r) => new RegExp(r).test(href))) return;\n",
            regex.join(",")
        ));
        out.push_str("  } catch (e) { return; }\n");
        for js in &e.js_debut {
            out.push_str("  try {\n");
            out.push_str(js);
            out.push_str(&format!(
                "\n  }} catch (e) {{ console.warn('[trame] extension {} :', e); }}\n",
                e.id
            ));
        }
        out.push_str("})();\n");
    }
    out
}

/// Motifs `bloquer` de toutes les extensions chargees (allumees ou non), sans doublon : ce sont
/// les filtres poses sur le reseau d'un onglet. C'est l'etat allume qui decide ensuite.
pub fn filtres_bloquer(extensions: &[Extension]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (texte, _) in extensions.iter().flat_map(|e| e.bloque.iter()) {
        if !out.contains(texte) {
            out.push(texte.clone());
        }
    }
    out
}

/// Motifs a refuser maintenant : ceux des extensions allumees.
pub fn motifs_bloques(extensions: &[Extension]) -> Vec<Motif> {
    extensions
        .iter()
        .filter(|e| e.active)
        .flat_map(|e| e.bloque.iter().map(|(_, m)| m.clone()))
        .collect()
}

/// L'adresse doit-elle etre refusee ? Hote comme `correspond`, glob sur chemin ET requete
/// (`/api/stats/ads?…`, `/pagead/*`).
pub fn est_bloquee(motifs: &[Motif], url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    let chemin_complet = match u.query() {
        Some(q) => format!("{}?{q}", u.path()),
        None => u.path().to_string(),
    };
    motifs
        .iter()
        .any(|m| correspond_hote(m, &u) && correspond_glob(&m.chemin, &chemin_complet))
}

/// Schema et hote du motif (`*.exemple.fr` couvre aussi `exemple.fr`).
fn correspond_hote(motif: &Motif, u: &url::Url) -> bool {
    // `*` en schema = http ou https, comme dans Chrome : jamais `trame:` (les pages internes de
    // Trame, qui commandent tout), ni `file:`. Avant le 2026-12-06, `*://*/*` s'injectait dans
    // les Reglages et la Notice.
    let schema_ok = if motif.tout_schema {
        matches!(u.scheme(), "http" | "https")
    } else {
        motif.schema == u.scheme()
    };
    if !schema_ok {
        return false;
    }
    let Some(hote) = u.host_str() else { return false };
    if let Some(base) = motif.hote.strip_prefix("*.") {
        hote == base || hote.ends_with(&format!(".{base}"))
    } else {
        motif.hote == "*" || hote == motif.hote
    }
}

// ---------------------------------------------------------------- stockage cloisonne par site

/// Version du format de `ext-storage.json`.
///
/// Format 1 (jusqu'a la 0.4.111) : `{ "<extension>": { cle: valeur } }`, un seul stockage par
/// extension, quel que soit le site. Or le script d'une extension tourne dans le monde de la
/// page, et partage avec elle `window.ipc` : n'importe quel site lisait tout le stockage de
/// n'importe quelle extension (revue de securite du 2026-12-06 : la liste des sites visites
/// tenue par le Compteur de visites, adresses du reseau de la maison comprises).
///
/// Format 2 : `{ "__format": 2, "<extension>": { "<site>": { cle: valeur } } }`. Une page ne
/// voit et ne touche que le stockage de SON site, celui que WebView2 donne pour le document
/// emetteur (jamais celui que la page annonce). Ce qu'elle y lit, une extension l'a ecrit sur
/// ce site-la : rien qu'elle ne puisse deja savoir. La partition `"*"` garde, en lecture seule,
/// l'ancien stockage commun d'une extension : valeurs par defaut de chaque site jusqu'a sa
/// premiere ecriture.
pub const FORMAT_STOCKAGE: u64 = 2;

/// Partition commune heritee du format 1 (lecture seule).
pub const COMMUN: &str = "*";

/// Taille maximale du stockage d'une extension pour un site (JSON) : une page ne remplit pas le
/// disque en ecrivant sans fin.
pub const TAILLE_MAX_PARTITION: usize = 64 * 1024;

/// Le site d'une adresse, cle de partition : l'hote en minuscules, sans `www.`.
pub fn site_de(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else { return String::new() };
    let hote = u.host_str().unwrap_or("").to_ascii_lowercase();
    hote.strip_prefix("www.").unwrap_or(hote.as_str()).to_string()
}

/// Passe un stockage au format 2 (sans effet s'il y est deja).
///
/// Le Compteur de visites est reparti site par site (chaque site garde son propre compte) ; les
/// autres extensions gardent leur ancien stockage commun dans la partition `"*"`.
pub fn migrer_stockage(ancien: serde_json::Value) -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let Value::Object(racine) = ancien else {
        return json!({ "__format": FORMAT_STOCKAGE });
    };
    if racine.get("__format").and_then(Value::as_u64) == Some(FORMAT_STOCKAGE) {
        return Value::Object(racine);
    }
    let mut neuf = Map::new();
    neuf.insert("__format".into(), json!(FORMAT_STOCKAGE));
    for (ext, valeurs) in racine {
        let Value::Object(valeurs) = valeurs else { continue };
        let mut partitions = Map::new();
        if ext == "compteur-visites" {
            if let Some(Value::Object(visites)) = valeurs.get("visites") {
                for (site, n) in visites {
                    partitions.insert(site.clone(), json!({ "visites": { site.clone(): n.clone() } }));
                }
            }
        } else if !valeurs.is_empty() {
            partitions.insert(COMMUN.into(), Value::Object(valeurs));
        }
        neuf.insert(ext, Value::Object(partitions));
    }
    Value::Object(neuf)
}

/// Un appel `chrome.storage.local` d'une extension, sur la partition d'un site.
///
/// Rend la reponse a donner a la page et `true` si le stockage a change (a enregistrer).
pub fn appel_stockage(
    racine: &mut serde_json::Value,
    ext: &str,
    site: &str,
    op: &str,
    payload: &serde_json::Value,
) -> (serde_json::Value, bool) {
    use serde_json::{json, Map, Value};
    if ext.is_empty() || site.is_empty() || site == COMMUN || ext == "__format" {
        return (Value::Null, false);
    }
    if racine.get("__format").and_then(Value::as_u64) != Some(FORMAT_STOCKAGE) {
        *racine = migrer_stockage(std::mem::take(racine));
    }
    let racine = racine.as_object_mut().expect("migrer_stockage rend un objet");
    let partitions = racine.entry(ext.to_string()).or_insert_with(|| json!({}));
    if !partitions.is_object() {
        *partitions = json!({});
    }
    let partitions = partitions.as_object_mut().expect("objet");
    // La partition du site, sinon les valeurs communes heritees (lecture).
    let lue: Map<String, Value> = partitions
        .get(site)
        .or_else(|| partitions.get(COMMUN))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let cles = |p: &Value| -> Vec<String> {
        match p {
            Value::String(c) => vec![c.clone()],
            Value::Array(cs) => cs.iter().filter_map(|c| c.as_str().map(str::to_string)).collect(),
            _ => Vec::new(),
        }
    };
    let ecrire = |partitions: &mut Map<String, Value>, nouvelle: Map<String, Value>| -> bool {
        if serde_json::to_string(&nouvelle).map(|t| t.len()).unwrap_or(usize::MAX) > TAILLE_MAX_PARTITION {
            alerte!("extension {ext} : stockage de {site} au-dela de {TAILLE_MAX_PARTITION} octets, ecriture refusee");
            return false;
        }
        partitions.insert(site.to_string(), Value::Object(nouvelle));
        true
    };

    match op {
        "storage.get" => {
            let sortie: Map<String, Value> = match payload {
                Value::Null => lue,
                Value::Object(defauts) => defauts
                    .iter()
                    .map(|(c, d)| (c.clone(), lue.get(c).cloned().unwrap_or_else(|| d.clone())))
                    .collect(),
                autre => cles(autre)
                    .into_iter()
                    .filter_map(|c| lue.get(&c).cloned().map(|v| (c, v)))
                    .collect(),
            };
            (Value::Object(sortie), false)
        }
        "storage.set" => {
            let Value::Object(paires) = payload else { return (Value::Null, false) };
            let mut nouvelle = lue;
            for (k, v) in paires {
                nouvelle.insert(k.clone(), v.clone());
            }
            (Value::Null, ecrire(partitions, nouvelle))
        }
        "storage.remove" => {
            let mut nouvelle = lue;
            for c in cles(payload) {
                nouvelle.remove(&c);
            }
            (Value::Null, ecrire(partitions, nouvelle))
        }
        "storage.clear" => (Value::Null, ecrire(partitions, Map::new())),
        _ => (Value::Null, false),
    }
}

// ---------------------------------------------------------------- gabarit « Créer une extension »

/// Site visé par le gabarit : une page d'exemple, pour qu'une extension toute neuve ne touche à
/// aucun des vrais sites de l'utilisateur tant qu'il n'a pas changé `matches`.
pub const SITE_GABARIT: &str = "https://example.com/";

const GABARIT_MANIFESTE: &str = r##"{
  "name": "Mon extension",
  "version": "0.1.0",
  "description": "Ma première extension Trame : une bulle sur example.com.",
  "author": "Moi",
  "matches": ["*://example.com/*"],
  "js": ["contenu.js"],
  "css": ["style.css"],
  "run_at": "document_end",
  "accent": "#f59e0b"
}
"##;

const GABARIT_SCRIPT: &str = r#"// contenu.js : exécuté dans chaque page qui correspond à "matches" (manifest.json),
// une fois la page chargée. Il voit et modifie la page comme un script du site.
//
// À essayer : change le texte, change "matches" pour viser un autre site, puis
// Réglages → Extensions → Trame → « Recharger les extensions » et recharge la page (F5).

// Le stockage de l'extension (propre à chaque site) survit aux redémarrages.
const { visites = 0 } = await chrome.storage.local.get({ visites: 0 });
await chrome.storage.local.set({ visites: visites + 1 });

const bulle = document.createElement("div");
bulle.className = "mon-extension-bulle";
bulle.textContent = `Mon extension marche ! Visite n° ${visites + 1} ici.`;
bulle.title = "Cliquer pour fermer";
bulle.addEventListener("click", () => bulle.remove());
document.body.appendChild(bulle);
"#;

const GABARIT_STYLE: &str = r##"/* style.css : ajouté à la page avant contenu.js. Préfixe tes classes
   (ici « mon-extension- ») pour ne pas toucher à celles du site. */
.mon-extension-bulle {
  position: fixed;
  right: 16px;
  bottom: 16px;
  z-index: 2147483647;
  padding: 10px 14px;
  border-radius: 10px;
  background: #1f2937;
  color: #fde68a;
  font: 600 14px/1.3 "Segoe UI", system-ui, sans-serif;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  cursor: pointer;
}
"##;

/// Pose une extension de départ dans `dossier` (le dossier des extensions du profil) :
/// `mon-extension`, ou `mon-extension-2`, `-3`… si le nom est pris. Ne remplace jamais rien.
/// Rend l'identifiant (le nom du dossier).
pub fn creer_gabarit(dossier: &Path) -> std::io::Result<String> {
    fs::create_dir_all(dossier)?;
    let mut n = 1;
    let (id, chemin) = loop {
        let id = if n == 1 { "mon-extension".to_string() } else { format!("mon-extension-{n}") };
        let chemin = dossier.join(&id);
        if !chemin.exists() {
            break (id, chemin);
        }
        n += 1;
    };
    fs::create_dir(&chemin)?;
    let nom = if n == 1 { "Mon extension".to_string() } else { format!("Mon extension {n}") };
    let manifeste = GABARIT_MANIFESTE.replace("\"Mon extension\"", &format!("\"{nom}\""));
    let ecrit = (|| {
        fs::write(chemin.join("manifest.json"), manifeste)?;
        fs::write(chemin.join("contenu.js"), GABARIT_SCRIPT)?;
        fs::write(chemin.join("style.css"), GABARIT_STYLE)
    })();
    if let Err(e) = ecrit {
        let _ = fs::remove_dir_all(&chemin);
        return Err(e);
    }
    info!("extension de depart creee : {id}");
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aucune_extension_dans_les_pages_internes() {
        let dossier = std::env::temp_dir().join(format!("trame-internes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dossier);
        creer_gabarit(&dossier).unwrap();
        fs::write(
            dossier.join("mon-extension").join("manifest.json"),
            r#"{"name":"Partout","matches":["*://*/*","trame://*/*"],"js":["contenu.js"]}"#,
        )
        .unwrap();
        let exts = charger(&dossier);
        assert_eq!(applicables(&exts, "https://wikipedia.org/").len(), 1);
        assert_eq!(applicables(&exts, "http://192.168.1.23:8720/").len(), 1);
        for interne in ["trame://localhost/reglages.html", "http://trame.localhost/aide.html#x", "file:///C:/a.html"] {
            assert!(applicables(&exts, interne).is_empty(), "{interne}");
        }
        let _ = fs::remove_dir_all(&dossier);
    }

    #[test]
    fn le_gabarit_se_charge_et_ne_remplace_rien() {
        let dossier = std::env::temp_dir().join(format!("trame-gabarit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dossier);
        assert_eq!(creer_gabarit(&dossier).unwrap(), "mon-extension");
        fs::write(dossier.join("mon-extension").join("contenu.js"), "// retouche").unwrap();
        assert_eq!(creer_gabarit(&dossier).unwrap(), "mon-extension-2");
        assert_eq!(fs::read_to_string(dossier.join("mon-extension").join("contenu.js")).unwrap(), "// retouche");
        let exts = charger(&dossier);
        assert_eq!(exts.len(), 2);
        let deux = exts.iter().find(|e| e.id == "mon-extension-2").unwrap();
        assert_eq!(deux.manifeste.name, "Mon extension 2");
        assert!(deux.active, "une extension créée par l'utilisateur est allumée");
        assert!(applicables(&exts, SITE_GABARIT).len() == 2);
        assert!(applicables(&exts, "https://banque.fr/").is_empty(), "aucun vrai site touché");
        // `await` au premier niveau : l'enveloppe doit etre asynchrone.
        assert!(injection(deux).contains("(async function (chrome)"));
        let _ = fs::remove_dir_all(&dossier);
    }

    #[test]
    fn un_site_ne_lit_que_sa_partition() {
        use serde_json::json;
        let mut s = migrer_stockage(json!({}));
        let (_, change) = appel_stockage(&mut s, "compteur-visites", "banque.fr", "storage.set", &json!({"visites": {"banque.fr": 3}}));
        assert!(change);
        let (lu, _) = appel_stockage(&mut s, "compteur-visites", "pirate.fr", "storage.get", &json!(null));
        assert_eq!(lu, json!({}), "un autre site ne voit rien de banque.fr");
        let (lu, _) = appel_stockage(&mut s, "compteur-visites", "banque.fr", "storage.get", &json!(["visites"]));
        assert_eq!(lu, json!({"visites": {"banque.fr": 3}}));
        // Les noms reserves ne sont pas des partitions.
        assert_eq!(appel_stockage(&mut s, "compteur-visites", COMMUN, "storage.set", &json!({"x": 1})).1, false);
        assert_eq!(appel_stockage(&mut s, "__format", "a.fr", "storage.set", &json!({"x": 1})).1, false);
        assert_eq!(appel_stockage(&mut s, "compteur-visites", "", "storage.get", &json!(null)).0, json!(null));
    }

    #[test]
    fn l_ancien_stockage_est_reparti_sans_fuite() {
        use serde_json::json;
        let ancien = json!({
            "compteur-visites": {"visites": {"banque.fr": 4, "192.168.1.23": 17}},
            "temps-lecture": {"masque": true},
            "saute-pub": {"sautees": 12},
            "nuit-douce": {}
        });
        let mut s = migrer_stockage(ancien);
        assert_eq!(s["__format"], json!(FORMAT_STOCKAGE));
        assert_eq!(migrer_stockage(s.clone()), s, "une seconde migration ne change rien");
        assert_eq!(s["compteur-visites"]["banque.fr"], json!({"visites": {"banque.fr": 4}}));
        assert!(s["compteur-visites"].get(COMMUN).is_none(), "l'historique des visites n'est pas commun");
        let (lu, _) = appel_stockage(&mut s, "compteur-visites", "pirate.fr", "storage.get", &json!(null));
        assert_eq!(lu, json!({}));
        let (lu, _) = appel_stockage(&mut s, "compteur-visites", "192.168.1.23", "storage.get", &json!(["visites"]));
        assert_eq!(lu, json!({"visites": {"192.168.1.23": 17}}), "chaque site garde son compte");
        // Les reglages communs restent des valeurs par defaut, jusqu'a la premiere ecriture.
        let (lu, _) = appel_stockage(&mut s, "temps-lecture", "a.fr", "storage.get", &json!(["masque"]));
        assert_eq!(lu, json!({"masque": true}));
        appel_stockage(&mut s, "temps-lecture", "a.fr", "storage.remove", &json!("masque"));
        assert_eq!(appel_stockage(&mut s, "temps-lecture", "a.fr", "storage.get", &json!(null)).0, json!({}));
        assert_eq!(appel_stockage(&mut s, "temps-lecture", "b.fr", "storage.get", &json!(null)).0, json!({"masque": true}));
        // Le compteur du saute-pub repart de l'ancien total.
        let (lu, _) = appel_stockage(&mut s, "saute-pub", "youtube.com", "storage.get", &json!({"sautees": 0, "voiles": 0}));
        assert_eq!(lu, json!({"sautees": 12, "voiles": 0}));
        // Un fichier abime devient un stockage vide, au bon format.
        assert_eq!(migrer_stockage(json!([1, 2])), json!({"__format": FORMAT_STOCKAGE}));
    }

    #[test]
    fn une_page_ne_remplit_pas_le_disque() {
        use serde_json::json;
        let mut s = migrer_stockage(json!({}));
        let gros = "x".repeat(TAILLE_MAX_PARTITION + 1);
        let (_, change) = appel_stockage(&mut s, "saute-pub", "a.fr", "storage.set", &json!({ "k": gros }));
        assert!(!change, "ecriture refusee");
        assert_eq!(appel_stockage(&mut s, "saute-pub", "a.fr", "storage.get", &json!(null)).0, json!({}));
    }

    #[test]
    fn le_site_vient_de_l_adresse() {
        assert_eq!(site_de("https://www.Banque.fr/compte?x=1"), "banque.fr");
        assert_eq!(site_de("http://192.168.1.23:8720/"), "192.168.1.23");
        assert_eq!(site_de("http://trame.localhost/newtab.html"), "trame.localhost");
        assert_eq!(site_de("pas une adresse"), "");
    }

    #[test]
    fn les_motifs_comprennent_les_sous_domaines() {
        let m = compiler_motif("*://*.exemple.fr/*").unwrap();
        assert!(correspond(&m, "https://exemple.fr/a"));
        assert!(correspond(&m, "https://www.exemple.fr/a"));
        assert!(correspond(&m, "http://sous.exemple.fr/a"));
        assert!(!correspond(&m, "https://autre.fr/a"));
        assert!(!correspond(&m, "https://exemple.fr.evil.com/a"));
    }

    #[test]
    fn le_chemin_est_un_glob() {
        let m = compiler_motif("https://exemple.fr/wiki/*").unwrap();
        assert!(correspond(&m, "https://exemple.fr/wiki/Rust"));
        assert!(correspond(&m, "https://exemple.fr/wiki/"));
        assert!(!correspond(&m, "https://exemple.fr/blog/Rust"));
    }

    #[test]
    fn un_schema_impose_est_respecte() {
        let m = compiler_motif("https://exemple.fr/*").unwrap();
        assert!(!correspond(&m, "http://exemple.fr/a"));
    }

    #[test]
    fn glob_quelques_cas() {
        assert!(correspond_glob("/*", "/nimporte/quoi"));
        assert!(correspond_glob("/wiki/*", "/wiki/Rust"));
        assert!(!correspond_glob("/wiki/*", "/blog/Rust"));
        assert!(correspond_glob("*lithium*", "/a/lithium-batterie/x"));
    }

    #[test]
    fn le_blocage_regarde_aussi_la_requete() {
        let motifs: Vec<Motif> = [
            "*://*.doubleclick.net/*",
            "*://www.youtube.com/api/stats/ads*",
            "*://www.youtube.com/pagead/*",
        ]
        .iter()
        .filter_map(|m| compiler_motif(m))
        .collect();
        assert!(est_bloquee(&motifs, "https://googleads.g.doubleclick.net/pagead/id"));
        assert!(est_bloquee(&motifs, "https://www.youtube.com/api/stats/ads?ver=2&ns=yt"));
        assert!(est_bloquee(&motifs, "https://www.youtube.com/pagead/viewthroughconversion/1"));
        assert!(!est_bloquee(&motifs, "https://www.youtube.com/watch?v=abc"));
        assert!(!est_bloquee(&motifs, "https://www.youtube.com/api/stats/watchtime?x=1"));
        assert!(!est_bloquee(&motifs, "https://doubleclick.net.evil.com/a"));
    }

    #[test]
    fn la_regex_js_suit_les_memes_regles() {
        let m = compiler_motif("*://*.youtube.com/*").unwrap();
        let r = motif_en_regex(&m);
        assert_eq!(r, r"^https?:\/\/(?:[^/:]+\.)?youtube\.com(?::\d+)?\/.*");
        let m = compiler_motif("https://exemple.fr/wiki/*").unwrap();
        assert_eq!(motif_en_regex(&m), r"^https:\/\/exemple\.fr(?::\d+)?\/wiki\/.*");
    }
}
