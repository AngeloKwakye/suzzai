# Issues and incidents

An **issue** is a group of events with the same cause. An **incident** is an issue that someone needs to act on.

## How events are grouped

Events belong to the same issue when all of these match:

- the environment and the service name
- the exception's type
- the first line of its message, ignoring parts that vary: numbers, IDs, quoted text, links and email addresses
- the function and file where your own code first appears in the stack trace, ignoring line numbers

A failed attempt of a job and its final failure are one issue. Messages sent by hand are grouped by their text if they are warnings or worse. Other messages are only listed as events.

## When incidents open

| Event | What happens |
|---|---|
| Critical | Opens an incident with critical severity |
| Error | Opens an incident with high severity |
| Warning | Counts towards the issue only |

While an incident is unresolved or ignored, more events only raise the issue's count. An event doesn't change the severity of an existing incident.

If the problem returns after the incident was resolved:

- Within 7 days, the same incident reopens.
- Later, a new incident opens for the same issue.

`SUZZAI_REOPEN_DAYS` on the worker changes the number of days. With 0, a new incident opens every time.

## Handling an incident

Every member of the organization can assign an incident, change its severity and change its status:

| From | To |
|---|---|
| Open | Acknowledged, investigating, resolved, ignored |
| Acknowledged | Investigating, resolved, ignored |
| Investigating | Acknowledged, resolved, ignored |
| Resolved or ignored | Open |

"Investigating" means that a person is working on it. Each change appears in the incident's timeline and in the audit log, with the name of the person who made it.

suzzai can also ask an AI model for the probable cause. This doesn't change the incident's status. See [AI investigation](AI_INVESTIGATION.md).

Incidents and their issues are kept after their events are deleted.
