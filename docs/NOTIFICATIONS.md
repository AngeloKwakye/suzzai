# Notifications

suzzai can tell your team about incidents in Slack or by email. Owners and admins set this up under **Notifications** in the dashboard, by adding destinations. A destination is one Slack channel or one email address, with rules for what it hears about.

## Slack

1. Make sure that `SUZZAI_ENCRYPTION_KEY` is set, because suzzai stores the webhook encrypted. See [AI investigation](AI_INVESTIGATION.md#the-encryption-key).
2. In Slack, [create an app with an incoming webhook](https://docs.slack.dev/messaging/sending-messages-using-incoming-webhooks) for the channel.
3. Add a destination in suzzai, and paste the webhook's address.
4. Choose **Send test**.

Anyone who has the webhook's address can post to the channel, so suzzai never shows it again.

## Email

Set the mail server and the sender in `.env`, then restart the server and worker:

```sh
SUZZAI_SMTP_URL=smtp://user:password@mail.example.com:587?tls=required
SUZZAI_MAIL_FROM=suzzai <alerts@example.com>
```

| Start of the address | Connection |
|---|---|
| `smtps://` | Encrypted from the start, on port 465 unless you name another |
| `smtp://` with `?tls=required` | Switches to encryption (STARTTLS), on port 587 unless you name another |
| `smtp://` | Not encrypted, on port 25. Refused if the address contains a password. |

Special characters in the password have to be encoded, such as `%40` for `@`.

Then add a destination for each email address. suzzai doesn't check who owns an address, so send a test first.

## What a destination hears about

| Rule | Choices |
|---|---|
| Application | All, or one |
| Environment | All, or those with a certain name, in every application |
| Severity | A severity and everything above it. "High and above" is the default. |
| When an incident opens or reopens | On or off |
| When AI finishes an investigation | On or off |

A destination with both switches off is paused.

More events of an incident that is already open don't send anything, and neither does changing its severity by hand. Resolved and ignored incidents are not reported when an investigation finishes. suzzai doesn't limit how many notifications it sends yet, so many new problems at once mean many messages.

## What is sent

The incident's title, application, environment, severity, how often it was seen, the person assigned and a link. After an investigation, also the summary, the probable cause and up to three steps to take.

Secrets and email addresses are removed. Stack traces, request paths and tags are not sent. The link starts with `SUZZAI_PUBLIC_URL`, so set that to the address your team uses.

## Delivery

Notifications wait in their own queue, so a problem with Slack or the mail server never holds up events or incidents.

If the service is busy or can't be reached, suzzai tries up to 10 times within about 20 minutes. If it refuses the message, for example because the webhook was deleted, suzzai stops at once. The Notifications page shows the reason, and the incident's timeline shows who was notified.

In rare cases a message arrives twice, when a worker stops right after sending it.
