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
4. Paid code lives in a separate private repository that depends on these crates. This repository contains no paid code or disabled paid features.

## Licensing

Everything in this repository is MIT licensed, including outside contributions. Anyone can use it, change it and build on it, in closed products too. The paid editions rely on the same terms, so contributors don't need to sign anything.
