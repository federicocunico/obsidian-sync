# Spec Delta

## MODIFIED Requirements

### Requirement: Release pipeline on version tag
Pushing a git tag matching `v*` SHALL trigger a CI pipeline. It SHALL build installers for Windows x64 (`.msi` and NSIS `.exe`) and macOS Apple Silicon (`.dmg`) and publish a GitHub Release only after every build succeeded. macOS Intel is not built.

#### Scenario: Tag push
- **GIVEN** a commit is tagged `v1.3.0` and the tag is pushed
- **WHEN** the release pipeline completes
- **THEN** a GitHub Release `v1.3.0` exists with the Windows `.msi` and `.exe` and one macOS `.dmg` file (Apple Silicon)

#### Scenario: Version mismatch
- **GIVEN** the tag is `v1.3.0` but the application version in the project manifest is `1.2.9`
- **WHEN** the pipeline runs
- **THEN** the pipeline fails before building, with an error describing the mismatch

#### Scenario: No secrets required
- **GIVEN** the repository has no secrets besides the automatic GitHub token
- **WHEN** the pipeline runs
- **THEN** the installers are built and published, and they contain no OAuth secret or signing key

#### Scenario: Intel Mac sees the release page
- **GIVEN** an installed app on an Intel Mac finds a newer release
- **WHEN** the update banner is shown
- **THEN** it links to the release page instead of a download, since no Intel installer exists
