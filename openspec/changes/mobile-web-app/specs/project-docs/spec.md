# Spec Delta

## MODIFIED Requirements

### Requirement: README states only supported platforms

The README SHALL name Windows 10/11 x64 and macOS on Apple Silicon as the supported systems
and SHALL say that Intel Macs are not supported. It SHALL present the phone app separately, as a web
app for iPhone, iPad and Android that works with Dropbox only, with its address and the steps to
install it.

#### Scenario: An Intel Mac user checks the install section

- **WHEN** someone with an Intel Mac reads the install section
- **THEN** it tells them there is no build for their machine

#### Scenario: An iPhone user looks for the app

- **WHEN** someone reads the README's phone section
- **THEN** they find the address to open in Safari, how to add the app to the Home Screen, and that it needs a vault stored in Dropbox
