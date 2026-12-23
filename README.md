# OoT Remake Toolbox

Randomizer, carte interactive et Archipelago pour le remake de *The Legend of Zelda: Ocarina of Time*, joué sur PC avec [Longshot](https://longshot.magicbean.dev/).

![Page d'accueil de la Toolbox](apercu.png)

- **Randomizer solo** : quatre préréglages, de 178 à 1027 checks.
- **Archipelago** : création des fichiers pour l'hôte, connexion au serveur, envoi et réception des objets pendant la partie.
- **Tracker** : la carte suit Link et montre ce qui est accessible, bloqué ou déjà fait. **Tout Hyrule** montre toutes les zones ensemble.
- **Minimap du jeu** : les checks restants se dessinent directement dessus (F9 pour les masquer).
- **Notifications en jeu** : les objets trouvés, envoyés et reçus s'affichent par-dessus le jeu.
- **Parties** : chaque partie garde sa seed et ses sauvegardes.

L'interface est en français. Windows 10 ou 11, 64 bits.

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

## Mise à jour

La Toolbox demande à GitHub, au démarrage, s'il existe une nouvelle version, et l'affiche sur la page d'accueil. Vous pouvez aussi cliquer sur **Mises à jour** dans **Configuration**. Pas besoin de refaire le dossier portable :

1. Téléchargez **OoT.Remake.Toolbox.exe** seul dans les [Releases](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases).
2. Fermez la Toolbox et supprimez l'ancien exe.
3. Mettez le nouveau à la même place. Vous pouvez lui redonner le nom « OoT Remake Toolbox.exe ».

Longshot, le jeu, les parties, les sauvegardes et les réglages ne changent pas. Gardez les dossiers `data`, `Parties`, `GAME` et `Longshot` à côté de l'exe. Une seed déjà créée reste telle quelle.

La vérification n'envoie rien sur vous, votre PC ou votre partie : GitHub voit seulement une connexion, comme pour une page web. Elle se désactive dans **Configuration** (« Mises à jour au démarrage »), et la Toolbox marche sans internet.

## Archipelago

Dans **Nouvelle seed**, choisissez **Archipelago**, puis **Créer les fichiers** et envoyez-les à l'hôte. Quand il a généré la partie et l'a mise en ligne, chaque joueur télécharge son patch `.aprmk` sur la page de la partie (**Download Patch File**) et le glisse dans la page **Archipelago** : l'adresse du serveur et le pseudo sont déjà remplis, il reste à se connecter. Toute la partie doit être faite avec la Toolbox 1.2.0 ou plus récente.

## État du projet

Essayé en jeu : une seed solo, l'envoi de checks vers Archipelago, la réception d'un objet venant d'un autre joueur et les checks sur la minimap de la forêt Kokiri. Pas encore confirmé en jeu : la minimap des autres zones et des donjons, les options de confort, les textures dorées et les réglages marqués « non testé en jeu ». Les checks de la minimap demandent à la Toolbox de lire l'image du jeu à l'écran. Pour une zone qu'elle ne reconnaît pas, elle garde une petite image du coin du jeu dans `data\app\minimap`, sur votre PC seulement. Signalez un problème dans les [Issues](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/issues), sans y joindre de fichier du jeu.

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
