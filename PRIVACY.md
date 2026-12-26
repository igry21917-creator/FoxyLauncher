# FoxyLauncher desktop privacy policy

This notice covers the Windows launcher. The website, game servers and third-party mods may process data separately.

## Local data

FoxyLauncher stores profiles, settings, skins, game files and logs on your computer. The friends feature stores the session credential using Windows user protection. When troubleshooting, remove account identifiers, tokens, private URLs and local paths before sharing logs.

## Network features

Network requests disclose your IP address to the destination. The launcher contacts the following services depending on the features in use.

- The launcher checks [GitHub Releases](https://github.com/igry21917-creator/FoxyLauncher/releases/latest) for updates at startup, hourly while visible and on request. These checks do not include your account or game profile. The installer downloads after confirmation.
- Game and component installation can request version metadata, assets and downloads from [Microsoft and Mojang](https://privacy.microsoft.com/privacystatement), [Adoptium](https://www.eclipse.org/legal/privacy/), loader providers (Fabric, Forge, NeoForge, Quilt and OptiFine), [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) and their download hosts.
- Mod and schematic browsing sends searches and version filters to [Modrinth](https://modrinth.com/legal/privacy) or [SchematicIndex](https://schematicindex.com/legal/privacy). Installing from Hub contacts the selected file host, including [Backblaze](https://www.backblaze.com/company/privacy.html).
- Friends and invitations use the configured [Supabase](https://supabase.com/privacy) project. The service processes account identifiers, chosen profile details, friendship requests, presence and invitations. Recipients can see the information needed to join a shared game. See [local mode](FRIENDS.md) to disable the configured backend.
- Enabling live weather sends the selected city's coordinates to [Open-Meteo](https://open-meteo.com/en/terms). Turn off live weather in the launcher to stop forecast requests.
- Discord activity sends status to the local [Discord](https://discord.com/privacy) client when enabled. Disable this integration in launcher settings to stop sharing it.
- The offline server listens on this computer only. Public hosting via e4mc is disabled for offline profiles. Joining a remote world connects to the address supplied by its host.

## Questions and requests

Contact [the maintainer](https://github.com/igry21917-creator) about access to or removal of hosted account data. Do not post personal information in public issues. Removing local files does not erase records held by online services.
