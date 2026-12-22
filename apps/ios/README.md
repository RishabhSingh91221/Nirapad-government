# NIRAPAD iOS

Targets: NIRAPADField, NIRAPADCitizen (iOS 16+).
Shared logic via UniFFI XCFramework from `shared/core`.
Phase 0: no alert dispatch from any screen.

## Building the iOS apps in Xcode

The Swift sources are in `Field/Sources` and `Citizen/Sources`. Xcode project files are created
in Xcode, so they are not written by hand here. Steps:

1. Create an iOS App project for `NIRAPADField` (iOS 16 minimum, iPhone and iPad) and add the
   files in `Field/Sources` and `Field/Resources` to its target.
2. Add the GRDB package (`https://github.com/groue/GRDB.swift`). The encrypted store needs the
   SQLCipher-enabled build of GRDB. Select the SQLCipher product in the package settings and
   confirm the exact product name in the Xcode package list.
3. Repeat for `NIRAPADCitizen` with `Citizen/Sources` and `Citizen/Resources`. The Citizen app
   uses only the Keychain and URLSession, so it needs no GRDB.
4. Before release, inject the approved server SPKI pin in
   `Field/Sources/Network/SyncApi.swift`, and the approved guide content public key in
   `Citizen/Sources/Guides/GuideVerifier.swift`. The fail-closed defaults contain no usable key.
5. Add the Keychain sharing and background task capabilities used by the Field app.
