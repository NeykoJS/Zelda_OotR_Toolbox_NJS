# OoT Remake Toolbox

Randomizer, carte interactive et Archipelago pour le remake de *The Legend of Zelda: Ocarina of Time*, joué sur PC avec [Longshot](https://longshot.magicbean.dev/).

![Page d'accueil de la Toolbox](apercu.png)

- **Randomizer solo** : quatre préréglages, de 178 à 1027 checks.
- **Archipelago** : création des fichiers pour l'hôte, connexion au serveur, envoi et réception des objets pendant la partie.
- **Tracker** : la carte suit Link et montre ce qui est accessible, bloqué ou déjà fait.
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

## Archipelago

Dans **Nouvelle seed**, choisissez **Archipelago**, puis **Créer les fichiers** et envoyez-les à l'hôte. Quand il a généré la partie, ajoutez le patch `.aprmk` (ou son zip) dans la page **Archipelago**, puis connectez-vous.

## État du projet

Essayé en jeu : une seed solo, et l'envoi de checks vers Archipelago. Pas encore confirmé en jeu : la réception d'un objet venant d'un autre joueur, les notifications, les options de confort et les textures dorées de la version 1.1.0. Signalez un problème dans les [Issues](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/issues), sans y joindre de fichier du jeu.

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
