# How releases are built and signed

Doca's installers do not have a Windows code-signing certificate, so Windows may show a SmartScreen warning the first time you run one. You can check where an installer came from in another way.

## Build

- `doca.exe` and `Doca-Setup-<version>.exe` are built on GitHub, from the `main` branch of this repository, with the [Instalador](../.github/workflows/instalador.yml) workflow.
- GitHub attests which commit each installer was built from. Anyone can check it: `gh attestation verify Doca-Setup-<version>.exe -R caionunespn/doca`. This covers version 0.12.0 and later.
- Changes reach `main` only through a pull request with passing checks, and [Caio Nunes](https://github.com/caionunespn) publishes each release by hand.

## Update signature

Every release has an `atualizacao.txt` signed with a key that is kept off GitHub. Doca checks it before installing an update.

Found a problem with a release? [Report it privately](https://github.com/caionunespn/doca/security/advisories/new).
