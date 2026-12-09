# Post LinkedIn — Trame

Pièce jointe : `cartes/Trame-carrousel.pdf` (LinkedIn → « Ajouter un document », titre : « Trame, un navigateur fait à la main »).
Sinon : les 7 images de `cartes/` dans l'ordre (01 à 07).

---

## Version 1 — le récit (recommandée)

J'ai écrit mon propre navigateur web. 🧵

Ça a commencé par une frustration simple : quarante onglets ouverts, impossible de retrouver celui du voyage au milieu de ceux du travail, et un PC qui rame.

Alors j'ai construit Trame, pour Windows :

🧶 Des fils plutôt qu'une rangée d'onglets. Un fil par sujet ; les onglets qu'on ne regarde pas s'endorment et ne coûtent plus de mémoire.
↔️ Deux pages côte à côte dans la même fenêtre, pour comparer ou recopier.
🫥 Ce qui gêne dans une page disparaît en un clic, avec une règle qu'on retrouve et qu'on peut annuler.
💾 Une sauvegarde qui garde aussi les extensions et leurs réglages, chiffrés par un mot de passe.
🛟 Et quand une extension fait planter le navigateur, un mode sans échec la met de côté, sans rien perdre.

Sous le capot : Rust et le moteur WebView2 de Windows. Les extensions Chrome fonctionnent (mon gestionnaire de mots de passe compris), il y a un VPN intégré, et les mises à jour sont signées.

Il tourne tous les jours à la maison, sur plusieurs PC. C'est ce qui le fait avancer : chaque « ça, ça m'agace » devient une version.

Le carrousel ci-dessous en montre l'essentiel. Le code et les versions sont sur GitHub :
👉 github.com/Domoteek/Trame-Navigateur-Rust

Et vous, quel est le défaut de votre navigateur que vous corrigeriez en premier ?

#Rust #DéveloppementLogiciel #Windows #OpenSource #Navigateur #SideProject

---

## Version 2 — courte

J'ai écrit mon propre navigateur : Trame. 🧶

• Les onglets rangés en fils, un par sujet ; ceux qu'on ne regarde pas s'endorment.
• Deux pages côte à côte.
• Masquer ce qui gêne dans une page, en un clic.
• Une sauvegarde qui garde aussi les extensions et leurs réglages (chiffrés).
• Un mode sans échec quand une extension fait planter.

Rust + WebView2, extensions Chrome, VPN intégré, Windows.
👉 github.com/Domoteek/Trame-Navigateur-Rust

#Rust #Windows #SideProject #Navigateur
