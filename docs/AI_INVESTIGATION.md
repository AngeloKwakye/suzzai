# AI investigation

When an incident opens, suzzai can ask an AI model what probably went wrong. The answer appears on the incident's page: a summary, a probable cause, the events that support it, steps to take, and what the model couldn't see. suzzai never carries out those steps itself.

You choose the provider and pay it directly. Until you set one up, nothing is sent anywhere.

## Set it up

1. Set `SUZZAI_ENCRYPTION_KEY` in `.env`, and restart the server and worker. It encrypts the API keys and Slack webhooks that people save. Generate one with `openssl rand -hex 32`. Models that need no API key work without it.
2. As an owner or admin, open **AI** in the dashboard.
3. Choose a provider and a model, and enter the API key.

| Provider | What you need |
|---|---|
| Anthropic | An API key from the [Claude Console](https://platform.claude.com) |
| OpenAI | An API key and the name of a model that supports structured outputs |
| OpenAI-compatible | The address of any server with OpenAI's chat completions API |

For Ollama on the machine that runs suzzai, choose OpenAI-compatible and enter `http://host.docker.internal:11434/v1`. The worker connects from its container, so `localhost` doesn't work. On Linux, Ollama must also listen on more than `127.0.0.1`, which its `OLLAMA_HOST` setting controls. Make sure that your firewall keeps others out.

The model has to answer in the requested JSON format. Small models often don't, and then the investigation fails with a message that says so.

The suggested `claude-opus-5-6` requires Anthropic to keep your data for 30 days. If your organization has a zero data retention agreement, use `claude-opus-5-5`. If a recent Claude model declines a request for safety reasons, Anthropic may answer with another Claude model instead. The incident shows which model answered.

## When an investigation starts

- An incident opens or reopens.
- The first critical event arrives for an incident that was less severe.
- Someone chooses to investigate on the incident's page.

The first two only apply if "Investigate new incidents automatically" is on. They also skip an issue that was investigated within the last hour, so a problem that keeps returning doesn't run up costs.

Each incident has at most one investigation at a time. The organization's limit, 50 per 24 hours by default, covers all of them, including those that people ask for. The AI page shows how many tokens were used.

To keep an environment's data away from the model, turn AI off for it on its application's page.

## What the model receives

- The issue's first event and its latest four: type, severity, service, message, exception with its stack trace, request method and path, job and tags
- The names of the application and environment, the framework, and the incident's severity, dates and number of events
- The versions in which the problem happened
- When the problem was resolved before, with the notes people wrote
- Titles of up to five other problems in the same environment, from within 10 minutes of the incident

[Redaction](TELEMETRY_SPEC.md) has already removed passwords, tokens and similar secrets, and suzzai repeats it for resolution notes. It also removes email addresses, and leaves out user and request IDs. Other personal data, such as a name in an error message or an ID in a path, is sent.

What the provider does with the data depends on your agreement with it.

## How far to trust the answer

Treat it as a starting point, not a finding. The model sees only the data above, not your source code or servers.

suzzai checks that an answer has the right format and cites at least one of the events it was given. It can't check whether the reasoning is right. The confidence is the model's own estimate, not a measured probability.

Error messages can contain text written by attackers. The model is told not to follow instructions in them, and it has no tools, so the worst result is a misleading answer.

## When something goes wrong

| Problem | What suzzai does |
|---|---|
| The provider is busy or can't be reached | Tries up to 6 times, with growing waits |
| The answer can't be used | Tries once more |
| The API key or model is wrong | Stops, and shows the reason on the incident |

Collecting events and opening incidents continue as usual in the meantime.

## The encryption key

Back it up separately from the database. If it is lost or changed, saved API keys and Slack webhooks can't be read, and you have to enter them again. Nothing else is affected.

To replace it, change `SUZZAI_ENCRYPTION_KEY`, restart the server and worker, and enter the API keys and webhooks again.

## Hosting for people you don't trust

Owners and admins choose the address of an OpenAI-compatible server, and the worker connects to it. If you don't trust everyone who can sign up, set `SUZZAI_AI_PRIVATE_ADDRESSES=block`, so that nobody can reach services in your private network this way. Link-local addresses, where cloud providers offer credentials, are always blocked.
