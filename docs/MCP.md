# Serveur MCP de Trame

Trame peut servir une IA : un agent (Claude Code, Claude Desktop, tout client MCP) lui demande
ses fils, ses onglets, le texte des pages et la mémoire de lecture, et, si on le permet, ouvre
ou réveille des onglets. Choix « A » de Clément, 2026-12-13 : **l'IA lit et pilote Trame**, elle
ne s'installe pas dedans.

Code : `src/mcp.rs` (protocole, verrous, HTTP), `src/app/mcp.rs` (réponses sur l'état vivant).
Banc : `node outils/eprouver-mcp.mjs` (vrai binaire, profil jetable, 49 vérifications).

## Ouvrir

Réglages → Confidentialité → **Intelligence artificielle (MCP)** :

| Interrupteur | Défaut | Effet |
|---|---|---|
| Laisser un agent IA lire ce navigateur (`mcp_actif`) | éteint | ouvre `http://127.0.0.1:8796/mcp`, crée `<profil>\mcp.jeton` |
| Fils cloisonnés (`mcp_cloisons`) | éteint | rend les fils cloisonnés visibles à l'agent |
| L'IA peut agir (`mcp_actions`) | éteint | annonce et autorise les 5 outils d'action |

Tout s'applique à chaud. Éteindre la porte la referme tout de suite (503) ; le port reste tenu
jusqu'à la fermeture de Trame. `TRAME_MCP_PORT` change le port (bancs).

## Configurer un client

```json
{
  "mcpServers": {
    "trame": {
      "type": "http",
      "url": "http://127.0.0.1:8796/mcp",
      "headers": { "Authorization": "Bearer <contenu de mcp.jeton>" }
    }
  }
}
```

Claude Code : `claude mcp add --transport http trame http://127.0.0.1:8796/mcp --header "Authorization: Bearer <jeton>"`.

## Outils

Lecture (toujours annoncés) :

| Outil | Rend |
|---|---|
| `trame_etat` | version, nombre de fils/onglets, onglet actif, mémoire mesurée |
| `trame_fils` | les fils d'attention, avec un aperçu de leurs onglets les plus vivants |
| `trame_onglets` | adresse, titre, fil, vitalité, à lire, réveillé, position (filtre `fil`) |
| `trame_texte` | le texte d'un onglet **réveillé** (`onglet`, `max` 500–40 000) |
| `trame_lectures` | les dernières pages de la mémoire de lecture, texte condensé |
| `trame_chercher` | la Couture sans fenêtre : onglets, fils, mémoire de lecture |
| `trame_capsules` | les capsules (fils scellés), ou le contenu d'une seule |

Actions (seulement avec « L'IA peut agir ») :

| Outil | Effet | Refusé si |
|---|---|---|
| `trame_ouvrir` | nouvel onglet, **en arrière-plan** sauf `afficher` ; fil donné, sinon celui affiché, sinon un fil « Agent IA » | pas http(s), page interne, fil privé/cloisonné, plus de 20 par minute |
| `trame_afficher` | montre l'onglet | privé/cloisonné, page interne |
| `trame_reveiller` | recrée la page sans l'afficher (pour `trame_texte` ensuite) | idem |
| `trame_endormir` | détruit la page, garde l'onglet | onglet affiché, épinglé, en incrustation |
| `trame_sceller` | écrit une capsule du fil (ne ferme rien) | fil privé/cloisonné, fil sans page |

Aucun outil ne ferme ni n'efface. Chaque action affiche « IA : … » à l'écran et s'écrit au
journal (`mcp : ACTION …`, adresse réduite au site).

## Garde

1. Écoute sur **127.0.0.1** seulement.
2. **Jeton** de 32 octets (`Authorization: Bearer`), comparé à durée constante, jamais journalisé.
3. En-tête **Host** = `127.0.0.1` ou `localhost` (contre le rebinding DNS d'une page web).
4. **Éteint par défaut** ; les actions ont leur propre interrupteur, vérifié deux fois (fil
   d'écoute, puis boucle de l'application).
5. **Navigation privée jamais décrite**, quel que soit le réglage ; fils cloisonnés exclus par
   défaut. S'applique aux listes, au texte, à la recherche, à l'onglet actif et aux actions.
6. Pages avec un champ de mot de passe : pas de texte (même règle que la mémoire de lecture).

Limite connue : n'importe quel programme qui lit le profil de Clément lit aussi le jeton. Le
jeton protège des pages web et des autres comptes, pas d'un logiciel déjà installé sous sa
session — c'est pour cela que la porte reste fermée tant qu'on ne l'ouvre pas.

## Protocole

Streamable HTTP, sous-ensemble : `POST /mcp` en JSON (`initialize`, `ping`, `tools/list`,
`tools/call`, lots acceptés, notifications → 202). Pas de session, pas de flux SSE : `GET` → 405,
ce que la spécification permet à un serveur qui n'envoie rien de lui-même. Versions 2025-06-18
et 2025-03-26 (celle du client est reprise).
