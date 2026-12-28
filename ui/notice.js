/*
 * La notice de Trame : UNE seule source pour toute l'aide.
 *
 * Lue par :
 *  - la page Notice (`aide.html`, F1) et sa version imprimable (`aide.html?impression`, le PDF) ;
 *  - le calque des raccourcis (Ctrl+/, dans `chrome.js`) ;
 *  - l'hôte, pour l'aide de la Couture et les astuces (`src/aide.rs`, `include_str!`).
 *
 * Ce qui suit le signe « = » est du JSON STRICT (guillemets doubles, pas de virgule finale) :
 * Rust le relit tel quel. Un test (`cargo test aide`) le vérifie, et `outils/tester-ui.mjs`
 * vérifie que chaque raccourci réel de `raccourcis.js` figure dans « raccourcis ».
 *
 * Écrire pour Clément : des phrases simples, ce que ça fait, comment le lancer.
 * Une `commande` d'action est un identifiant de `App::commande` (src/app.rs).
 */
window.NOTICE = {
  "chapitres": [
    {
      "id": "premiers-pas",
      "titre": "Premiers pas",
      "chapeau": "Trame range tes onglets tout seul et les endort quand tu ne t'en sers plus. Trois endroits à connaître : le rail à gauche, la barre en haut, le menu ⋯ de la page.",
      "etapes": [
        { "titre": "Le rail, à gauche", "texte": "Tes onglets, rangés en fils (un fil = un sujet). Clic pour afficher, clic droit pour tout ce qu'on peut faire d'un onglet. Ctrl+B le replie en une colonne d'icônes." },
        { "titre": "La barre, en haut", "texte": "Tape une adresse, une recherche, ou le nom d'un onglet déjà ouvert : c'est la Couture (Ctrl+K)." },
        { "titre": "Le menu ⋯", "texte": "Tout ce qui concerne la page affichée : favori, impression, recherche, rendez-vous. « Plus… », en bas du menu, cache le reste : côte à côte, guetteur, cookies, historique." }
      ],
      "conseils": [
        "F1 ouvre cette notice, sur la fiche qui va avec ce que tu regardes.",
        "Ctrl+/ affiche tous les raccourcis d'un coup d'œil.",
        "Dans la barre, tape une question (« écran en deux », « sortir la vidéo ») : la réponse s'affiche en tête."
      ],
      "actions": [
        { "libelle": "Voir les raccourcis", "commande": "raccourcis" },
        { "libelle": "Ouvrir la Couture", "commande": "couture" }
      ],
      "mots": ["aide", "notice", "commencer", "débuter", "comment", "mode d'emploi", "utiliser", "manuel", "tutoriel"],
      "voir": ["onglets-fils", "couture", "raccourcis"]
    },
    {
      "id": "onglets-fils",
      "titre": "Onglets et fils",
      "chapeau": "Chaque onglet rejoint un fil : celui de la page d'où il vient, ou celui de son site. Un fil garde son nom et ses onglets d'un démarrage à l'autre.",
      "etapes": [
        { "titre": "Retrouver un onglet", "texte": "Tape quelques lettres dans « Filtrer les onglets », en haut du rail (Ctrl+Maj+F) : titre, site ou nom du fil. Le rail ne garde que les onglets trouvés, dans leurs fils. ↑ ↓ choisissent, Entrée ouvre, la croix ou Échap remettent tout." },
        { "titre": "Les plus récents d'abord", "texte": "Le bouton horloge en haut du rail montre tous les onglets à plat, du plus récemment vu au plus ancien, avec leur fil en petit. Un second clic rend le rail habituel. Le filtre marche aussi dans cette vue." },
        { "titre": "Ranger par site", "texte": "Quand plusieurs fils ne contiennent qu'un même site (quatre fils « github.com »), un bouton apparaît en haut du rail : il montre ce qu'il va rassembler, tu décoches ce que tu veux garder à part, puis « Ranger ». « Défaire » reste proposé 30 secondes. Un nom de fil donné à la main est gardé." },
        { "titre": "Renommer un fil", "texte": "Double-clic sur le nom du fil, dans le rail." },
        { "titre": "Ranger les fils", "texte": "Fais glisser la tête d'un fil (son nom) au-dessus ou au-dessous d'un autre. Un trait montre où il tombera." },
        { "titre": "Clic droit sur un onglet", "texte": "Le menu se lit par sections : L'onglet (mettre en veille, recharger, son, dupliquer, fermer), Le garder (épingler, ancrer, à lire plus tard, rendez-vous et fermeture programmée), Ranger (déplacer vers un fil, ajouter le site aux accès rapides), La page (favori, impression, recherche). Le reste — fermer les autres du fil, copier l'adresse ou le titre, côte à côte, navigation privée, cookies, guetteur, historique, aide — est sous « Plus… ». Survole une ligne : son explication s'affiche en bas du menu." }
      ],
      "conseils": [
        "Un onglet dont tu ne te sers plus s'endort : il ne prend plus de mémoire, et un clic le réveille là où tu en étais.",
        "Ancrer un onglet (clic droit) l'empêche de s'endormir.",
        "Ctrl+Maj+T rouvre le dernier onglet fermé. Ctrl+1 à Ctrl+9 vont à l'onglet n° 1 à 9.",
        "Un lien du même site s'ouvre dans l'onglet. Un lien vers un autre site (la description d'une vidéo, par exemple) s'ouvre dans un nouvel onglet juste à côté : la page d'où tu viens reste là, et fermer le nouvel onglet t'y ramène. Les résultats d'un moteur de recherche restent dans l'onglet.",
        "Ctrl+clic ou clic du milieu sur un lien : nouvel onglet à côté, sans quitter ta page.",
        "Une même adresse ouverte plusieurs fois porte un badge « ×2 » : un clic dessus garde cet onglet et ferme les copies (Ctrl+Maj+T rouvre la dernière).",
        "Un onglet ouvert seul (depuis la barre, ou un nouvel onglet mené sur un site) rejoint le fil de ce site s'il en existe un, au lieu d'ouvrir un fil de plus.",
        "Le filtre ne cherche que dans les onglets ouverts. En bas de la liste filtrée, « Chercher aussi… » passe la même recherche à la Couture : historique, favoris et pages lues."
      ],
      "actions": [
        { "libelle": "Filtrer les onglets", "commande": "filtrer-rail" },
        { "libelle": "Rouvrir le dernier fermé", "commande": "rouvrir" },
        { "libelle": "Nouvel onglet", "commande": "nouvel-onglet" }
      ],
      "mots": ["onglet", "onglets", "fil", "fils", "groupe", "filtrer", "filtre", "retrouver", "chercher un onglet", "trouver un onglet", "même site", "regrouper", "ranger par site", "récents", "dernier onglet", "doublon", "copie", "en double", "lien", "liens", "autre site", "nouvel onglet", "clic du milieu", "renommer", "ranger", "veille", "endormi", "dormir", "ancrer", "rouvrir", "fermé", "dupliquer", "réveiller"],
      "voir": ["rail-acces", "trame", "rendez-vous"]
    },
    {
      "id": "rail-acces",
      "titre": "Le rail, les accès rapides et les favoris",
      "chapeau": "Trois sortes de raccourcis, à ne pas confondre : l'accès rapide ouvre un SITE, le favori retrouve une PAGE précise, l'onglet épinglé est un onglet OUVERT que tu gardes à demeure.",
      "etapes": [
        { "titre": "Accès rapide = un site", "texte": "Les icônes sous le logo du rail (10 places). Un clic ouvre toujours le site dans un nouvel onglet. Clic droit sur un onglet → « Ajouter le site aux accès rapides »." },
        { "titre": "Favori = une page", "texte": "Ctrl+D ou l'étoile de la barre : la page est gardée, et une fenêtre s'ouvre sous l'étoile pour changer son nom, la ranger dans un dossier ou la supprimer. Le favori ramène à l'onglet où la page est ouverte, sinon il l'ouvre." },
        { "titre": "Tous les favoris", "texte": "Clic droit sur l'étoile (ou Ctrl+Maj+O) : le volet des favoris s'ouvre à droite, sans quitter la page. Tape pour chercher, choisis un dossier en haut, clic pour ouvrir, double-clic sur un nom pour le renommer, glisse un favori sur un dossier pour l'y ranger. Échap le referme." },
        { "titre": "Onglet épinglé = un onglet gardé ouvert", "texte": "Clic droit sur un onglet → « Épingler » : il devient une tuile sous les accès rapides, hors des fils, avec le nombre de messages non lus quand le site l'annonce. Il ne s'endort jamais, Ctrl+W et « fermer le fil » ne le ferment pas, et il se rouvre au démarrage. **Il garde son site** : un lien suivi dedans qui mène ailleurs s'ouvre dans un onglet normal, la tuile ne change pas de site ; taper une adresse dans la barre, en revanche, navigue dans l'onglet (tu l'as demandé là). Pour Gmail, une messagerie, Home Assistant. Clic droit sur la tuile → « Désépingler »." },
        { "titre": "Dossiers de favoris", "texte": "Sur le Nouvel onglet, les dossiers se choisissent au-dessus des favoris ; « + dossier » en crée un, clic droit sur un dossier pour le renommer ou le supprimer (ses favoris restent). Clic droit sur un favori → « Modifier… » pour son nom, son adresse et son dossier." },
        { "titre": "Replier le rail", "texte": "Ctrl+B : le rail devient une colonne d'icônes. Son aspect se choisit dans Réglages → Apparence." }
      ],
      "conseils": [
        "Les favoris sortent aussi dans la barre dès que tu tapes leur nom, et en tuiles sur la page Nouvel onglet.",
        "Les dossiers des favoris importés de Chrome, Edge ou Firefox sont gardés.",
        "Un site trop large pour la place laissée par le rail (AliExpress…) est dézoomé tout seul, juste assez pour tenir, jamais sous 67 %. Ctrl+0 le remet à 100 % pour ce site."
      ],
      "actions": [
        { "libelle": "Ouvrir le volet des favoris", "commande": "favoris" },
        { "libelle": "Replier ou déplier le rail", "commande": "rail" }
      ],
      "mots": ["rail", "accès rapide", "acces", "favori", "favoris", "épingler", "épinglé", "epingler", "tuile", "gérer les favoris", "gestionnaire de favoris", "volet des favoris", "chercher un favori", "étoile", "marque-page", "signet", "replier", "barre latérale", "dossier", "dossier de favoris", "renommer un favori", "modifier un favori", "supprimer un favori", "page coupée", "trop large", "défilement horizontal", "zoom automatique"],
      "voir": ["onglets-fils", "sauvegarde"]
    },
    {
      "id": "couture",
      "titre": "La Couture : la barre qui cherche partout",
      "chapeau": "Une seule saisie pour tout : adresse, recherche sur le web, onglets ouverts, fils, historique, favoris, commandes et aide.",
      "etapes": [
        { "titre": "Entrée", "texte": "Va à l'adresse ou lance la recherche dans l'onglet affiché." },
        { "titre": "Alt + Entrée", "texte": "Ouvre dans un nouvel onglet du même fil, juste sous la page où tu es." },
        { "titre": "Maj + Entrée", "texte": "Ouvre à côté de la page affichée (côte à côte)." }
      ],
      "conseils": [
        "Commence par « > » pour les commandes de Trame (veille, capsule, trame…).",
        "Commence par « ? » pour retrouver une page lue : « ? électrolyte solide » montre la page et le passage.",
        "Alt + clic sur un lien ouvre un coup d'œil : la page s'affiche par-dessus, sans quitter la tienne.",
        "Le moteur de recherche se change dans les Réglages (Ctrl+,)."
      ],
      "actions": [
        { "libelle": "Ouvrir la Couture", "commande": "couture" }
      ],
      "mots": ["couture", "barre", "adresse", "recherche", "chercher", "historique", "commande", "moteur", "coup d'oeil", "coup d'œil", "aperçu", "mémoire de lecture", "lu"],
      "voir": ["cote-a-cote", "onglets-fils"]
    },
    {
      "id": "cote-a-cote",
      "titre": "Côte à côte : deux pages dans la fenêtre",
      "resume": "Maj + clic sur un onglet du rail, ou Maj + Entrée dans la barre. Le côté se choisit, la séparation se glisse.",
      "chapeau": "Deux pages dans la même fenêtre, pour comparer deux produits, lire en prenant des notes ou suivre une vidéo pendant que tu cherches autre chose.",
      "etapes": [
        { "titre": "Maj + clic sur un onglet", "texte": "L'onglet s'ouvre du côté opposé à la page que tu lis : à droite si tu lis à gauche, à gauche si tu lis à droite. La page que tu lis ne change jamais de côté." },
        { "titre": "Maj + Entrée dans la barre", "texte": "Ce que tu viens de taper s'ouvre à droite, ta page reste à gauche." },
        { "titre": "Menu ⋯ → « Plus… » → Côte à côte", "texte": "Deux lignes disent le côté : « À gauche » et « À droite ». Elles mettent à côté le dernier onglet que tu as regardé. Par un clic droit sur un onglet du rail, c'est cet onglet qui se place." },
        { "titre": "Clic droit sur un onglet du rail", "texte": "Pendant un côte à côte : « Remplacer la page de gauche » ou « Remplacer la page de droite ». C'est ainsi qu'on change la page de gauche." }
      ],
      "conseils": [
        "Glisse la séparation pour changer les largeurs (20 à 80 %).",
        "Un clic dans une page la rend active : la barre d'adresse et les raccourcis visent celle-là.",
        "Revenir à une seule page : clique dans la page à garder, puis menu ⋯ → Côte à côte → Quitter. C'est toujours la page active (celle où tu as cliqué en dernier) qui reste en pleine page.",
        "Cliquer sur un autre onglet du rail l'affiche seul, mais ne défait pas le côte à côte : recliquer sur l'une des deux pages les ramène ensemble. Seul « Quitter » les sépare pour de bon.",
        "Menu ⋯ → Côte à côte : Inverser (échange gauche et droite), Lier le défilement (les deux pages défilent ensemble), Quitter.",
        "Il faut au moins deux onglets ouverts. Deux pages au plus."
      ],
      "actions": [
        { "libelle": "Essayer maintenant", "commande": "cote" }
      ],
      "mots": ["côte à côte", "cote a cote", "split", "split view", "écran partagé", "partager l'écran", "diviser", "deux pages", "deux écrans", "écran en deux", "comparer", "séparer", "moitié", "à côté", "quitter", "défaire", "pleine page", "une seule page", "annuler", "gauche", "droite", "remplacer", "destination", "changer de page"],
      "voir": ["video", "couture", "raccourcis"]
    },
    {
      "id": "video",
      "titre": "Vidéo flottante : sortir une vidéo de la page",
      "resume": "Souris sur la vidéo : « Vidéo seule » (Alt+P, l'image seule) ou « Fenêtre à part » (Alt+Maj+P, toute la page et ses commandes). Les deux laissent changer d'onglet.",
      "chapeau": "Passe la souris sur une vidéo : une pastille apparaît en haut de l'image, avec deux boutons. Les deux te laissent changer d'onglet pendant que la vidéo continue. La différence : ce qui sort.",
      "etapes": [
        { "titre": "« Vidéo seule » (Alt+P)", "texte": "Seule l'image sort, dans une petite fenêtre au-dessus de tout, que tu poses où tu veux (même sur un autre écran). Commandes : lecture et pause, rien d'autre. La page reste dans son onglet." },
        { "titre": "« Fenêtre à part » (Alt+Maj+P)", "texte": "Toute la page de la vidéo part dans sa propre fenêtre, toujours au premier plan. Tu gardes toutes les commandes du lecteur : avancer, volume, qualité, vidéo suivante. L'onglet quitte le rail le temps du voyage." },
        { "titre": "Ramener", "texte": "« Vidéo seule » : bouton de retour de la petite fenêtre, ou Alt+P. « Fenêtre à part » : bouton « Ramener » en haut de la fenêtre (au survol), Alt+Maj+P, ou Alt+F4." }
      ],
      "conseils": [
        "Pour regarder YouTube en naviguant ailleurs avec toutes les commandes : « Fenêtre à part ».",
        "Pour juste garder un coin d'image pendant que tu travailles : « Vidéo seule ».",
        "Une vidéo sortie n'est jamais endormie par Trame, même si tu changes longtemps d'onglet.",
        "Plein écran d'une vidéo : Réglages → Apparence → « Vidéo en plein écran » choisit s'il prend la fenêtre (par défaut), tout l'écran, ou seulement la page. Échap en sort."
      ],
      "actions": [],
      "mots": ["vidéo", "video", "flottante", "sortir", "fenêtre", "mini", "incrustation", "picture in picture", "pip", "regarder", "lecteur", "plein écran", "par-dessus", "au premier plan", "détacher"],
      "voir": ["cote-a-cote", "zappeur"]
    },
    {
      "id": "rendez-vous",
      "titre": "Rendez-vous et fermeture programmée",
      "chapeau": "Mettre une page de côté jusqu'à plus tard, ou la laisser partir toute seule.",
      "resume": "Clic droit sur un onglet → « Rendez-vous, fermeture programmée », puis choisis quand.",
      "etapes": [
        { "titre": "Rendez-vous", "texte": "Clic droit sur un onglet, même endormi (ou menu ⋯ pour la page affichée) → « Rendez-vous, fermeture programmée » → « Dans 1 h », « Ce soir », « Demain matin », « Ce week-end » ou « Lundi ». L'onglet quitte le rail et s'endort, puis revient seul à l'heure dite, marqué « revenu »." },
        { "titre": "Fermeture programmée", "texte": "Au même endroit, sous « Fermer tout seul » : « Dans 1 h », « Dans 3 h » ou « Ce soir ». L'onglet part tout seul ; Ctrl+Maj+T le rouvre. Pour changer d'avis : « Annuler », au même endroit." },
        { "titre": "Ceux qui attendent", "texte": "Une ligne en bas du rail liste les rendez-vous à venir." }
      ],
      "conseils": [
        "Un onglet en rendez-vous ne prend aucune mémoire pendant l'attente.",
        "Pour les sites seulement : les pages de Trame (Notice, Réglages…) n'ont pas de rendez-vous."
      ],
      "actions": [],
      "mots": ["rendez-vous", "rappel", "plus tard", "lire plus tard", "demain", "ce soir", "minuterie", "fermeture", "fermer automatiquement", "programmer"],
      "voir": ["onglets-fils", "guetteur"]
    },
    {
      "id": "guetteur",
      "titre": "Le guetteur : surveiller un prix, un stock",
      "chapeau": "Tu désignes un morceau de page (un prix, « en stock », un résultat) et Trame te prévient quand il change.",
      "etapes": [
        { "titre": "Désigner", "texte": "Affiche la page, puis menu ⋯ → « Plus… » → « Guetter un élément de cette page », puis clique sur le prix ou le texte à surveiller. Échap annule." },
        { "titre": "Trame relit", "texte": "Toutes les 30 minutes, dans une page cachée et muette, jamais quand le PC manque de mémoire." },
        { "titre": "Il te prévient", "texte": "Message « 39,90 € → 34,90 € », clignotement dans la barre des tâches, pastille sur ⋯." }
      ],
      "conseils": [],
      "actions": [],
      "mots": ["guetter", "guetteur", "surveiller", "prix", "stock", "alerte", "baisse", "changement", "promo"],
      "voir": ["rendez-vous"]
    },
    {
      "id": "zappeur",
      "titre": "Zappeur et saute-pub",
      "chapeau": "Faire disparaître ce qui gêne dans une page, et passer les pubs de YouTube.",
      "etapes": [
        { "titre": "Le zappeur", "texte": "L'icône œil barré ouvre un panneau à droite : « Choisir un élément dans la page », clique, et il disparaît, sur ce site seulement. Pendant le choix, la page se range à gauche du panneau : ce qu'il couvrait se choisit aussi. Échap annule. Quand un bloc n'est reconnaissable que par sa place, Trame le repère plutôt par son titre (« le rayon Jeux intégrés »), pour qu'il reste le bon même si le site change l'ordre." },
        { "titre": "Ce qui est caché ici", "texte": "En haut du panneau, les règles qui cachent quelque chose sur la page ouverte, avec une petite image et un nom en clair. Survole une règle : ce qu'elle cache réapparaît, entouré. L'œil le montre tant que tu appuies. Les règles sans effet ici et celles des autres sites sont repliées." },
        { "titre": "La fiche d'une règle", "texte": "Un clic sur une règle ouvre sa fiche : son nom, où elle vaut (cette page, tout le site, tous les sites), ce qu'elle fait (cacher, replier, élargir…), et si son repère est fiable. « Rechoisir l'élément » la refait au clic ; le sélecteur CSS reste dans « Détails techniques »." },
        { "titre": "Les préréglages", "texte": "Tout prêts : YouTube sans Shorts, Anime-Sama sans encarts de pub, YouTube sans encarts de pub (coupé : YouTube peut le repérer et bloquer la lecture, vidéo noire)." },
        { "titre": "Le saute-pub", "texte": "Extension livrée, coupée par défaut : rend les pubs de YouTube muettes et clique « Passer » dès qu'il apparaît (sans les accélérer : YouTube le repérait), et saute les passages sponsorisés." }
      ],
      "conseils": [],
      "actions": [
        { "libelle": "Ouvrir le zappeur", "commande": "zap" }
      ],
      "mots": ["zap", "zappeur", "masquer", "cacher", "pub", "publicité", "annonce", "shorts", "bloquer", "saute-pub", "sponsor", "élément"],
      "voir": ["extensions", "video"]
    },
    {
      "id": "prive",
      "titre": "Navigation privée",
      "chapeau": "Un fil à part, qui ne garde rien : ni connexions, ni cookies, ni historique.",
      "etapes": [
        { "titre": "Ouvrir", "texte": "Ctrl+Maj+N, le bouton « Privé » en bas du rail, ou le Nouvel onglet." },
        { "titre": "Ce qui est oublié", "texte": "Les onglets privés ne sont jamais sauvegardés, rien n'entre dans l'historique ni dans la mémoire de lecture." },
        { "titre": "Effacé", "texte": "Tout ce que la navigation privée a écrit est effacé au démarrage suivant." },
        { "titre": "Les cookies d'un seul site", "texte": "Hors navigation privée, les cookies sont gardés. Menu ⋯ → « Plus… » → « Effacer les cookies de ce site » : ce site seul (sous-domaines compris) vous déconnecte et redemande votre choix de cookies ; les autres sites ne bougent pas." }
      ],
      "conseils": [
        "Pour garder des comptes séparés de façon durable, un fil cloisonné (bouclier dans l'en-tête du fil) a son propre profil et ses propres extensions."
      ],
      "actions": [
        { "libelle": "Ouvrir un onglet privé", "commande": "prive" }
      ],
      "mots": ["privé", "prive", "incognito", "anonyme", "secret", "cookies", "effacer les cookies", "consentement", "bandeau", "cloisonné", "profil", "compte"],
      "voir": ["onglets-fils", "extensions"]
    },
    {
      "id": "trame",
      "titre": "La trame : la vue d'ensemble",
      "chapeau": "Tous tes fils d'un coup d'œil, tissés dans le temps.",
      "etapes": [
        { "titre": "Ouvrir", "texte": "Ctrl+Espace. La même touche la referme." },
        { "titre": "Lire", "texte": "Chaque fil est une bande, le temps va de gauche à droite, un gros nœud = un onglet que tu utilises beaucoup." },
        { "titre": "Ranger", "texte": "Glisse un nœud sur une autre bande pour changer l'onglet de fil." }
      ],
      "conseils": [],
      "actions": [
        { "libelle": "Voir la trame", "commande": "trame" }
      ],
      "mots": ["trame", "vue", "ensemble", "tissée", "carte", "chronologie"],
      "voir": ["onglets-fils"]
    },
    {
      "id": "extensions",
      "titre": "Extensions",
      "chapeau": "Trame accepte les extensions de Chrome (Bitwarden, uBlock…) et dit ce que chacune coûte en mémoire.",
      "etapes": [
        { "titre": "Installer", "texte": "Ouvre la fiche de l'extension sur le magasin de Chrome dans Trame et clique « Ajouter à Chrome ». Ou Réglages → Extensions → « Ajouter une extension Chrome »." },
        { "titre": "Le puzzle", "texte": "Le bouton puzzle de la barre liste tes extensions : clic sur une ligne pour l'ouvrir, interrupteur pour l'éteindre." },
        { "titre": "Épingler", "texte": "L'épingle met l'icône de l'extension dans la barre, à gauche du puzzle." },
        { "titre": "Désactiver, retirer", "texte": "Réglages → Extensions : « Désactiver » l'éteint en gardant ses données (connexion, réglages) ; « Retirer » la désinstalle, son dossier part dans les archives. Si l'une fait planter Trame, le mode sans échec démarre sans elles (voir Dépannage)." },
        { "titre": "Garder ses réglages", "texte": "« Exporter ses réglages… » sur une extension (Bitwarden…) : un fichier chiffré par un mot de passe, remis par Données et sauvegarde → « Restaurer… »." }
      ],
      "conseils": [
        "Pas besoin de redémarrer : une extension installée marche tout de suite."
      ],
      "actions": [
        { "libelle": "Ouvrir les réglages", "commande": "reglages" }
      ],
      "mots": ["extension", "extensions", "module", "plugin", "puzzle", "installer", "chrome web store", "magasin", "épingler", "désactiver", "retirer", "désinstaller", "exporter", "bitwarden"],
      "voir": ["creer-extension", "zappeur", "prive", "depannage", "sauvegarde"]
    },
    {
      "id": "creer-extension",
      "titre": "Créer ton extension",
      "chapeau": "Une extension Trame, c'est un dossier avec trois petits fichiers : elle ajoute du style ou du code aux sites que tu choisis. Le Bloc-notes suffit pour l'écrire.",
      "resume": "Réglages → Extensions → Trame → « Créer une extension » : Trame pose un modèle qui marche déjà, il reste à le modifier.",
      "etapes": [
        { "titre": "1. Partir du modèle", "texte": "Bouton « Créer une extension » ci-dessous (ou Réglages → Extensions → Trame). Trame crée le dossier « mon-extension », l'ouvre, et affiche example.com : la bulle en bas à droite prouve qu'elle marche." },
        { "titre": "2. Choisir les sites", "texte": "Dans manifest.json, « matches » dit où elle agit : *://example.com/* pour un site, *://*.wikipedia.org/* pour un site et ses sous-domaines, *://*/* pour tous les sites." },
        { "titre": "3. Écrire le code", "texte": "contenu.js tourne dans la page une fois qu'elle est chargée : il lit et change la page comme un script du site. style.css est ajouté juste avant." },
        { "titre": "4. Essayer", "texte": "Enregistre, puis Réglages → Extensions → Trame → « Recharger les extensions », et recharge la page avec F5." },
        { "titre": "5. Retenir des choses", "texte": "chrome.storage.local.get et set gardent des valeurs d'une visite à l'autre, même après un redémarrage. Chaque site a son propre stockage." }
      ],
      "code": [
        { "titre": "manifest.json : la carte d'identité", "texte": "{\n  \"name\": \"Mon extension\",\n  \"version\": \"0.1.0\",\n  \"description\": \"Ce qu'elle fait, en une phrase.\",\n  \"matches\": [\"*://example.com/*\"],\n  \"js\": [\"contenu.js\"],\n  \"css\": [\"style.css\"]\n}" },
        { "titre": "contenu.js : ce qu'elle fait", "texte": "const { visites = 0 } = await chrome.storage.local.get({ visites: 0 });\nawait chrome.storage.local.set({ visites: visites + 1 });\n\nconst bulle = document.createElement(\"div\");\nbulle.className = \"mon-extension-bulle\";\nbulle.textContent = `Visite n° ${visites + 1} ici.`;\nbulle.addEventListener(\"click\", () => bulle.remove());\ndocument.body.appendChild(bulle);" },
        { "titre": "style.css : son apparence", "texte": ".mon-extension-bulle {\n  position: fixed; right: 16px; bottom: 16px; z-index: 2147483647;\n  padding: 10px 14px; border-radius: 10px;\n  background: #1f2937; color: #fde68a; cursor: pointer;\n}" },
        { "titre": "Recettes", "texte": "// Agrandir le texte d'un site\nchrome.dom.style(\"body { font-size: 18px !important; }\");\n\n// Cacher un élément gênant\ndocument.querySelector(\"#bandeau\")?.remove();\n\n// Agir aussi sur ce que le site ajoute plus tard\nnew MutationObserver(() => {\n  document.querySelectorAll(\".pub\").forEach((n) => n.remove());\n}).observe(document.body, { childList: true, subtree: true });" }
      ],
      "conseils": [
        "Préfixe tes classes CSS (« mon-extension-… ») pour ne pas toucher à celles du site.",
        "Une extension qui change l'apparence des sites : ajoute \"enabled_by_default\": false au manifeste, elle arrivera éteinte chez ceux à qui tu la donnes.",
        "Rien ne se passe ? trame.log, dans le dossier du profil (Réglages → Données), dit quel manifeste est illisible ou quel fichier manque ; les erreurs du script s'affichent dans la console de la page, précédées de [trame].",
        "Pour la partager : envoie le dossier. L'autre le dépose dans son dossier d'extensions (« Ouvrir le dossier », au même endroit des réglages), puis « Recharger les extensions ».",
        "Une extension peut lire toutes les pages qu'elle vise : n'installe que du code que tu as lu.",
        "Ce qu'elle ne sait pas faire : pas d'icône dans la barre, pas de gestion des onglets ni des requêtes réseau. Pour ça, une extension Chrome (fiche Extensions)."
      ],
      "actions": [
        { "libelle": "Créer une extension", "commande": "creer-extension" },
        { "libelle": "Ouvrir les réglages", "commande": "reglages" }
      ],
      "mots": ["créer", "écrire", "programmer", "développer", "fabriquer", "plugin", "module", "extension", "manifest", "script", "javascript", "css", "personnaliser", "modèle", "gabarit"],
      "voir": ["extensions", "zappeur"]
    },
    {
      "id": "ia-mcp",
      "titre": "Laisser une IA lire et piloter Trame",
      "chapeau": "Ton assistant (Claude, ou tout client MCP) peut demander à Trame où tu en es : tes fils, tes onglets, le texte des pages ouvertes, ta mémoire de lecture. S'il en a le droit, il peut aussi ouvrir une page ou réveiller un onglet. Tout reste sur ce PC.",
      "resume": "Réglages → Confidentialité → Intelligence artificielle (MCP) : deux interrupteurs, éteints au départ. Le premier laisse lire, le second laisse agir.",
      "etapes": [
        { "titre": "1. Ouvrir la porte", "texte": "Allume « Laisser un agent IA lire ce navigateur ». Trame ouvre http://127.0.0.1:8796/mcp, joignable de ce PC seulement, et crée un jeton." },
        { "titre": "2. Donner le jeton à l'assistant", "texte": "« Afficher » puis « Copier », et colle-le dans la configuration de ton client MCP (exemple ci-dessous). Sans jeton, Trame ne répond à personne." },
        { "titre": "3. Lui poser la question", "texte": "« Où en étais-je sur tel sujet ? », « Résume l'onglet que je lis », « Qu'ai-je lu sur ce site la semaine dernière ? » : il lit tes fils plutôt que des onglets isolés." },
        { "titre": "4. Le laisser agir (si tu veux)", "texte": "« L'IA peut agir » lui permet d'ouvrir une page en arrière-plan, d'afficher, réveiller ou endormir un onglet, de sceller un fil. Chaque action s'affiche en bas de l'écran (« IA : … »)." }
      ],
      "code": [
        { "titre": "Configuration d'un client MCP (HTTP)", "texte": "{\n  \"mcpServers\": {\n    \"trame\": {\n      \"type\": \"http\",\n      \"url\": \"http://127.0.0.1:8796/mcp\",\n      \"headers\": { \"Authorization\": \"Bearer <le jeton copié>\" }\n    }\n  }\n}" }
      ],
      "conseils": [
        "La navigation privée n'est jamais montrée à l'IA. Les fils cloisonnés non plus, sauf si tu l'autorises.",
        "L'IA ne peut jamais fermer un onglet ni effacer quoi que ce soit, et n'ouvre que des adresses web (http, https).",
        "Un onglet endormi n'a plus de texte : demande-lui de le réveiller d'abord, ou de chercher dans ta mémoire de lecture.",
        "Éteindre l'interrupteur referme la porte tout de suite, sans redémarrer Trame."
      ],
      "actions": [
        { "libelle": "Ouvrir les réglages", "commande": "reglages" }
      ],
      "mots": ["ia", "intelligence artificielle", "mcp", "claude", "chatgpt", "assistant", "agent", "automatiser", "jeton", "serveur", "api", "lire", "piloter", "contexte"],
      "voir": ["prive", "creer-extension"]
    },
    {
      "id": "sauvegarde",
      "titre": "Sauvegarde, téléchargements et mises à jour",
      "chapeau": "Garder ses fils et ses réglages en lieu sûr, retrouver ses fichiers, rester à jour.",
      "etapes": [
        { "titre": "Sauvegarde", "texte": "Réglages → Données et sauvegarde → « Sauvegarder… » : un fichier .trame qui emporte réglages, fils, favoris, accès et la liste des extensions Chrome. Jamais les connexions ni les cookies des sites." },
        { "titre": "Sauvegarde automatique", "texte": "Même page : allume « Sauvegarder le profil automatiquement », puis « Dossier → Choisir… » (de préférence hors de Trame, sur un autre disque ou un dossier synchronisé). Trame en écrit une toutes les N heures et garde les dernières. « Sauvegarder maintenant » essaie tout de suite : « Dernière sauvegarde » affiche alors l'heure." },
        { "titre": "Réglages des extensions", "texte": "Coche « Réglages des extensions Chrome » (Bitwarden, Joko…) et choisis un mot de passe : ils sont chiffrés avec lui. Trame ne le garde pas. Les sauvegardes automatiques ne les emportent jamais." },
        { "titre": "Restaurer à la carte", "texte": "« Restaurer… » montre ce que contient le fichier : décoche ce que tu ne veux pas remettre, extension par extension. Les extensions qui manquent sont réinstallées depuis le magasin. Un fichier retouché ou abîmé est signalé en rouge." },
        { "titre": "Une seule extension", "texte": "Réglages → Extensions → « Exporter ses réglages… » sur une extension : un fichier chiffré pour elle seule. On le remet par « Restaurer… »." },
        { "titre": "Historique", "texte": "Ctrl+H, ou menu ⋯ → « Plus… » → Historique : les pages visitées, jour par jour, avec une recherche. Un clic sur un site ne montre que lui ; la croix retire une page, « Effacer… » une période." },
        { "titre": "Téléchargements", "texte": "Ctrl+J. Les fichiers vont dans le dossier de Trame, jamais écrasés ; le dossier se change sur la même page." },
        { "titre": "Rangement", "texte": "Réglages → Téléchargements → « Ranger les téléchargements » : chaque fichier arrive directement dans son sous-dossier (Images, Vidéos, Documents…), selon son type ou selon une règle (« tout ce qui vient de pronote.fr → École »). Les règles passent avant les types ; « Essayer » montre où irait un fichier. Sur la page des téléchargements, « Remettre à la racine » annule un rangement." },
        { "titre": "Doublons", "texte": "Quand un fichier arrive alors qu'un identique (même contenu, octet par octet) est déjà là, la page des téléchargements affiche « Déjà là » : « Garder les deux », ou « Mettre celui-ci à la Corbeille » (récupérable). Se coupe dans Réglages → Téléchargements → Options." },
        { "titre": "Ranger ce qui est déjà en vrac", "texte": "Réglages → Téléchargements → « Voir l'aperçu… » : Trame montre où irait chaque fichier déjà à la racine, puis range sur « Ranger ». Les noms ne changent pas. « Défaire » remet tout en place pendant 30 jours." },
        { "titre": "Mises à jour", "texte": "Trame propose seul une nouvelle version (fenêtre en bas à droite), avec ce qu'elle apporte : « Installer » suffit, « Tout lire… » montre les notes complètes. Au premier démarrage d'une nouvelle version, une carte dit « Trame est à jour »." },
        { "titre": "Nouveautés", "texte": "Menu ⋯ → « Plus… » → Nouveautés, ou Réglages → Général : ce qui a changé, version par version, lu sur GitHub (une copie reste sur le PC pour le hors ligne). La version installée porte une pastille." }
      ],
      "conseils": [
        "Les favoris s'exportent et s'importent au format de Chrome, Edge et Firefox, dossiers compris.",
        "Le rangement choisit le dossier avant que le fichier arrive : rien ne tourne en fond. Ce qui était déjà en vrac ne bouge que sur « Ranger », après l'aperçu.",
        "L'idée du rangement vient de FolderFresh, de Trihedron1240 (github.com/Trihedron1240/FolderFresh). Merci à lui."
      ],
      "actions": [
        { "libelle": "Historique", "commande": "historique" },
        { "libelle": "Téléchargements", "commande": "telechargements" },
        { "libelle": "Nouveautés", "commande": "nouveautes" },
        { "libelle": "Réglages", "commande": "reglages" }
      ],
      "mots": ["sauvegarde", "sauvegarder", "restaurer", "exporter", "importer", "bitwarden", "réglages des extensions", "mot de passe", "chiffré", "téléchargement", "téléchargements", "fichier", "ranger", "rangement", "trier", "classer", "vrac", "doublon", "doublons", "double", "corbeille", "défaire", "folderfresh", "mise à jour", "version", "nouveautés", "nouveauté", "changements", "journal des changements", "changelog", "quoi de neuf", "réglages", "paramètres", "options"],
      "voir": ["rail-acces", "extensions"]
    },
    {
      "id": "depannage",
      "titre": "Quand quelque chose ne va pas",
      "resume": "Réglages → Général → Dépannage : « Réparer Trame », puis redémarrer. Si ça ne suffit pas : « Rapport pour Claude ».",
      "chapeau": "Une page qui ne bouge plus, un lecteur vidéo figé, un menu bizarre : Trame se répare sans rien perdre, et sait écrire un rapport pour trouver la cause.",
      "etapes": [
        { "titre": "Réparer Trame", "texte": "Réglages → Général → Dépannage → Réparer. Vide les caches du moteur, remet à neuf les extensions livrées et les réglages de mémoire et de veille. Fils, favoris, accès rapides et connexions restent. Le compte rendu sous le bouton dit ce qui a été fait et ce qui n'a pas été touché. Redémarre Trame ensuite." },
        { "titre": "Mode sans échec", "texte": "Si une extension Chrome fait planter Trame : après deux démarrages ratés de suite, Trame redémarre tout seul sans les extensions Chrome et ouvre leur liste. Désactive la fautive (Trame la nomme s'il la soupçonne), puis « Redémarrer normalement ». Aussi en tenant Maj au lancement, ou par « Redémarrer en mode sans échec » dans Dépannage." },
        { "titre": "Rapport pour Claude", "texte": "Même endroit, « Écrire le rapport » : un fichier dans tes téléchargements (versions, extensions, réglages, fin du journal), sans les pages visitées. Envoie-le à Claude." },
        { "titre": "Après chaque mise à jour", "texte": "Trame vérifie tout seul ses fichiers et ses extensions au premier démarrage, et dit ce qu'il a remis à neuf." },
        { "titre": "Accélération matérielle", "texte": "Même endroit : la couper fait dessiner les pages sans la carte graphique. Utile contre un affichage noir ou qui clignote ; plus lent sur les pages lourdes et la vidéo. Change au redémarrage." }
      ],
      "conseils": [
        "Plus besoin de désinstaller et de tout effacer : « Réparer Trame » fait le même ménage sans perdre tes fils ni tes connexions, et le mode sans échec écarte une extension qui fait planter.",
        "Aussi depuis la barre : tape « > réparer » ou « > rapport »."
      ],
      "actions": [
        { "libelle": "Écrire le rapport", "commande": "rapport" },
        { "libelle": "Ouvrir les réglages", "commande": "reglages" }
      ],
      "mots": ["dépannage", "réparer", "réparation", "bug", "problème", "panne", "marche pas", "fonctionne pas", "bloqué", "figé", "rapport", "réinstaller", "désinstaller", "cache", "lent", "accélération matérielle", "carte graphique", "gpu", "écran noir", "sans échec", "plante", "plantage", "crash", "démarre pas", "extension"],
      "voir": ["sauvegarde", "extensions"]
    },
    {
      "id": "raccourcis",
      "titre": "Tous les raccourcis",
      "resume": "Ctrl+/ les affiche tous, par-dessus la page.",
      "chapeau": "Ctrl+/ les affiche par-dessus la page, à tout moment.",
      "etapes": [],
      "conseils": [],
      "actions": [
        { "libelle": "Afficher le calque des raccourcis", "commande": "raccourcis" }
      ],
      "mots": ["raccourci", "raccourcis", "clavier", "touche", "touches", "ctrl"],
      "voir": ["premiers-pas", "couture"]
    }
  ],

  "raccourcis": [
    { "groupe": "Onglets", "touche": "Ctrl+T", "effet": "Nouvel onglet", "action": "nouvelOnglet" },
    { "groupe": "Onglets", "touche": "Ctrl+W", "effet": "Fermer l'onglet", "action": "fermerOnglet" },
    { "groupe": "Onglets", "touche": "Ctrl+Maj+T", "effet": "Rouvrir le dernier fermé", "action": "reouverture" },
    { "groupe": "Onglets", "touche": "Ctrl+Tab", "effet": "Onglet suivant (Maj : précédent)", "action": "ongletSuivant" },
    { "groupe": "Onglets", "touche": "Ctrl+1…9", "effet": "Onglet n° 1 à 9", "action": "onglet:" },
    { "groupe": "Onglets", "touche": "Ctrl+Maj+N", "effet": "Navigation privée", "action": "prive" },
    { "groupe": "Onglets", "touche": "Ctrl+Maj+F", "effet": "Filtrer les onglets du rail", "action": "filtrerRail" },
    { "groupe": "Onglets", "touche": "Maj+clic", "effet": "Afficher l'onglet à côté" },
    { "groupe": "Onglets", "touche": "Clic droit", "effet": "Menu de l'onglet" },

    { "groupe": "Pages", "touche": "Ctrl+R / F5", "effet": "Recharger", "action": "recharger" },
    { "groupe": "Pages", "touche": "Ctrl+F5 / Ctrl+Maj+R", "effet": "Recharger sans le cache (images comprises)", "action": "rechargerSansCache" },
    { "groupe": "Pages", "touche": "Échap", "effet": "Arrêter le chargement", "action": "arret" },
    { "groupe": "Pages", "touche": "Ctrl+F", "effet": "Chercher dans la page", "action": "chercherPage" },
    { "groupe": "Pages", "touche": "Ctrl+D", "effet": "Ajouter aux favoris, ou modifier le favori de la page", "action": "favori" },
    { "groupe": "Pages", "touche": "Ctrl+Maj+O", "effet": "Le volet de tous les favoris", "action": "favorisVolet" },
    { "groupe": "Pages", "touche": "Ctrl+P", "effet": "Imprimer ou enregistrer en PDF", "action": "imprimer" },
    { "groupe": "Pages", "touche": "Ctrl+ + / -", "effet": "Zoom avant / arrière", "action": "zoomPlus" },
    { "groupe": "Pages", "touche": "Ctrl+0", "effet": "Zoom à 100 %", "action": "zoomZero" },
    { "groupe": "Pages", "touche": "Alt+clic (lien)", "effet": "Coup d'œil sur le lien" },
    { "groupe": "Pages", "touche": "Ctrl+clic / clic du milieu (lien)", "effet": "Ouvrir le lien dans un onglet à côté" },
    { "groupe": "Pages", "touche": "Alt+P", "effet": "Vidéo seule, par-dessus tout" },
    { "groupe": "Pages", "touche": "Alt+Maj+P", "effet": "Vidéo dans une fenêtre à part" },

    { "groupe": "Barre", "touche": "Ctrl+K / Ctrl+L", "effet": "La Couture", "action": "couture" },
    { "groupe": "Barre", "touche": "Entrée", "effet": "Aller ou chercher" },
    { "groupe": "Barre", "touche": "Alt+Entrée", "effet": "Ouvrir dans un nouvel onglet du fil" },
    { "groupe": "Barre", "touche": "Maj+Entrée", "effet": "Ouvrir à côté de la page" },

    { "groupe": "Trame", "touche": "Ctrl+Espace", "effet": "La trame (vue d'ensemble)", "action": "trame" },
    { "groupe": "Trame", "touche": "Ctrl+B", "effet": "Replier le rail", "action": "rail" },
    { "groupe": "Trame", "touche": "Ctrl+,", "effet": "Réglages", "action": "reglages" },
    { "groupe": "Trame", "touche": "Ctrl+H", "effet": "Historique", "action": "historique" },
    { "groupe": "Trame", "touche": "Ctrl+J", "effet": "Téléchargements", "action": "telechargements" },
    { "groupe": "Trame", "touche": "F1", "effet": "Notice", "action": "aide" },
    { "groupe": "Trame", "touche": "Ctrl+/", "effet": "Ce calque des raccourcis", "action": "raccourcisCalque" },
    { "groupe": "Trame", "touche": "F12", "effet": "Inspecter la page (version de développement)", "action": "devtools" }
  ],

  "astuces": [
    {
      "id": "cote",
      "texte": "Tu passes souvent entre ces deux onglets. Maj + clic sur l'un d'eux les affiche côte à côte, dans la même fenêtre.",
      "faire": { "libelle": "Les mettre côte à côte", "commande": "cote" },
      "chapitre": "cote-a-cote"
    },
    {
      "id": "video",
      "texte": "La vidéo de l'onglet que tu viens de quitter continue en fond. Pour la garder sous les yeux pendant que tu navigues : passe la souris sur la vidéo, bouton « Fenêtre à part » (Alt+Maj+P).",
      "faire": { "libelle": "Voir comment", "chapitre": "video" },
      "chapitre": "video"
    },
    {
      "id": "rouvrir",
      "texte": "Tu viens de rouvrir une page fermée il y a un instant. Ctrl+Maj+T le fait d'un coup : il rouvre le dernier onglet fermé, à sa place.",
      "faire": { "libelle": "Voir les raccourcis", "commande": "raccourcis" },
      "chapitre": "onglets-fils"
    }
  ]
};
