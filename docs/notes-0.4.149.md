**Un onglet épinglé garde son site**

Un onglet épinglé pouvait changer de site tout seul : un lien suivi à l'intérieur l'emmenait ailleurs, la
tuile prenait le nom et l'icône du nouveau site, et au redémarrage elle rouvrait cet autre site. Un
épinglé redevient ce que tu as épinglé.

- **Un lien qui mène ailleurs ouvre un onglet normal.** Suivre un lien vers un autre site depuis un
  onglet épinglé ouvre ce lien dans un onglet à part ; l'épinglé ne bouge pas. Un petit message le dit la
  première fois, parce que la page ne change pas et que ça surprend.
- **La barre d'adresse navigue toujours dans l'onglet.** Taper une adresse dans un épinglé l'ouvre là,
  comme avant : tu l'as demandée pour cet onglet. La différence est faite entre ce qu'un **clic** décide
  et ce que **tu** demandes.
- **Le panneau d'une extension a une taille dès l'ouverture.** Il naissait à un pixel de large et
  attendait que l'extension se mesure toute seule — celles qui n'y arrivent pas restaient sur une lame de
  120 × 80, invisibles. Il part maintenant de 400 × 600 (la taille d'une fenêtre d'action), et une mesure
  aberrante ne le rétrécit plus.
- **En coulisses** : un banc d'essai de plus sur le vrai binaire (épinglé, lien, barre d'adresse), et
  335 tests unitaires + 147 cas d'interface au vert avant signature.
