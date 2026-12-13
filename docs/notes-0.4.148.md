**Un menu ferme le panneau de l'extension, au lieu de se poser dessus**

Le panneau d'une extension (Bitwarden, par exemple) et le menu d'un onglet occupent le même coin de la
fenêtre. Quand les deux étaient ouverts en même temps, le panneau restait là, **sous** le menu : deux
panneaux de largeurs différentes, l'un sur l'autre, et un effet de décalage à l'œil.

- **Un menu referme le panneau.** Que le menu vienne d'un clic droit dans le rail, d'un accès rapide ou
  du bouton `⋯`, le panneau de l'extension se ferme d'abord — comme dans Chrome, où cliquer ailleurs
  referme la popup. Le panneau se rouvre d'un clic sur le puzzle.
- **Rien d'autre ne bouge** : le panneau garde sa place et sa taille, et il s'adapte déjà à la hauteur
  de la fenêtre (mesuré : 330 × 476 dans une fenêtre courte, sans rien perdre).
- **En coulisses** : deux cas d'essai de plus — l'un dans les tests de l'interface (le bouton `⋯`
  demande bien la fermeture), l'autre sur le vrai binaire avec Bitwarden (le journal montre le panneau
  fermé puis rouvert).
