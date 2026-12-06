# Extensions livrées

Quatre extensions livrées, qui couvrent des mécanismes différents :

| Dossier | Ce qu'il montre |
|---|---|
| `nuit-douce/` | **CSS surtout** : une feuille injectée, et un script qui la retire sur une page déjà sombre. Livrée **éteinte**. |
| `temps-lecture/` | **JS + stockage** : lit le DOM, estime une durée, retient le choix de l'utilisateur. |
| `compteur-visites/` | **stockage persistant par site** : un compteur qui survit aux redémarrages. |
| `saute-pub/` | **un seul site** (YouTube), observation du lecteur, livrée **éteinte**. |

Elles sont copiées dans `%LOCALAPPDATA%\Trame\extensions\` au premier lancement, puis chargées depuis
là. Modifier un exemple dans ce dépôt ne change donc rien tant que la copie du profil existe :
éditez la copie du profil, ou supprimez-la pour qu'elle soit recopiée.

## Écrire la sienne

```
mon-extension/
  manifest.json
  contenu.js
  style.css
```

Le plus simple : Réglages → Extensions → Trame → **« Créer une extension »** (modèle qui marche,
dossier ouvert), puis « Recharger les extensions » après chaque modification. Guide pas à pas :
Notice (F1) → « Créer ton extension ». À la main : déposez le dossier dans
`%LOCALAPPDATA%\Trame\extensions\` puis « Recharger les extensions ». Banc d'essai :
`node outils/eprouver-extensions-maison.mjs`. La spécification complète est dans
[`../docs/FORMAT-EXTENSION.md`](../docs/FORMAT-EXTENSION.md).

## Avertissement

Il n'y a pas encore de modèle de permissions : une extension active peut lire toutes les pages
qu'elle cible et écrire dans son propre stockage. N'installez que du code que vous avez lu.
