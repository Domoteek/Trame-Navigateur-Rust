**Une fenêtre qu'une extension ouvre depuis la page peut être autorisée**

Le message « Fenêtre surgissante bloquée » n'offrait qu'un geste : ouvrir une fois. Il en offre deux,
et le second retient le domaine.

- **« Toujours autoriser » sur le message.** Quand une fenêtre est bloquée parce qu'elle vise un autre
  site que celui de l'onglet, le message propose « Ouvrir à côté » **et** « Toujours autoriser ». Le
  domaine retenu ouvre ensuite ses fenêtres normalement, et le message ne revient plus pour lui.
- **C'est le seul moyen honnête pour certaines extensions.** Une extension qui ouvre sa fenêtre
  *depuis la page* (Joko le fait) est indistinguable d'une publicité popunder : le moteur ne dit pas à
  Trame d'où vient la demande. Autoriser au cas par cas laisse le bloqueur de pubs faire son travail
  partout ailleurs.
- **On peut revenir en arrière.** Réglages → Confidentialité → « Fenêtres autorisées » liste les
  domaines retenus ; cliquer sur l'un d'eux les bloque de nouveau — c'est la même liste que « Sites
  jamais gardés », et la même façon de la corriger.
- **Le message reste un message.** Rien ne s'ouvre sans un clic : ni sans le message, ni après un
  redémarrage, tant que vous n'avez pas cliqué « Toujours autoriser ».
- **En coulisses** : un banc d'essai de plus sur le vrai binaire (blocage, deux gestes, mémorisation,
  fenêtre accordée, puis retrait et blocage de nouveau), et 148 cas d'interface au vert.
