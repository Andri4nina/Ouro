# Ouro

Assistant vocal personnel pour Windows, en Rust. Un vrai programme (pas de
navigateur) : une pastille près de l'horloge, la voix française de Windows,
et une IA qui décide quoi faire — Ouro l'exécute lui-même sur le PC.

## Ce qu'il fait

- **En veille**, il n'attend qu'une phrase : « **Ouro, lève-toi** ». La
  reconnaissance vocale française de Windows l'écoute sur le PC, sans rien
  envoyer ; seul un son qui y ressemble est vérifié par Whisper (Groq). Si cette
  reconnaissance manque sur le PC, deux claps le réveillent.
- **Réveillé**, il vous écoute en français et répond à voix haute.
  « **Va dormir** » (ou « bonne nuit », « mets-toi en veille ») le rendort.
- **Lancer n'importe quoi** : « lance Fall Guys », « ouvre Cheat Engine »,
  « lance xampp ». Rien n'est à déclarer d'avance : il cherche au moment où vous
  parlez dans le menu Démarrer, vos projets, puis tous vos disques (raccourcis,
  programmes, dossiers, fichiers). Si rien ne correspond, il relit les disques et
  le menu Démarrer une fois — ce que vous venez d'installer est trouvé aussi. Un
  programme trouvé ailleurs que dans le menu Démarrer attend votre « oui ».
- **Documents** : « ouvre mon rapport de stage » — il cherche sur tous vos disques.
- **PowerPoint** : « lance ma présentation master » démarre le diaporama en
  plein écran ; « prépare ma présentation master » l'arme, et un
  **claquement de doigts** le lance.
- **Piloter le diaporama** : pendant un diaporama lancé par Ouro, la webcam
  s'allume et suit vos mains — **l'index seul tendu** fait avancer,
  **la main gauche grande ouverte** (cinq doigts) fait reculer. À la voix aussi :
  « suivante », « précédente », « termine la présentation ». La webcam s'éteint
  dès que le diaporama se ferme.
- **Mode silencieux** (soutenance, réunion) : « Ouro, ne parle pas pendant ma
  soutenance ». Il n'ouvre plus la bouche et n'agit que sur les phrases qui
  commencent par « Ouro » ; les gestes et « suivante » marchent toujours.
  « Ouro, tu peux reparler » le rétablit.
- **Projets** (`D:\Projet`, `E:\Projet`…) : « ouvre le projet Portfolio »,
  « ouvre Portfolio dans VS Code », « lance le projet Portfolio » — il trouve la
  commande (`npm run dev`, `cargo run`, `python main.py`…) et la lance dans sa
  propre fenêtre.
- **Le reste** : recherche web, sites, verrouiller / éteindre / redémarrer le PC,
  commandes PowerShell.

- **Sites et contexte** : « ouvre YouTube » ouvre le site — et s'il est déjà
  ouvert, il le remet devant au lieu d'en ouvrir un deuxième. « Mets Damso »,
  « cherche 2 minutes du peuple », « non, plutôt… » juste après se font dans
  YouTube, dans l'onglet déjà ouvert. Pour cela Ouro donne à l'IA les titres des
  fenêtres ouvertes (l'onglet actif des navigateurs) et ce qu'il vient de faire.

- **YouTube** : « lance littleroot de Pokémon Émeraude sur YouTube » joue
  directement la première vidéo trouvée (« cherche … sur YouTube » montre la
  liste).
- **Météo** : « quel temps fait-il ? », « il pleut demain ? ». Ville : `city`
  dans la configuration (ou dites-la). Avec `openweather_key` il passe par
  OpenWeather, sinon par Open-Meteo, gratuit et sans clé.
- **Mails** (lecture seule, rien n'est marqué comme lu) : « j'ai des mails ? »,
  « un mail de la banque ? ». À remplir dans `[mail]` : votre adresse et, pour
  Gmail, un *mot de passe d'application*
  (https://myaccount.google.com/apppasswords, la validation en deux étapes doit
  être active) — jamais votre vrai mot de passe.
- **Agenda** : « qu'est-ce que j'ai aujourd'hui / demain / cette semaine ? ».
  Collez dans `calendar_ics` l'adresse secrète iCal de votre agenda (Google
  Agenda › Paramètres › votre agenda › « Adresse secrète au format iCal »).
  Les expéditeurs, objets et débuts de mails, et les rendez-vous, sont envoyés à
  l'IA choisie pour qu'elle vous les résume.

- **Voix** : par défaut **Estelle** (Pocket TTS, de Kyutai), un petit modèle de
  parole gratuit qui tourne sur le processeur du PC, sans Internet
  (`speaking_rate` ne la change pas). Aussi les voix neuronales de Microsoft,
  par Internet (module Python `edge-tts`) : **Vivienne** et **Rémy** (homme), et
  hors ligne les voix Piper **Tom** et **Siwis**
  (`%USERPROFILE%\.ouro\piper`) ou **Paul** (Windows). « Ouro, prends la voix
  Vivienne », « prends la voix Tom », « change de voix » (passe à la suivante
  pour comparer). Si une voix échoue, Ouro passe à la suivante : Estelle,
  Microsoft, Piper, Paul.
  Le choix est gardé dans la configuration (`voice_engine`, `edge_voice`,
  `piper_voice`). Installation de la voix Microsoft :
  `%USERPROFILE%\.ouro\gestes\Scripts\python -m pip install edge-tts`.
  Installation d'Estelle, dans `%USERPROFILE%\.ouro\pocket` :
  `pocket-tts.exe` (https://github.com/kyutai-labs/pocket-tts/releases, version
  Windows x86), puis `model.safetensors`, `tokenizer.json` et
  `embeddings/estelle.safetensors` du dossier `languages/french` de
  https://huggingface.co/kyutai/pocket-tts-without-voice-cloning (CC-BY 4.0), et
  `french.yaml` (dossier `pocket_tts/config` du dépôt) dont les chemins `hf://`
  sont remplacés par ceux de ces fichiers.

- **Comment il vous appelle** : de temps en temps seulement, par l'un des titres
  de `address` dans la configuration (`["patron", "Monsieur"]`).

- **Mémoire** : « retiens que je présente le master lundi », « oublie ça ».
  Ces faits sont gardés dans `%USERPROFILE%\.ouro\memoire.txt` (clic droit sur la
  pastille › Mémoire d'Ouro) et servent à toutes ses réponses, même après un
  redémarrage. Réveillé, il garde aussi le fil des 20 derniers échanges
  (`history` dans la configuration).

**Vous gardez la décision finale** : lancer un projet, une commande, verrouiller
ou éteindre le PC attend votre « oui » (« Je dois … Je le fais ? »).

## La pastille

| Couleur | État |
| --- | --- |
| gris | en veille, attend « Ouro, lève-toi » |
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

Pour les gestes (une fois) : un environnement Python avec MediaPipe et le
modèle de main de Google.

```powershell
python -m venv $env:USERPROFILE\.ouro\gestes
& $env:USERPROFILE\.ouro\gestes\Scripts\python.exe -m pip install mediapipe opencv-python
Invoke-WebRequest https://storage.googleapis.com/mediapipe-models/hand_landmarker/hand_landmarker/float16/latest/hand_landmarker.task -OutFile $env:USERPROFILE\.ouro\gestes\hand_landmarker.task
```

```powershell
cargo build --release
.\target\release\ouro.exe --install
```

`--install` copie Ouro dans `%USERPROFILE%\.ouroin`, l'ajoute au menu
Démarrer et au dossier Démarrage (il se lance avec Windows) et le démarre. `--uninstall` retire le
démarrage automatique. `ouro --check` dit ce qui marche et ce qui manque.

## Choisir l'IA

Par défaut Ouro utilise **Groq**, gratuit et rapide (GPT-OSS 120B). Ouvrez la
configuration (clic droit sur la pastille › Configuration, ou
`%USERPROFILE%\.ouro\config.toml`) et collez votre clé :

```toml
brain = "groq"

[providers.groq]
base_url = "https://api.groq.com/openai/v1"
model = "openai/gpt-oss-120b"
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
| `src/wake.rs`, `voix/ouro_reveil.ps1` | la phrase de réveil |
| `src/clap.rs` | détection des claps et claquements de doigts |
| `src/brain.rs` | l'IA choisie → réponse + actions JSON |
| `src/apps.rs`, `src/files.rs`, `src/projects.rs` | applications, documents et diaporamas, projets |
| `src/slides.rs`, `src/gestures.rs`, `gestes/` | pilotage du diaporama, gestes à la webcam (MediaPipe) |
| `src/memory.rs` | mémoire durable |
| `src/tray.rs` | pastille et menu |
| `src/config.rs`, `src/words.rs`, `src/log.rs` | configuration, phrases reconnues, journal |

Tout ce qui appartient à Ouro est dans `%USERPROFILE%\.ouro` : configuration,
mémoire, journal (`ouro.log`), programme et gestes.

## Licence

MIT.
