# Messages d'autres programmes, et IA au choix

## Faire parler le compagnon

```
Wonderpane.exe --message "Compilation terminée"
```

Ou déposer un fichier `.json` dans `%APPDATA%\Wonderpane\messages\` :

```json
{ "text": "Sauvegarde terminée" }
```

- Texte brut, une ligne, 200 caractères au plus.
- Un message toutes les 20 secondes au plus, 30 par heure, 5 en attente ; le reste est ignoré.
- Fichier de plus de 4 Ko ou illisible : renommé en `.refused`. Message de plus d'une heure : retiré sans être montré.
- Compagnon masqué : notification Windows.
- Aucun port réseau n'est ouvert. Rien n'est exécuté.

## Être prévenu quand un agent de code a terminé

À copier soi-même (le programme ne modifie les réglages d'aucun outil). Dans la fenêtre : **Compagnon → Exemple pour un agent de code** donne la même chose avec le bon chemin.

Claude Code, `~/.claude/settings.json` :

```json
{
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "command", "command": "\"C:/chemin/Wonderpane.exe\" --message \"L'agent a terminé.\"" } ] }
    ]
  }
}
```

## IA connectée (éteinte par défaut)

**Compagnon → Messages et IA** : choisir le service, le modèle et la clé, puis allumer. Un clic sur le compagnon ouvre une question courte.

| Service | Adresse |
|---|---|
| OpenAI | `https://api.openai.com/v1/chat/completions` |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai/chat/completions` |
| Mistral | `https://api.mistral.ai/v1/chat/completions` |
| OpenRouter | `https://openrouter.ai/api/v1/chat/completions` |
| Ollama (ce PC) | `http://localhost:11434/v1/chat/completions` |
| LM Studio (ce PC) | `http://localhost:1234/v1/chat/completions` |
| Claude | `https://api.anthropic.com/v1/messages` |

- La clé va dans le Gestionnaire d'identification de Windows, une entrée par serveur. Jamais dans un fichier ni un journal.
- `https://` obligatoire, sauf vers ce PC. Les redirections ne sont pas suivies.
- Envoyé, et seulement à la demande : la question, le nom du modèle, une consigne fixe, et les cases cochées (heure, météo, état du PC).
- La réponse n'est que du texte affiché. Plafond quotidien : 20 questions par défaut.
