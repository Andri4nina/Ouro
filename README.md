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

- **Mémoire** : « retiens que je présente le master lundi », « oublie ça ».
  Ces faits sont gardés dans `%APPDATA%\Ouro\memoire.txt` (clic droit sur la
  pastille › Mémoire d'Ouro) et servent à toutes ses réponses, même après un
  redémarrage. Réveillé, il garde aussi le fil des 20 derniers échanges
  (`history` dans la configuration).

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

Prérequis : Rust, et une fois pour toutes

**une clé Groq gratuite** : créez-la sur https://console.groq.com/keys (sans
carte bancaire) et collez-la dans la configuration (voir plus bas). Elle sert
à la fois à **entendre** (Whisper transcrit vos phrases en français) et, par
défaut, à **réfléchir**. Aucun réglage Windows n'est nécessaire.

```powershell
cargo build --release
.\target\release\ouro.exe --install
```

`--install` copie Ouro dans `%LOCALAPPDATA%\Programs\Ouro`, l'ajoute au menu
Démarrer, le lance avec Windows et le démarre. `--uninstall` retire le
démarrage automatique. `ouro --check` dit ce qui marche et ce qui manque.

## Choisir l'IA

Par défaut Ouro utilise **Groq**, gratuit et rapide (Llama 3.3 70B). Ouvrez la
configuration (clic droit sur la pastille › Configuration, ou
`%APPDATA%\Ouro\config.toml`) et collez votre clé :

```toml
brain = "groq"

[providers.groq]
base_url = "https://api.groq.com/openai/v1"
model = "llama-3.3-70b-versatile"
api_key = "votre clé"
```

Pour une autre IA, changez `brain` et renseignez sa clé, par exemple :

```toml
brain = "mistral"

[providers.mistral]
base_url = "https://api.mistral.ai/v1"
model = "mistral-large-latest"
api_key = "votre clé"
```

Groq, Gemini, OpenRouter, Mistral, OpenAI et Ollama (local, sans clé) sont déjà
listés ; toute API compatible OpenAI s'ajoute de la même façon. À la voix :
« Ouro, utilise Mistral », « passe sur Groq ». Les clés restent dans ce fichier, jamais dans
le code ni dans git.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/main.rs` | veille, réveil, conversation, exécution des actions, installation |
| `src/ears.rs` | micro, détection de la voix, transcription Whisper (Groq) |
| `src/voice.rs` | voix française (Windows) |
| `src/clap.rs` | détection des claps et claquements de doigts |
| `src/brain.rs` | l'IA choisie → réponse + actions JSON |
| `src/apps.rs`, `src/files.rs`, `src/projects.rs` | applications, documents et diaporamas, projets |
| `src/tray.rs` | pastille et menu |
| `src/config.rs`, `src/words.rs`, `src/log.rs` | configuration, phrases reconnues, journal |

Journal : `%APPDATA%\Ouro\ouro.log`.

## Licence

MIT.
