<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>Un lanceur rapide et stable pour les portages PC de GTA, écrit en Rust.</strong><br>
  Trouvez le portage adapté à votre PC, installez-le en un clic et jouez. Pour Windows, macOS, Linux et le Steam Deck. Puis rejoignez des serveurs multijoueur depuis la même fenêtre.
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#écrit-en-rust"><img alt="Écrit en Rust" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Lanceurs en ligne" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Étoiles" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#installation">Installation</a> &middot;
  <a href="#jouer-en-ligne">En ligne</a> &middot;
  <a href="#écrit-en-rust">Rust</a> &middot;
  <a href="#fonctions">Fonctions</a> &middot;
  <a href="#portages-intégrés">Portages</a> &middot;
  <a href="#le-vice-board">Vice Board</a> &middot;
  <a href="#sécurité-et-confidentialité">Confidentialité</a> &middot;
  <a href="#dépannage">Aide</a>
</p>

<p align="center"><a href="README.md">English</a> &middot; <a href="README.de.md">Deutsch</a> &middot; <a href="README.es.md">Español</a> &middot; <strong>Français</strong> &middot; <a href="README.pt.md">Português</a> &middot; <a href="README.ru.md">Русский</a> &middot; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="screenshots/play.png" alt="L’onglet Jouer, avec un portage recommandé, vos portages installés et le Vice Board" width="900"></p>

> [!IMPORTANT]
> ViceLauncher ne contient aucun fichier du jeu. Chaque portage utilise la copie que vous possédez déjà, reliée à son dossier au lieu d’être copiée.

> [!NOTE]
> Le lanceur se met en français sur la première page de la configuration ou dans Paramètres, Apparence, à partir de la version 3.0.7. En cas de différence, la [version anglaise](README.md) fait foi.

## Jouer en ligne

**Le multijoueur est intégré.** L’onglet **En ligne** réunit tous les serveurs FasterMP, VI:MP, AmericasM et LeonidaMP dans une liste, avec le nombre de joueurs en direct de [PortWatch](https://portwatch-vi.xyz/servers/). Choisissez-en un et appuyez sur **Rejoindre**.

- **Tout s’installe seul.** Le lanceur télécharge le mod multijoueur depuis le site de son auteur, le place dans votre portage, règle votre nom de joueur et vous amène sur le serveur (Windows).
- **Vous choisissez le portage** de chaque mod. Seuls ceux où le mod fonctionne sont proposés.
- **Trouvez votre serveur.** Cherchez, filtrez par mod, type et langue, et gardez vos favoris en haut.
- **Votre partie solo reste intacte.** FasterMP, VI:MP et LeonidaMP sont retirés du portage après le jeu en ligne.

Les mods multijoueur sont faits par d’autres. Sous Linux et macOS, vous pouvez parcourir la liste et copier le nom ou l’adresse d’un serveur.

## Écrit en Rust

ViceLauncher 3 a été réécrit de zéro en [Rust](https://www.rust-lang.org), pour la vitesse et la stabilité.

- **Rapide.** C’est un programme natif, dessiné par votre carte graphique. Il ne contient pas de navigateur, et rien d’autre n’est à installer avant.
- **Stable.** Rust écarte de nombreuses erreurs de mémoire avant même la compilation. Téléchargements, installations et vérifications se font en arrière-plan : la fenêtre répond toujours.
- **Le même partout.** Windows, macOS, Linux et le Steam Deck partagent un seul programme et un seul code, avec les mêmes écrans. Les tests tournent sur les trois systèmes.

## En bref

| | |
| --- | --- |
| **Multijoueur intégré** | Les serveurs FasterMP, VI:MP, AmericasM et LeonidaMP dans une liste. Rejoindre installe le mod et vous y amène (Windows). |
| **Écrit en Rust** | Un seul programme natif et rapide pour Windows, macOS, Linux et le Steam Deck. |
| **Portages notés pour votre PC** | Voyez si chacun convient à votre carte graphique, processeur et mémoire. |
| **Préréglages graphiques** | Un curseur d’Ultra FPS à Ultra qualité, pour tout portage avec des options d’image. |
| **Des pages à votre façon** | Organisez Jouer et la page de chaque portage avec de vrais panneaux à déplacer et redimensionner. |
| **Les meilleurs réglages, trouvés pour vous** | De courts vols d’essai dans la ville choisissent le préréglage graphique de votre PC. |
| **Manettes** | PlayStation 4 et 5, Xbox, Switch, Steam, 8BitDo et la plupart des autres, avec réassignation, inclinaison et contrôle de la souris. |
| **Mods** | Tous les mods de PortWatch, sans les autres lanceurs, avec l’avis des testeurs pour votre portage. |
| **Sauvegardes** | Copies avant chaque lancement, une sauvegarde pour tous les portages et progression de l’histoire. |
| **Rapports de session** | Images par seconde, valeurs basses, mémoire et graphique de chaque partie. |
| **Analyse antivirus** | Portages et mods sont analysés avant installation : par Microsoft Defender sous Windows, ou ClamAV sous Linux si vous l’avez. |

## Fonctions

### Portages

<img src="screenshots/port.png" alt="L’onglet Portages avec la page d’un portage ouverte" width="100%">

- **Une liste qui suit les projets.** Elle montre les dix premiers de [PortWatch](https://portwatch-vi.xyz) et quelques [autres](#portages-intégrés). Ceux que vous avez installés y restent toujours, et une carte dans le coin signale les nouveaux.
- **Notés pour votre PC.** Un contour doré marque le portage le plus avancé parmi ceux qui y tournent.
- **Ce qu’obtiennent les autres.** La page d’un portage montre les images par seconde habituelles des joueurs ayant votre carte graphique, dès qu’il y a assez de données, et tous ses avis.
- **Un clic pour installer.** Le jeu est relié au dossier du portage, qui ne prend donc que la place de ses propres fichiers. larp-more-better fait exception : il prépare sa propre copie, environ 65 Go.
- **Installez-en plusieurs à la suite,** et mettez en pause ou passez n’importe lequel.
- **Choisissez une version.** Restez sur la dernière ou fixez-en une ancienne.
- **Copies des portages retirés.** Quand un portage n’est plus sur GitHub, le lanceur en cherche une copie sur GTA HUB. Ces copies n’ont pas de somme de contrôle. Cela se désactive dans **Paramètres, Mises à jour**.
- **Des erreurs en mots simples.** Une installation ratée ou un plantage a sa propre page, avec des pistes à essayer.
- **Vos propres portages.** Ajoutez un portage absent de la liste.
- **Une vérification de votre PC.** Elle montre ce qui bloquerait ou ralentirait un portage, et comment y remédier.
- **Des pages que vous organisez.** La roue dentée sur Jouer et sur la page d’un portage installé permet de déplacer les vrais panneaux, de les redimensionner et de voir un aperçu. Les dispositions s’enregistrent, et chaque portage peut avoir la sienne.
- **Revenir en arrière après une mauvaise mise à jour.** La version d’avant est gardée. Un clic la ramène, et vos sauvegardes restent.
- **Portages retirés.** Ils restent une semaine dans votre liste, ou pour de bon si vous voulez. Un réglage les affiche tous.

### Options

<img src="screenshots/options.png" alt="Les options d’un portage, avec le curseur de préréglages" width="100%">

- **Cinq préréglages :** Ultra FPS, FPS, Équilibré, Qualité et Ultra qualité.
- **Des suggestions pour votre carte graphique,** à appliquer en un clic.
- **Chaque option en mots simples,** d’après la documentation du portage, en groupes où l’on peut chercher.
- **Trouver mes meilleurs réglages.** Choisissez les images par seconde voulues, et jusqu’à trois courts vols d’essai trouvent le meilleur préréglage qui les tient. Sous Windows, avec [VIrage](https://github.com/VIrage-bench/VIrage).
- **Codes de configuration.** Envoyez à un ami vos options et vos mods pour un portage sous forme de code court. Il voit chaque changement avant de l’utiliser.

### Commandes

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="Vue en direct d’une manette"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="Contrôle par inclinaison avec une manette en 3D"></td>
  </tr>
  <tr>
    <td align="center"><sub>La vue en direct montre ce que vous pressez et ce que reçoit le jeu.</sub></td>
    <td align="center"><sub>Le contrôle par inclinaison tourne avec la manette dans vos mains.</sub></td>
  </tr>
</table>

- **PlayStation 4 et 5, Xbox, Switch 1 et 2, les deux Steam Controller, 8BitDo et la plupart des autres.** Deux Joy-Con forment une seule manette.
- **Votre disposition.** Changez n’importe quel bouton, réglez sticks et gâchettes, et gardez le tout dans des profils.
- **Souris et inclinaison.** Déplacez la souris avec un stick ou en inclinant, et conduisez ou regardez en inclinant. Les manettes Xbox n’ont pas de capteur de mouvement, cela n’y marche donc pas.
- **Retour au lanceur.** Maintenez HOME, Xbox ou PS 5 secondes pour passer du jeu au lanceur, et de nouveau pour revenir.
- **Le lanceur lui-même** s’utilise à la manette : A sélectionne, B revient, LB et RB changent d’onglet.

#### Clavier et souris

Rien n’est obligatoire : les portages ont leur propre mode clavier et souris, où vos touches agissent comme une manette. Deux modules donnent à la place de vrais contrôles PC. **Utilisez l’un des deux, pas les deux.**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **Où le trouver** | **Commandes, Configuration** | **Mods** |
| **Installé pour** | Votre jeu, donc partagé par tous les portages ci-dessous | Un portage à la fois |
| **Marche avec** | VODKA, Vodka Continued, Tequila, victory-bogdy, Suspect et PengVIn | VODKA, Larpcity, larp-more-better, victory-bogdy et Darner |
| **Changer les touches** | Dans son propre programme | F2 dans le jeu |

- **Un doute ?** Commencez par le mode du portage. Pour de vrais contrôles PC, prenez TrueKeys si votre portage est dans sa colonne, et JF PC Native Controls pour larp-more-better, Larpcity et Darner.
- **Les deux ajoutés ?** Tant que JF PC Native Controls est activé, ViceLauncher tient TrueKeys à l’écart de ce portage.
- **Le moteur Native de Tequila** ne marche pas avec TrueKeys. Son moteur normal, si.

### Mods

<img src="screenshots/mods.png" alt="L’onglet Mods" width="100%">

- **Tous les mods de PortWatch,** sans les autres lanceurs de sa liste, avec les résultats des testeurs pour chaque portage. Le lanceur prévient avant d’ajouter un mod non confirmé pour le vôtre. Quelques-uns ne peuvent pas être installés pour vous, et disent pourquoi.
- **Mods installés.** Voyez-les par portage, activez-les ou non, mettez-les à jour ou retirez-les, et ajoutez en un clic un mod utilisé sur un autre portage.
- **Ensembles.** Gardez des ensembles de mods nommés pour un portage et passez de l’un à l’autre.
- **Sans mods.** Lancez un portage une fois sans ses mods. Si un mod est en cause dans un plantage, le rapport le nomme.
- **Vos propres fichiers.** Ajoutez un mod depuis un fichier, et retirez-le proprement plus tard.
- **Ces mods fonctionnent-ils ?** Après avoir joué avec un mod, dites s’il a fonctionné. Chaque mod montre ce qu’en ont dit les autres joueurs pour chaque portage.
- **Native ou Classique.** Indiquez pour quelle version de Tequila, Suspect ou Vodka Continued un mod est fait. Il attend pendant que vous jouez à l’autre.

### Sauvegardes

- **Un gestionnaire pour chaque portage.** Gardez des sauvegardes sous un nom, puis restaurez-les, exportez-les ou supprimez-les.
- **Copies automatiques** avant chaque lancement et chaque mise à jour.
- **Synchronisation.** Une seule sauvegarde pour tous vos portages. Celle de chacun est copiée avant.
- **Progression de l’histoire,** lue dans la sauvegarde elle-même.

### Statistiques

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="Le rapport d’une session"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="La page Statistiques"></td>
  </tr>
  <tr>
    <td align="center"><sub>Une session, avec ses images par seconde du début à la fin.</sub></td>
    <td align="center"><sub>Toutes les sessions ensemble, pour chaque portage.</sub></td>
  </tr>
</table>

- **Un rapport par session :** moyenne, médiane, 1% et 5% les plus bas, graphique des images par seconde, CPU, mémoire et mémoire vidéo, et captures. Les 20 derniers par portage sont gardés.
- **Le début est écarté,** 10 minutes sauf réglage contraire, pour que le chargement et les shaders ne pénalisent pas un portage.
- **Une console en direct** montre la sortie du portage, les images par seconde et la mémoire pendant qu’il tourne.
- **Le partage dépend de vous.** Un rapport ne quitte votre PC que si vous appuyez sur **Partager**, avec cinq captures cochées au plus.
- **Images par seconde pour chaque portage,** même ceux qui n’en montrent pas, avec les images réelles et générées en deux lignes sur un graphique. Sous Windows et Linux.

### À votre goût

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="Cinq thèmes en une image : Light, Nord, Gruvbox Dark, Dracula et Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="La première page de la configuration"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light, Nord, Gruvbox Dark, Dracula et Tokyo Night, cinq des 14 choix.</sub></td>
    <td align="center"><sub>Une courte configuration pour démarrer.</sub></td>
  </tr>
</table>

- **14 thèmes,** mouvements réduits, contraste élevé, texte en gras et couleurs d’état adaptées au daltonisme.
- **Steam.** Ajoutez à Steam le lanceur ou n’importe quel portage installé.
- **Caches.** Voyez la place prise par les shaders et téléchargements de chaque portage, et videz-les.
- **Outils d’IA.** Claude Code et OpenCode peuvent piloter le lanceur par un serveur MCP local. Il est désactivé tant que vous ne l’activez pas dans **Paramètres, Avancé**, et ne répond que sur ce PC.

## Portages intégrés

ViceLauncher sait installer, lancer et régler ceux-ci. La liste du lanceur montre les dix premiers de PortWatch, plus Coroq, VODKA, Vodka Continued et tous ceux que vous avez installés : elle change donc. Le [Vice Board](https://luckyhead11.github.io/ViceLauncher/) donne les notes et avis actuels.

| Portage | Cartes graphiques | Linux | Ce que c’est |
| --- | --- | --- | --- |
| AMER | NVIDIA, AMD | Proton | Un dérivé de LarpCity pour cartes de 6 ou 8 Go, avec des versions à part pour celles sans ray tracing. |
| CNF 2.0 | NVIDIA, AMD | Proton | Une nouvelle r??criture D3D12 du port Larpcity, avec FSR 4, DLSS, g?n?ration d?images et une interface uniquement au contr?leur. |
| Coroq | NVIDIA, AMD, Intel | Proton | Un portage issu de Kelvaroq. ViceLauncher lance son moteur directement. |
| Darner | NVIDIA | Proton | La version NVIDIA de VIctory en programme à part, avec réglages sur F1 et statistiques sur F3. |
| Larpcity AMD | AMD | Non | Larpcity avec les correctifs AMD, la génération d’images FSR et Anti-Lag 2. |
| larp-more-better | NVIDIA, AMD | Proton | DLSS, FSR et XeSS, génération d’images, profils matériels et un menu sur F10. |
| PengVIn | AMD | Natif | Un portage réservé à Linux et aux cartes Radeon RDNA 2, 3 et 4, compilé depuis les sources. |
| WingVIn | AMD | Non | La version Windows de PengVIn, pour les cartes Radeon RX 6000, 7000 et 9000 avec Resizable BAR. |
| SHADDER | NVIDIA, AMD, Intel | Proton | Pour les cartes de 6 Go et plus, avec DLSS, XeSS, FSR et génération d’images. |
| Suspect | NVIDIA | Proton | Un portage de la lignée VIctory avec tous les upscalers dans le téléchargement, l’affichage des images par seconde sur F9 et les réglages sur F10. |
| Tequila | NVIDIA | Proton | Un portage de la lignée VODKA avec son propre lanceur et une préparation équilibrée des shaders. |
| Vice-Tay | NVIDIA | Proton | Un dérivé de VIctory réglé sur une RTX 4090. |
| VIctory lowmem | NVIDIA | Proton | Fait pour une carte de 6 Go et 16 Go de mémoire. |
| VIctory xmem | AMD | Natif | Un portage réservé à Linux qui relie la mémoire du jeu directement à la carte graphique. |
| VODKA | NVIDIA, AMD | Proton | Un dérivé de Larpcity. **N’est plus maintenu** ; 0.9.2 est la dernière version. |
| Vodka Continued | NVIDIA, AMD | Proton | Prend la suite de VODKA, surtout avec des correctifs de mémoire et de saccades. |

## Installation

Téléchargez la dernière version depuis [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest). Le lanceur n’a besoin de rien d’autre. Les outils qu’un portage demande sont installés avec lui.

### Windows

Demande Windows 10 22H2 64 bits ou Windows 11.

1. Lancez **ViceLauncher-Setup-\<version\>.exe**. L’installation ne vaut que pour vous et ne demande donc pas d’administrateur.
2. Si SmartScreen apparaît, choisissez **Informations complémentaires**, puis **Exécuter quand même**. L’installateur n’est pas signé.

Sans installateur ? Décompressez **ViceLauncher-\<version\>-portable-win-x64.zip** où vous voulez et lancez `ViceLauncher.exe`. Gardez les fichiers et dossiers à côté. Les réglages vont toujours dans votre dossier utilisateur ; placez un fichier vide nommé `portable.txt` à côté du programme pour les garder là aussi.

### macOS

Il faut un Mac avec une puce Apple (M1 ou plus récente) et macOS 15 ou plus récent.

1. Décompressez **ViceLauncher-\<version\>-macos-arm64.zip**, déplacez **ViceLauncher** dans le dossier **Applications** et ouvrez-le.
2. macOS dit ne pas pouvoir vérifier l’app, car elle n’est pas signée avec un compte développeur Apple. Fermez le message, ouvrez **Réglages Système, Confidentialité et sécurité**, et appuyez sur **Ouvrir quand même**.

Ces portages tournent sur un Mac :

| Portage | Il faut |
| --- | --- |
| WinMac | Toute puce Apple, Rosetta et le Game Porting Toolkit d’Apple |
| BareMetalVI | Toute puce Apple, rien d’autre à installer |
| larp-macos | M3 ou plus récente, macOS 27, 24 Go de mémoire et CrossOver Preview |

La mesure des images par seconde et **Trouver mes meilleurs réglages** ne fonctionnent pas encore sur Mac.

### Linux

Demande un système 64 bits comme Ubuntu 24.04, Debian 13, Fedora 40 ou plus récent, et un pilote graphique avec Vulkan. Les portages Windows demandent aussi Steam avec une version de Proton.

**AppImage**, qui peut se mettre à jour seule :

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian, Ubuntu, Mint, Fedora, ou sans root</strong></summary>

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball ou zip**, pour votre utilisateur seul et sans root :

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

Les manettes peuvent demander une autorisation, une seule fois. La page **Configuration** de l’onglet **Commandes** s’en charge et demande votre mot de passe.

### Steam Deck

Utilisez l’AppImage en mode Bureau, puis appuyez sur **Ajouter ViceLauncher à Steam** dans **Paramètres, Général**. Depuis le mode Jeu, le lanceur s’ouvre en plein écran avec du texte et des boutons plus grands. Chaque portage installé peut aussi être ajouté à Steam. Laissez désactivée, pour ces entrées, l’option de Steam qui force un outil de compatibilité Steam Play : le lanceur gère Proton lui-même.

### Premier lancement

Une courte configuration demande deux dossiers et quelques choix :

1. **Le dossier du jeu**, celui qui contient `game_scarlett_master.exe`.
2. **Un dossier pour les portages** sur le même disque. Le jeu ne peut pas être relié à un autre disque.

Choisissez ensuite un portage, appuyez sur **Installer**, puis sur **Jouer**. Le premier lancement d’un portage peut être long, car il compile ses shaders.

## Mise à jour

- **Les portages** affichent un bouton de mise à jour avec les notes de version. **Paramètres, Mises à jour** peut vérifier régulièrement et les mettre à jour pour vous.
- **Le lanceur installé sous Windows, le zip portable, l’app Mac, l’AppImage et le tarball** se mettent à jour seuls et ouvrent ensuite la nouvelle version. Une mise à jour majeure montre les changements en pleine page, un correctif dans une petite fenêtre.
- **Les paquets `.deb` et `.rpm`** ne le font pas. Téléchargez le nouveau paquet et installez-le de la même façon.

Vous venez de la 2.6 ou plus ancienne ? Réglages, portages et sauvegardes sont lus dans les mêmes dossiers qu’avant.

## Le Vice Board

[Le site public](https://luckyhead11.github.io/ViceLauncher/) marche sans rien installer. Il montre qui joue, où en est chaque portage, les avis, le matériel et les rapports de session que les gens ont partagés. Chaque portage a sa page.

Partager des chiffres et des avis est facultatif. [Ce qui est envoyé, exactement](https://luckyhead11.github.io/ViceLauncher/privacy.html) liste chaque champ. Vous pouvez changer d’avis dans **Paramètres, Général**.

## Sécurité et confidentialité

- **Un signal compte le lanceur.** Au premier lancement, il envoie au Vice Board un nombre aléatoire, sa version et le système (Windows, macOS ou Linux), avant tout choix de partage.
- **Tout le reste est votre choix.** Partage activé, il envoie aussi votre matériel, le portage joué, comment il a tourné et quels mods de la liste étaient activés. Votre nom, compte, dossier de jeu, sauvegardes et journaux ne sont jamais envoyés.
- **Le lanceur ne fait que lire votre dossier de jeu.** Les portages y accèdent par des liens. Si un portage modifie un fichier du jeu par un lien, le lanceur ne peut pas l’empêcher, mais il vérifie à la fermeture et vous prévient.
- **Les autres connexions** sont PortWatch, GitHub et les autres sites qui hébergent des portages, et les outils nécessaires pour en compiler un.
- **Les rapports de plantage** s’ouvrent dans votre navigateur : vous pouvez les lire et les modifier avant l’envoi.
- **Chaque portage et mod est analysé** avant d’être décompressé, par Microsoft Defender sous Windows et ClamAV sous Linux si vous l’avez. Un portage compilé depuis les sources est analysé avant. Sa page montre le résultat, et **Paramètres, Mises à jour** permet de désactiver l’analyse.
- **L’onglet En ligne** lit la liste des serveurs sur PortWatch. Rejoindre télécharge le mod multijoueur depuis le site de son auteur et le compare à sa somme de contrôle ; AmericasM n’en publie pas.

## Dépannage

- **Le clavier ne fait rien dans un portage.** Si vous avez ajouté les deux modules, retirez-en un, voir [Clavier et souris](#clavier-et-souris).
- **Rien ne se passe après Jouer.** Vérifiez le dossier du jeu dans **Paramètres, Général**, puis ouvrez le dernier journal depuis les **Outils** du portage.
- **Le gestionnaire de sauvegardes montre le mauvais dossier.** Utilisez-y **Changer de dossier**.
- **Une session n’a pas d’images par seconde.** Le portage ne les indique pas et le lanceur n’a pas pu les mesurer. Le rapport garde tout le reste.
- **Une session n’a pas de captures sous Linux.** Installez `grim`, `spectacle`, `scrot` ou ImageMagick.
- **Le lanceur ne trouve pas Proton.** Installez Steam et une version de Proton, puis redémarrez le lanceur.
- **Autre chose ?** [Ouvrez un ticket](https://github.com/LuckyHead11/ViceLauncher/issues) et joignez le journal.

## Pour utilisateurs avancés

<details>
<summary><strong>Où tout est rangé</strong></summary>

| Quoi | Windows | Linux |
| --- | --- | --- |
| Réglages et journaux | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| Sauvegardes nommées et copies | `saves` dans ce dossier | pareil |
| Rapports de session | `sessions` dans ce dossier | pareil |
| Portages | le dossier choisi | pareil |

Sur un Mac, réglages et journaux sont dans `~/Library/Application Support/ViceLauncher`, et le reste est pareil.

Désinstaller le lanceur laisse ces dossiers en place. Supprimez-les vous-même pour tout retirer.

</details>

<details>
<summary><strong>Ligne de commande</strong></summary>

Le programme installé marche aussi sans fenêtre :

```sh
vicelauncher --list            # portages, et ce qui est installé
vicelauncher --install <id>    # installe un portage
vicelauncher --update <id>     # met à jour un portage installé
vicelauncher --run <id>        # lance un portage et attend sa fermeture
vicelauncher --shortcut <id>   # place un raccourci sur le bureau
vicelauncher --help            # tout le reste
```

</details>

<details>
<summary><strong>Compiler depuis les sources</strong></summary>

Tout le lanceur est dans `rust/`. Il faut Rust 1.100.1 ; `rust/rust-toolchain.toml` le choisit pour vous.

```sh
cd rust
cargo run -p vicelauncher                 # compiler et lancer
cargo test --workspace                    # tests
cargo run -p vicelauncher -- --selftest   # autotest
```

Sous Ubuntu, installez d’abord ceci :

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

Pour créer les paquets Linux, lancez `cargo build --release --locked -p vicelauncher` dans `rust`, puis `./scripts/build-linux.sh --fetch-appimagetool` dans le dossier principal. Ils arrivent dans `dist/`.

Les anciens lanceurs en C# et Python sont encore dans `src/` et `linux/`, mais ne reçoivent plus de mises à jour.

</details>

## Traductions

Cette page, le lanceur et le Vice Board peuvent tous être traduits. [Comment aider](Languages/README.md).

## Historique des étoiles

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Graphique de l’historique des étoiles" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">Si ViceLauncher vous rend service, <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">une étoile</a> aide d’autres personnes à le trouver.</p>

portwatch-verify-emtqhh5xow8j
