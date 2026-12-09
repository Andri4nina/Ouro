# Ouro

Assistant vocal personnel pour Windows, en Rust. Un vrai programme (pas de
navigateur) : une pastille près de l'horloge, la voix française de Windows,
et une IA qui décide quoi faire — Ouro l'exécute lui-même sur le PC.

## Ce qu'il fait

- **En veille**, il n'écoute que vos mains : **deux claps** le réveillent.
- **Réveillé**, il vous écoute en français et répond à voix haute.
  « **Va dormir** » (ou « bonne nuit », « mets-toi en veille ») le rendort.
- **Applications** : « ouvre Word », « lance la calculatrice ».
- **Documents** : « ouvre mon rapport de stage » — il cherche sur tous vos disques.
- **PowerPoint** : « lance ma présentation master » démarre le diaporama en
  plein écran ; « prépare ma présentation master » l'arme, et un
  **claquement de doigts** le lance.
- **Projets** (`D:\Projet`, `E:\Projet`…) : « ouvre le projet Portfolio »,
  « ouvre Portfolio dans VS Code », « lance le projet Portfolio » — il trouve la
  commande (`npm run dev`, `cargo run`, `python main.py`…) et la lance dans sa
  propre fenêtre.
- **Le reste** : recherche web, sites, verrouiller / éteindre / redémarrer le PC,
  commandes PowerShell.

**Vous gardez la décision finale** : lancer un projet, une commande, verrouiller
ou éteindre le PC attend votre « oui » (« Monsieur, je dois … Je le fais ? »).

## La pastille

| Couleur | État |
| --- | --- |
| gris | en veille, attend deux claps |
| vert | vous écoute |
| violet | réfléchit |
| bleu | parle |
| rouge | problème (voir l'info-bulle et le journal) |

Clic droit : réveiller, mettre en veille, configuration, journal, quitter.

## Installation

Prérequis : Rust, et une fois pour toutes :

1. **Reconnaissance vocale en ligne** de Windows activée :
   Paramètres › Confidentialité › Voix (Ouro vous y emmène s'il le faut).
2. **Claude Code connecté** à votre abonnement : dans un terminal, `claude`,
   puis `/login`.

```powershell
cargo build --release
.\target\release\ouro.exe --install
```

`--install` copie Ouro dans `%LOCALAPPDATA%\Programs\Ouro`, l'ajoute au menu
Démarrer, le lance avec Windows et le démarre. `--uninstall` retire le
démarrage automatique. `ouro --check` dit ce qui marche et ce qui manque.

## Choisir l'IA

Par défaut Ouro utilise **votre abonnement Claude** (via Claude Code, sans clé).
Pour une autre IA, ouvrez la configuration (clic droit sur la pastille ›
Configuration, ou `%APPDATA%\Ouro\config.toml`) :

```toml
brain = "mistral"

[providers.mistral]
base_url = "https://api.mistral.ai/v1"
model = "mistral-large-latest"
api_key = "votre clé"
```

OpenAI, Mistral, Groq, OpenRouter, Gemini et Ollama sont déjà listés ; toute API
compatible OpenAI s'ajoute de la même façon. À la voix : « Ouro, utilise
Mistral », « repasse sur Claude ». Les clés restent dans ce fichier, jamais dans
le code ni dans git.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/main.rs` | veille, réveil, conversation, exécution des actions, installation |
| `src/ears.rs` | reconnaissance vocale française (Windows) |
| `src/voice.rs` | voix française (Windows) |
| `src/clap.rs` | détection des claps et claquements de doigts |
| `src/brain.rs` | Claude ou autre IA → réponse + actions JSON |
| `src/apps.rs`, `src/files.rs`, `src/projects.rs` | applications, documents et diaporamas, projets |
| `src/tray.rs` | pastille et menu |
| `src/config.rs`, `src/words.rs`, `src/log.rs` | configuration, phrases reconnues, journal |

Journal : `%APPDATA%\Ouro\ouro.log`.

## Licence

MIT.
