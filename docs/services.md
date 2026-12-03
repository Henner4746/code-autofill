# Service table

> [!TIP]
> **Kurzfassung (DE):** Diese Tabelle ordnet jedem Dienst seine SMS-Absendernamen, Mail-Absenderdomains und Login-Domains zu. Ein Code wird **nur** auf einer Seite automatisch eingefügt und abgeschickt, deren Domain in der Spalte *Login domains* steht. Banken, Zahlungs- und Krypto-Dienste werden nie automatisch abgeschickt. Eigene Dienste oder Korrekturen kommen in `companion/services.local.json`.

Code Autofill needs to know **which service a code belongs to** before it will fill it anywhere. The service table answers three questions:

1. **Who sent it?** An SMS sender name (`Microsoft`, `PayPal`, …) or a mail sender domain (`accountprotection.microsoft.com`, …) is mapped to a service.
2. **Where is it valid?** Each service lists its *login domains*. A code is only auto-filled when the **top-level page** in the Chrome tab is one of these domains or a subdomain of one (`login.live.com` matches `live.com`).
3. **May it be submitted automatically?** Banking, payment and crypto services are flagged and only ever *offered*, never auto-submitted.

The source of truth is [`companion/src/services.json`](../companion/src/services.json). The tables below were generated from that file (78 services). See [How it works](how-it-works.md) for the full decision logic.

## How a message is matched to a service

| Source | Matching order |
|---|---|
| **Any** message ending in a WebOTP line (`@example.com #123456`) | The domain in that line wins. If it belongs to a known service, that service's login domains are added. |
| **SMS** | 1. Sender name: exact match after stripping case and punctuation (`Microsoft Konto` = `microsoftkonto`), then prefix match for names of 4+ characters. 2. Service keyword in the message text (earliest match wins). Pure numeric senders (short codes, phone numbers) never identify a service. |
| **Mail** | Registrable domain of the `From:` address, looked up in *Login domains* and *Mail sender domains*. The mail text is deliberately **not** used — only the authenticated sender domain counts. Unknown sender domains become their own login domain (mail from `bank.example` → valid on `*.bank.example`). Freemailers and bulk-mail platforms (`gmail.com`, `outlook.com`, `gmx.de`, `sendgrid.net`, `amazonses.com`, …) never identify a service. |

**Ambiguous SMS aliases are dropped.** If two services claim the same sender name (after normalization), that name is removed from *both* — the code still arrives, but only as a suggestion, instead of being attributed to the wrong service. The current table has no such collisions.

## Services

<sub>Login domains match the domain itself and all subdomains. Mail sender domains are compared by registrable domain (eTLD+1). The service *keywords* used for SMS text matching are in `services.json`.</sub>

### Platform accounts

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **Microsoft** <br><sub>`microsoft`</sub> | `Microsoft` `MSFT` `Microsoft Konto` `Microsoft Account` | `microsoft.com` `live.com` `microsoftonline.com` `outlook.com` `office.com` `xbox.com` `skype.com` `microsoft365.com` `azure.com` `bing.com` `msn.com` `hotmail.com` `windows.com` `minecraft.net` | `accountprotection.microsoft.com` `microsoft.com` `microsoftonline.com` | ✅ yes |
| **Google** <br><sub>`google`</sub> | `Google` `Google Konto` | `google.com` `google.de` `youtube.com` `gmail.com` `withgoogle.com` | `accounts.google.com` `google.com` | ✅ yes |
| **Apple** <br><sub>`apple`</sub> | `Apple` | `apple.com` `icloud.com` | `id.apple.com` `apple.com` `email.apple.com` | ✅ yes |
| **Amazon** <br><sub>`amazon`</sub> | `Amazon` | `amazon.de` `amazon.com` `amazon.co.uk` `amazon.fr` `amazon.it` `amazon.es` `amazon.nl` `amazon.at` `primevideo.com` `audible.de` `audible.com` | `amazon.de` `amazon.com` | ✅ yes |
| **AWS** <br><sub>`aws`</sub> | `AWS` | `aws.amazon.com` `amazonaws.com` `signin.aws` | `amazonaws.com` `verify.signin.aws` | ✅ yes |
| **Samsung** <br><sub>`samsung`</sub> | `Samsung` | `samsung.com` | `samsung.com` `samsungaccount.com` | ✅ yes |
| **Yahoo** <br><sub>`yahoo`</sub> | `Yahoo` | `yahoo.com` `yahoo.de` | `yahoo.com` `yahoo-inc.com` | ✅ yes |

### Social & messaging

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **Facebook/Instagram** <br><sub>`meta`</sub> | `Facebook` `FB` `Instagram` `Meta` | `facebook.com` `instagram.com` `meta.com` `messenger.com` `threads.net` `threads.com` | `facebookmail.com` `mail.instagram.com` `instagram.com` `meta.com` | ✅ yes |
| **WhatsApp** <br><sub>`whatsapp`</sub> | `WhatsApp` | `whatsapp.com` | `whatsapp.com` | ✅ yes |
| **X (Twitter)** <br><sub>`x`</sub> | `X` `Twitter` `40404`<sup>¹</sup> | `x.com` `twitter.com` | `x.com` `twitter.com` | ✅ yes |
| **TikTok** <br><sub>`tiktok`</sub> | `TikTok` | `tiktok.com` | `account.tiktok.com` `tiktok.com` | ✅ yes |
| **Snapchat** <br><sub>`snapchat`</sub> | `Snapchat` | `snapchat.com` | `snapchat.com` | ✅ yes |
| **Discord** <br><sub>`discord`</sub> | `Discord` | `discord.com` `discordapp.com` | `discord.com` | ✅ yes |
| **Telegram** <br><sub>`telegram`</sub> | `Telegram` | `telegram.org` `telegram.me` `t.me` | `telegram.org` | ✅ yes |
| **Signal** <br><sub>`signal`</sub> | `Signal` | `signal.org` | `signal.org` | ✅ yes |
| **LinkedIn** <br><sub>`linkedin`</sub> | `LinkedIn` | `linkedin.com` | `linkedin.com` | ✅ yes |
| **Reddit** <br><sub>`reddit`</sub> | `Reddit` | `reddit.com` | `reddit.com` `redditmail.com` | ✅ yes |

### Developer, cloud & productivity

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **GitHub** <br><sub>`github`</sub> | `GitHub` | `github.com` | `github.com` | ✅ yes |
| **GitLab** <br><sub>`gitlab`</sub> | `GitLab` | `gitlab.com` | `gitlab.com` `mg.gitlab.com` | ✅ yes |
| **Dropbox** <br><sub>`dropbox`</sub> | `Dropbox` | `dropbox.com` | `dropbox.com` `dropboxmail.com` | ✅ yes |
| **Adobe** <br><sub>`adobe`</sub> | `Adobe` | `adobe.com` | `adobe.com` `mail.adobe.com` | ✅ yes |
| **OpenAI** <br><sub>`openai`</sub> | `OpenAI` `ChatGPT` | `openai.com` `chatgpt.com` | `openai.com` `tm.openai.com` `email.openai.com` | ✅ yes |
| **Anthropic** <br><sub>`anthropic`</sub> | `Anthropic` `Claude` | `anthropic.com` `claude.ai` `claude.com` | `anthropic.com` `mail.anthropic.com` | ✅ yes |
| **Cloudflare** <br><sub>`cloudflare`</sub> | `Cloudflare` | `cloudflare.com` | `cloudflare.com` `notify.cloudflare.com` | ✅ yes |
| **Zoom** <br><sub>`zoom`</sub> | `Zoom` | `zoom.us` `zoom.com` | `zoom.us` | ✅ yes |
| **Slack** <br><sub>`slack`</sub> | `Slack` | `slack.com` | `slack.com` | ✅ yes |
| **Notion** <br><sub>`notion`</sub> | `Notion` | `notion.so` `notion.com` | `notion.so` `mail.notion.so` | ✅ yes |
| **Figma** <br><sub>`figma`</sub> | `Figma` | `figma.com` | `figma.com` | ✅ yes |
| **Vercel** <br><sub>`vercel`</sub> | `Vercel` | `vercel.com` | `vercel.com` | ✅ yes |
| **Hetzner** <br><sub>`hetzner`</sub> | `Hetzner` | `hetzner.com` `hetzner.de` `hetzner.cloud` | `hetzner.com` `hetzner.de` | ✅ yes |
| **IONOS** <br><sub>`ionos`</sub> | `IONOS` `1und1` | `ionos.de` `ionos.com` `1und1.de` | `ionos.de` `ionos.com` | ✅ yes |
| **STRATO** <br><sub>`strato`</sub> | `STRATO` | `strato.de` | `strato.de` | ✅ yes |

### Gaming & streaming

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **Steam** <br><sub>`steam`</sub> | `Steam` `Valve` | `steampowered.com` `steamcommunity.com` `steamgames.com` | `steampowered.com` | ✅ yes |
| **Epic Games** <br><sub>`epic`</sub> | `Epic Games` `EpicGames` | `epicgames.com` `unrealengine.com` `fortnite.com` | `epicgames.com` `acct.epicgames.com` | ✅ yes |
| **EA** <br><sub>`ea`</sub> | `EA` `ElectronicArts` | `ea.com` | `ea.com` | ✅ yes |
| **Ubisoft** <br><sub>`ubisoft`</sub> | `Ubisoft` | `ubisoft.com` `ubi.com` | `ubisoft.com` `ubi.com` | ✅ yes |
| **Battle.net** <br><sub>`battlenet`</sub> | `Blizzard` `Battle.net` | `battle.net` `blizzard.com` | `battle.net` `blizzard.com` | ✅ yes |
| **Riot Games** <br><sub>`riot`</sub> | `Riot` `RiotGames` | `riotgames.com` `leagueoflegends.com` | `riotgames.com` | ✅ yes |
| **PlayStation** <br><sub>`playstation`</sub> | `PlayStation` `Sony` | `playstation.com` `sonyentertainmentnetwork.com` `sony.com` | `playstation.com` `txn-email.playstation.com` | ✅ yes |
| **Nintendo** <br><sub>`nintendo`</sub> | `Nintendo` | `nintendo.com` `nintendo.net` `nintendo.de` | `nintendo.net` `accounts.nintendo.com` | ✅ yes |
| **Twitch** <br><sub>`twitch`</sub> | `Twitch` | `twitch.tv` | `twitch.tv` | ✅ yes |
| **Netflix** <br><sub>`netflix`</sub> | `Netflix` | `netflix.com` | `netflix.com` `account.netflix.com` | ✅ yes |
| **Spotify** <br><sub>`spotify`</sub> | `Spotify` | `spotify.com` | `spotify.com` | ✅ yes |
| **Disney+** <br><sub>`disney`</sub> | `Disney` `DisneyPlus` | `disneyplus.com` `disney.com` `go.com` | `disneyplus.com` `mail.disneyplus.com` | ✅ yes |

### Shopping, travel & mobility

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **eBay** <br><sub>`ebay`</sub> | `eBay` | `ebay.de` `ebay.com` `ebay.co.uk` `ebay.at` | `ebay.com` `ebay.de` | ✅ yes |
| **Kleinanzeigen** <br><sub>`kleinanzeigen`</sub> | `Kleinanzeig` `Kleinanzeigen` | `kleinanzeigen.de` | `kleinanzeigen.de` `mail.kleinanzeigen.de` | ✅ yes |
| **Vinted** <br><sub>`vinted`</sub> | `Vinted` | `vinted.de` `vinted.com` | `vinted.de` `vinted.com` | ✅ yes |
| **Zalando** <br><sub>`zalando`</sub> | `Zalando` | `zalando.de` `zalando.com` | `zalando.de` | ✅ yes |
| **OTTO** <br><sub>`otto`</sub> | `OTTO` | `otto.de` | `otto.de` | ✅ yes |
| **DHL** <br><sub>`dhl`</sub> | `DHL` `DeutschePost` | `dhl.de` `dhl.com` `deutschepost.de` | `dhl.de` `dhl.com` | ✅ yes |
| **Uber** <br><sub>`uber`</sub> | `Uber` | `uber.com` | `uber.com` | ✅ yes |
| **Bolt** <br><sub>`bolt`</sub> | `Bolt` | `bolt.eu` | `bolt.eu` | ✅ yes |
| **Airbnb** <br><sub>`airbnb`</sub> | `Airbnb` | `airbnb.com` `airbnb.de` | `airbnb.com` | ✅ yes |
| **Booking.com** <br><sub>`booking`</sub> | `Booking` `Bookingcom` | `booking.com` | `booking.com` `mailer.booking.com` | ✅ yes |
| **Deutsche Bahn** <br><sub>`deutschebahn`</sub> | `DB` `DBBahn` `DB Bahn` | `bahn.de` `bahn.com` `deutschebahn.com` | `bahn.de` `deutschebahn.com` | ✅ yes |

### Mail & telecom

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **Telekom** <br><sub>`telekom`</sub> | `Telekom` | `telekom.de` `t-online.de` | `telekom.de` `t-online.de` | ✅ yes |
| **Vodafone** <br><sub>`vodafone`</sub> | `Vodafone` | `vodafone.de` | `vodafone.de` `vodafone.com` | ✅ yes |
| **o2** <br><sub>`o2`</sub> | `o2` | `o2online.de` `o2.de` | `o2online.de` | ✅ yes |
| **GMX** <br><sub>`gmx`</sub> | `GMX` | `gmx.net` `gmx.de` | `gmx.net` | ✅ yes |
| **WEB.DE** <br><sub>`webde`</sub> | `WEB.DE` `WEBDE` | `web.de` | `web.de` | ✅ yes |
| **Proton** <br><sub>`proton`</sub> | `Proton` | `proton.me` `protonmail.com` | `proton.me` | ✅ yes |

### Government & identity

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **ELSTER** <br><sub>`elster`</sub> | `ELSTER` | `elster.de` | `elster.de` | ✅ yes |
| **IDnow** <br><sub>`idnow`</sub> | `IDnow` | `idnow.de` `idnow.io` | `idnow.de` | ✅ yes |

### Banking, payments & crypto — never auto-submitted

| Service | SMS sender names | Login domains (auto-fill allowed on these + subdomains) | Mail sender domains | Auto-submit |
|---|---|---|---|:---:|
| **PayPal** <br><sub>`paypal`</sub> | `PayPal` | `paypal.com` `paypal.de` `paypal.me` | `paypal.de` `paypal.com` `mail.paypal.de` | ❌ no |
| **Stripe** <br><sub>`stripe`</sub> | `Stripe` | `stripe.com` | `stripe.com` | ❌ no |
| **Binance** <br><sub>`binance`</sub> | `Binance` | `binance.com` | `binance.com` `mailer.binance.com` | ❌ no |
| **Coinbase** <br><sub>`coinbase`</sub> | `Coinbase` | `coinbase.com` | `coinbase.com` `info.coinbase.com` | ❌ no |
| **N26** <br><sub>`n26`</sub> | `N26` | `n26.com` | `n26.com` | ❌ no |
| **Revolut** <br><sub>`revolut`</sub> | `Revolut` | `revolut.com` | `revolut.com` | ❌ no |
| **Sparkasse** <br><sub>`sparkasse`</sub> | `Sparkasse` `S-pushTAN` | `sparkasse.de` | `sparkasse.de` | ❌ no |
| **Volksbank/Raiffeisenbank** <br><sub>`vrbank`</sub> | `VR-Bank` `VRBank` `Volksbank` `Raiffeisen` `VR SecureGo` | `vr.de` `volksbank.de` `vrbank.de` `atruvia.de` `fiduciagad.de` | `vr.de` `atruvia.de` | ❌ no |
| **ING** <br><sub>`ing`</sub> | `ING` `ING-DiBa` | `ing.de` | `ing.de` | ❌ no |
| **DKB** <br><sub>`dkb`</sub> | `DKB` | `dkb.de` | `dkb.de` | ❌ no |
| **comdirect** <br><sub>`comdirect`</sub> | `comdirect` | `comdirect.de` | `comdirect.de` | ❌ no |
| **Commerzbank** <br><sub>`commerzbank`</sub> | `Commerzbank` | `commerzbank.de` | `commerzbank.de` | ❌ no |
| **Deutsche Bank** <br><sub>`deutschebank`</sub> | `DeutscheBank` `Deutsche Bank` | `deutsche-bank.de` `db.com` | `deutsche-bank.de` `db.com` | ❌ no |
| **Trade Republic** <br><sub>`trade-republic`</sub> | `TradeRep` `Trade Republic` | `traderepublic.com` | `traderepublic.com` | ❌ no |
| **Klarna** <br><sub>`klarna`</sub> | `Klarna` | `klarna.com` `klarna.de` | `klarna.com` `klarna.de` | ❌ no |

<sub>¹ Numeric sender names are ignored by sender matching (numbers do not reliably identify a service). SMS from `40404` are still attributed to X when the text names the service.</sub>

## Why finance services are never auto-submitted

A code from your bank often does not *log you in* — it *authorizes a transfer*. Auto-submitting it on the wrong screen could approve a payment you did not intend. For the services marked ❌ above, Code Autofill still shows the code in the suggestion bar (highlighted when the page matches), but **you** press the button.

Independently of the table, any message that mentions TAN, payment, transfer or transaction wording (`TAN`, `mTAN`, `pushTAN`, `Überweisung`, `Zahlung`, `Transaktion`, `transaction`, `payment`, `Auftrag`, …) is never auto-submitted either — even from a service that is otherwise allowed.

The built-in finance list lives in `companion/src/services.js` (`FINANCE`). Entries in `services.json` or `services.local.json` can override it with an explicit `"noAuto": true` or `"noAuto": false`.

## Adding or overriding services: `services.local.json`

Create **`companion/services.local.json`** (next to `package.json`, not inside `src/`). It uses the same format as `services.json` and is loaded on startup **before** the built-in list. The file is optional; if it contains invalid JSON, a warning is logged and it is ignored.

- **New service:** give it a new `id`.
- **Override a built-in service:** reuse its `id` (e.g. `"id": "github"`). Your entry is found first for both domain and sender lookups.
- **Careful:** a sender name that appears in a local entry *and* in a built-in entry with a *different* `id` counts as ambiguous and is dropped from both (see above).

```json
[
  {
    "id": "mybank",
    "name": "Example Bank",
    "smsSenders": ["ExampleBank", "EXBANK"],
    "keywords": ["example bank"],
    "domains": ["examplebank.example"],
    "mailDomains": ["notify.examplebank.example"],
    "noAuto": true
  },
  {
    "id": "selfhosted",
    "name": "My Nextcloud",
    "smsSenders": ["Nextcloud"],
    "domains": ["cloud.example.org"],
    "mailDomains": ["example.org"]
  }
]
```

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Unique, lowercase identifier. |
| `name` | yes | Display name in the suggestion bar and popup. Also the default for `smsSenders` and `keywords`. |
| `smsSenders` | no | Alphanumeric SMS sender IDs. Case and punctuation are ignored. |
| `keywords` | no | Words that identify the service in SMS text (used when the sender is a number). |
| `domains` | yes | Login domains where the code may be filled. Use the registrable domain (`example.com`, not `login.example.com`) unless you deliberately want to restrict it to one subdomain. |
| `mailDomains` | no | Additional sender domains for codes sent by mail. |
| `noAuto` | no | `true` = never auto-submit (suggest only). Defaults to `true` for the built-in finance list, `false` otherwise. |

Restart the companion after editing (`npm start`, or end and restart the *Code Autofill* scheduled task).

> [!WARNING]
> Be conservative with `domains`. Every domain you list is a place where a code for that service will be filled automatically. Never add a shared hosting or redirect domain.

## Contributing a service

Pull requests to `services.json` are welcome. Please include:

- the exact SMS sender name(s) as they appear on your phone,
- the sender domain of the code mail (from the `From:` header — not the display name),
- every domain where the code is actually entered,
- whether the code can authorize payments (→ add it to the finance list).
