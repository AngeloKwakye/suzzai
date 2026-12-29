# Editions

suzzai is an open core product. This page defines what is open source and what is planned as a paid product. No paid edition exists yet.

| | Community | Cloud | Enterprise |
|---|---|---|---|
| **For** | Anyone hosting suzzai themselves | Teams who want it hosted for them | Organizations with governance needs |
| **Source** | Open, in this repository | Closed | Closed |
| **Price** | Free | Usage-based | Contract |

## Community

- Node.js and Laravel SDKs
- Self-hosted deployment
- Event monitoring
- Incident management
- AI investigation using your own model
- Slack and email notifications

Community is a complete product for a working team. It therefore includes organizations, members, basic roles, incident assignment, a basic audit log and a configurable retention period.

## Cloud

- Managed hosting and infrastructure
- Team collaboration beyond the Community basics
- Extended retention of hosted data
- Advanced analytics
- Usage-based pricing

## Enterprise

- SSO and advanced access control
- Audit exports and compliance features
- Supported private deployments
- Advanced integrations
- Custom retention policies, such as rules per application
- Enterprise support

## Rules

1. Security fixes, tenant isolation, redaction and encryption are never paid features.
2. A feature released in Community stays in Community.
3. Community never needs suzzai Cloud, a license key or usage reporting to work.
4. Paid features are separate programs in a private repository. They talk to the open source server over its API, and never include, link to or modify its code.
5. A paid feature that needs a change to the server gets that change made here, in the open.
6. This repository contains no paid code or disabled paid features.

## Licensing

| Part | License | What it means |
|---|---|---|
| Server and dashboard | AGPL-3.0 | Free to use, change and host. Anyone who offers a modified version over a network must share their changes, including us. |
| `packages/` | MIT | Can be installed in any application, including closed source ones. |

Contributors sign nothing and keep their copyright. That is why rule 4 matters: without their permission, their AGPL code can't become part of a closed program. suzzai Cloud can run the open source server under the same terms as everyone else.
