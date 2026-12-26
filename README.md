# OoT Remake Toolbox

Randomizer, carte interactive et Archipelago pour le remake de *The Legend of Zelda: Ocarina of Time*, joué sur PC avec [Longshot](https://longshot.magicbean.dev/).

![Page d'accueil de la Toolbox](docs/captures/accueil.webp)

- **Randomizer solo** : quatre préréglages, de 168 à 1017 checks.
- **Archipelago** : création des fichiers pour l'hôte, connexion au serveur, envoi et réception des objets pendant la partie.
- **Tracker** : la carte suit Link et montre ce qui est accessible, bloqué ou déjà fait. **Tout Hyrule** montre toutes les zones ensemble.
- **Minimap du jeu** : les checks restants se dessinent directement dessus (F9 pour les masquer).
- **Notifications en jeu** : les objets trouvés, envoyés et reçus s'affichent par-dessus le jeu.
- **Parties** : chaque partie garde sa seed et ses sauvegardes.
- **Confort de jeu** : Turbo A, « Passer avec X » et ocarina automatique, à allumer dans la page **Mods**.

L'interface est en français. Windows 10 ou 11, 64 bits.

**Sommaire** : [Installation](#installation) · [Les menus](#les-menus) · [Pendant le jeu](#pendant-le-jeu) · [Mise à jour](#mise-à-jour) · [État du projet](#état-du-projet) · [Compiler](#compiler) · [Licence](#licence)

**Les menus** : [Accueil](#accueil) · [Configuration](#configuration) · [Parties](#parties) · [Mods](#mods) · [Tracker](#tracker) · [Nouvelle seed](#nouvelle-seed) · [Archipelago](#archipelago) · [Aide](#aide)

## Installation

Il faut votre propre copie du jeu : un seul fichier `.nup` qui contient le jeu **et** sa mise à jour v131072. Ce projet ne fournit ni le jeu, ni clé, ni lien pour l'obtenir.

1. Téléchargez **Zelda-portable.zip** dans les [Releases](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases) et décompressez-le où vous voulez, hors de « Program Files ».
2. Mettez votre fichier `.nup` dans le dossier `GAME`.
3. Ouvrez **OoT Remake Toolbox.exe** et cliquez sur **Préparer Longshot**.
4. Dans Longshot, créez un profil, choisissez le fichier du dossier `GAME`, puis lancez la construction de la version **4.2.0**. Comptez une dizaine de minutes, une seule fois.
5. Revenez dans la Toolbox : elle a trouvé Longshot toute seule. Cliquez sur **Lancer le jeu**, ou créez une seed dans **Nouvelle seed**.

```
Zelda portable\
  OoT Remake Toolbox.exe
  GAME\                 votre fichier .nup
  Longshot\             le lanceur Longshot, déjà réglé en mode portable
```

Windows peut afficher un avertissement au premier lancement, car ni la Toolbox ni Longshot ne sont signés. L'empreinte SHA-256 du téléchargement est donnée avec chaque version.

Le dossier peut être déplacé en entier. Ne le partagez pas après l'avoir utilisé : il contient alors des fichiers tirés de votre jeu.

## Les menus

La barre du haut mène aux huit pages. À droite, un voyant indique si le jeu est prêt.

Les captures viennent de parties d'exemple. Elles ont été faites sans le fichier du jeu : chez vous, la carte du tracker utilise les images de votre propre jeu, et les objets s'affichent avec leurs icônes au lieu de lettres.

### Accueil

La page de la capture en haut de ce document, pour reprendre où vous en étiez.

- La partie active, sa progression et la dernière session.
- **Lancer le jeu** démarre Longshot avec cette partie, **Ouvrir le tracker** affiche la carte.
- Le prochain check conseillé : un endroit accessible tout de suite.
- Vos autres parties, et **+ Nouvelle partie**.
- Un message quand une nouvelle version de la Toolbox existe.

### Configuration

![Configuration : le dossier de Longshot, les vérifications et les préférences](docs/captures/configuration.webp)

À gauche, le dossier de Longshot et l'état de l'installation : version de Longshot, fichier `.nup`, sauvegardes, client Archipelago et mises à jour. **Parcourir** permet de choisir un autre dossier.

Les préférences :

| Préférence | Effet |
| --- | --- |
| Notifications en jeu | Affiche les objets trouvés, envoyés et reçus par-dessus le jeu |
| Fermer la Toolbox au lancement | Elle se rouvre quand vous quittez le jeu |
| Son quand un check se débloque | Un son signale un nouvel endroit accessible |
| Checks sur la minimap | Dessine les checks restants sur la minimap du jeu (F9 pour les masquer) |
| Carte toujours au premier plan | Garde la carte détachée au-dessus du jeu |
| Copie de sécurité des sauvegardes | Une copie avant chaque lancement, les 5 dernières sont gardées |
| Mises à jour au démarrage | Cherche une nouvelle version à l'ouverture |
| Versions de test | Propose aussi les versions pas encore finales |

### Parties

![Parties : les colonnes Standard, Randomizer et Archipelago](docs/captures/parties.webp)

Chaque partie garde sa seed et ses sauvegardes. Elles sont rangées en trois colonnes : **Standard** (le jeu tel quel), **Randomizer** (seeds solo) et **Archipelago** (parties à plusieurs).

- **Choisir** rend une partie active : c'est elle que Longshot lancera.
- Le menu **⋯** permet de renommer la partie, d'ouvrir son dossier, de la vérifier, de copier ses sauvegardes ou de la supprimer.
- **+ Nouvelle partie** crée une partie standard, une seed ou une partie Archipelago, ou importe une seed existante.
- **Corbeille** garde les parties supprimées : vous pouvez les restaurer ou les effacer pour de bon.
- En bas, le résumé de la sauvegarde active : cœurs, Skulltulas, rubis, objets, pierres, médaillons et chants.

### Mods

![Mods : les mods installés et les options de confort](docs/captures/mods.webp)

La liste des mods de Longshot et leur état. Il n'y a rien à activer à la main : la Toolbox met en place ceux de la partie choisie et range les autres.

**Confort de jeu** sert à toutes les parties : ces options restent actives à côté du mod de la seed. Elles sont éteintes au départ, et Longshot demande votre accord une seule fois par mod, au lancement du jeu.

- **Turbo A** : garder A enfoncé fait défiler les dialogues. Les scènes doublées gardent le rythme de la voix.
- **Passer avec X** : garder X enfoncé un peu plus d'une seconde passe une scène. Certaines demandent un deuxième appui.
- **Ocarina automatique** : ocarina en main, gardez ZL (L2 ou LT) pour ouvrir la liste des chants. Gauche et droite de la croix directionnelle choisissent un chant déjà appris, bas le joue. B arrête. Vos touches réassignées dans Longshot sont suivies, mais « Commandes de l'ocarina » doit rester sur « Switch 2 » et les lignes « Note d'ocarina » doivent rester vides.

**Sans randomizer** concerne les parties standard : intro passable (une scène du début, pas la tapisserie) et coffres sans cinématique. Ce mod, OoT_QoL, est mis de côté avec une seed et remis avec une partie standard. Fermez le jeu avant de cliquer sur **Mettre à jour les réglages**. Pour une seed, ces choix se font dans **Nouvelle seed**.

### Tracker

![Tracker : la carte du Village Cocorico et la liste des checks](docs/captures/tracker.webp)

La carte montre les checks de la zone, et la liste explique ce qui manque pour chacun. Le tracker ne montre jamais ce qu'un endroit contient.

| Sur la carte | Signification |
| --- | --- |
| Point vert | Accessible maintenant |
| Point gris | Bloqué, il manque quelque chose |
| Anneau | Déjà fait |
| Lune | Seulement la nuit |

- **Suivre Link** change de zone et d'étage avec lui, **Tout Hyrule** montre toutes les zones ensemble.
- Les onglets **Checks**, **Inventaire** et **Clés** séparent les endroits, vos objets et les clés de donjon.
- La recherche et les filtres **Tous**, **Accessibles**, **Bloqués** et **Faits** réduisent la liste.
- Cliquez sur le nom d'un check pour en faire votre objectif : la Toolbox indique ce qu'il vous faut.
- **Ce qui te bloque** indique combien de checks chaque objet manquant débloquerait.
- Les checks se cochent tout seuls pendant la partie. Vous pouvez aussi en cocher un à la main, après confirmation. Dans une partie Archipelago, il est envoyé aussitôt aux autres joueurs, sans retour possible.
- **Détacher la carte** l'ouvre dans sa propre fenêtre.
- **Spoiler…** ouvre le fichier qui donne la solution de la seed, seulement après confirmation.

### Nouvelle seed

![Nouvelle seed en solo : les préréglages et les réglages](docs/captures/nouvelle-seed-solo.webp)

Choisissez **Randomizer solo** ou **Archipelago**, partez d'un préréglage, puis changez ce que vous voulez.

| Préréglage | Checks | Solo | Archipelago |
| --- | --- | --- | --- |
| Par défaut | 168 | Conseillé | |
| 100 % | 369 | Oui | |
| 100 %+ | 429 | Oui | |
| Archipelago | 369 | | Conseillé |
| Archipelago+ | 429 | | Oui |
| Tout mélangé | 1017 | Oui | Oui |

Les réglages sont rangés par catégorie : **Logique**, **Monde**, **Objectif**, **Objets**, **Donjons**, **Âmes** et **Confort**. Un clic passe à la valeur suivante, un clic droit revient à la précédente.

**Copier le code** et **Coller un code** partagent vos réglages avec un ami, **Importer un YAML** reprend un fichier Archipelago, et **Seed au hasard** tire une autre seed avec les mêmes réglages.

![Nouvelle seed en mode Archipelago](docs/captures/nouvelle-seed-archipelago.webp)

En mode Archipelago, une catégorie de plus règle votre nom de joueur et les options communes à tous les jeux. **Créer les fichiers** prépare ce qu'il faut envoyer à l'hôte.

![Animation affichée pendant la création d'une seed](docs/captures/creation-seed.webp)

En solo, **Créer la seed** lance la fabrication. L'animation suit l'avancement, et **Masquer** la cache sans rien arrêter.

### Archipelago

![Archipelago : la connexion, les joueurs et les échanges](docs/captures/archipelago.webp)

Pour jouer à plusieurs, chacun dans son monde, avec des objets mélangés entre tous.

1. Dans **Nouvelle seed**, choisissez **Archipelago**, puis **Créer les fichiers**, et envoyez-les à l'hôte.
2. Quand l'hôte a généré la partie et l'a mise en ligne, téléchargez votre patch `.aprmk` sur la page de la partie (**Download Patch File**).
3. Glissez-le dans la page **Archipelago** : l'adresse du serveur et le pseudo se remplissent.
4. Connectez-vous, lancez le jeu et chargez la sauvegarde de cette partie. Les objets reçus n'arrivent qu'une fois la sauvegarde chargée.

Pour une nouvelle partie, l'hôte et tous les joueurs du remake doivent avoir la Toolbox 1.3.0 ou une version plus récente. Une partie déjà commencée continue sans rien refaire.

- **Joueurs** montre la progression et la présence de chacun.
- **Anti-blocage automatique** renvoie les objets qui ne sont pas arrivés et vérifie que votre jeu correspond à la partie du serveur.
- **Échanges** liste les objets envoyés et reçus, avec un champ pour le chat et les commandes.
- **Indices** demande où se trouve un objet, contre des points gagnés en faisant des checks.

![Onglet Indices de la page Archipelago](docs/captures/archipelago-indices.webp)

### Aide

![Aide : les guides et les questions fréquentes](docs/captures/aide.webp)

Trois guides courts (**Ta première seed**, **Jouer avec des amis**, **Lire la carte**) et les réponses aux questions fréquentes.

## Pendant le jeu

![Notifications : objet envoyé, reçu et trouvé](docs/captures/notifications.webp)

Les notifications s'affichent par-dessus le jeu quand un objet est trouvé, envoyé ou reçu, avec l'endroit et le nombre de checks débloqués.

Les checks restants se dessinent aussi sur la minimap du jeu. **F9** les masque ou les réaffiche.

## Mise à jour

La Toolbox demande à GitHub, au démarrage, s'il existe une nouvelle version, et l'affiche sur la page d'accueil. Vous pouvez aussi cliquer sur **Mises à jour** dans **Configuration**. Pas besoin de refaire le dossier portable :

1. Téléchargez **OoT.Remake.Toolbox.exe** seul dans les [Releases](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases).
2. Fermez la Toolbox et supprimez l'ancien exe.
3. Mettez le nouveau à la même place. Vous pouvez lui redonner le nom « OoT Remake Toolbox.exe ».

Longshot, le jeu, les parties, les sauvegardes et les réglages ne changent pas. Gardez les dossiers `data`, `Parties`, `GAME` et `Longshot` à côté de l'exe. Une seed déjà créée reste telle quelle.

La vérification n'envoie rien sur vous, votre PC ou votre partie : GitHub voit seulement une connexion, comme pour une page web. Elle se désactive dans **Configuration** (« Mises à jour au démarrage »), et la Toolbox marche sans internet.

## État du projet

Essayé en jeu, surtout au clavier : une seed solo, l'envoi de checks vers Archipelago et la réception d'objets, les réglages proposés dans **Nouvelle seed** (sur des seeds d'essai, un essai par famille de réglages), les étages de onze donjons, la minimap dans six donjons (Jabu-Jabu, Caverne Dodongo, temples de la Forêt, du Feu, de l'Eau et de l'Esprit) et plusieurs zones extérieures, Turbo A, « Passer avec X », l'ocarina automatique (aussi avec une vraie manette PS4), les coffres sans cinématique, une texture dorée et le badge RANDOMIZER ou ARCHIPELAGO dans le menu. Pas encore confirmé en jeu : les icônes Xbox, Turbo A et « Passer avec X » sur une vraie manette, la minimap des autres lieux, et une leçon de chant jusqu'au bout avec l'ocarina automatique ou Turbo A. Les checks de la minimap demandent à la Toolbox de lire l'image du jeu à l'écran. Pour une zone qu'elle ne reconnaît pas, elle garde une petite image du coin du jeu dans `data\app\minimap`, sur votre PC seulement. Signalez un problème dans les [Issues](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/issues), sans y joindre de fichier du jeu.

Seule la version 4.2.0 de Longshot a été essayée.

## Compiler

```
cargo test
cargo build --release
```

Sous Windows, `build.ps1` utilise llvm-mingw. Depuis Linux : `cargo build --release --target x86_64-pc-windows-gnu`, avec mingw-w64.

## Licence

[MIT](LICENSE), sauf les éléments listés dans [CREDITS.md](CREDITS.md). Ce projet repose sur [OotrR](https://github.com/Mozencaz/OotrR) de Mozencaz. Le code a été écrit avec l'aide d'une IA (Claude).

Projet de fans, sans lien avec Nintendo.
