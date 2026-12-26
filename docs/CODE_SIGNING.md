# Code signing policy

**Current status:** Doca's installers do not have a Windows code-signing certificate yet. We plan to apply to the [SignPath Foundation](https://signpath.org), which signs open-source projects for free. This page describes the rules we follow, and it will name the certificate when there is one.

## What gets signed

- Only `doca.exe` and `Doca-Setup-<version>.exe`, built from the source code in this repository.
- The build runs on GitHub, from the `main` branch, with the [Instalador](../.github/workflows/instalador.yml) workflow.
- GitHub attests which commit each installer was built from. Anyone can check it: `gh attestation verify Doca-Setup-<version>.exe -R caionunespn/doca`. This covers version 0.12.0 and later.
- Every signing request is approved by hand, one release at a time.

## Roles

| Role | Who |
| --- | --- |
| Author, reviewer and approver | [Caio Nunes](https://github.com/caionunespn) |

Changes reach `main` only through a pull request with passing checks. Changes from anyone else are reviewed before they are merged. Whoever holds one of these roles uses two-factor authentication on GitHub and on the signing service.

## Privacy

Doca asks GitHub whether there is a new version when it opens and once a day, and downloads it only when you click **Atualizar** (Update). You can turn the check off in Settings. GitHub sees what any connection shows, such as your IP address. Apart from that, this program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

More in [Privacy and security](../README.md#privacy-and-security).

## Update signature

Separately from the Windows certificate, every release has an `atualizacao.txt` signed with a key that is kept off GitHub. Doca checks it before installing an update.

Found a problem with a signed file? [Report it privately](https://github.com/caionunespn/doca/security/advisories/new).
