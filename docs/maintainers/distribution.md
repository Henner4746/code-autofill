# Distribution channels for the Android app

This page is for maintainers. It compares the channels through which the
Android app `click.henrik.codeautofill` can be distributed, what each one
requires, and how likely an SMS-reading app is to be accepted. The Chrome
extension and the companion are released on GitHub only.

Last reviewed: **2026-12-03** (app 1.0.0: minSdk 30, targetSdk 36, MIT, no
Google Play Services, no trackers). Since 1.2.0 the app also reads Gmail and
Outlook.com after an optional sign-in, which affects the F-Droid anti-feature
assessment below. Store title: `Codehop: 2FA Code Autofill`.

> [!IMPORTANT]
> This is a decision aid, not legal advice. Nothing listed here has been
> submitted, and no store account has been created or paid for. Statements
> based on old, conflicting or forum-only sources are marked **(unverified)**.

How a release is built and verified: [releasing.md](releasing.md).

## Summary

1. **Now (free, high chance):** GitHub Releases with a signed APK, an
   Obtainium link in the README, then **F-Droid** (details in
   [`store/fdroid/SUBMIT.md`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/SUBMIT.md)).
2. **Plan for soon:** register the package and the signing key with Google's
   **Android developer verification**. It is not enforced in Germany in 2026,
   but Google plans worldwide enforcement from **2027**. Unregistered apps will
   then need the "advanced flow" (developer mode plus a 24-hour wait) or `adb`.
3. **Google Play only with a clear plan:** USD 25, 12 testers for 14 days, and
   a real rejection risk for `RECEIVE_SMS`. The most promising exception is
   "cross-device synchronization of SMS". A realistic path is a **Play variant
   without the SMS permission** that only handles mail codes.
4. **IzzyOnDroid: rejection likely.** Its inclusion policy rejects apps whose
   code was written wholly or partly with generative AI, and this project
   discloses AI-assisted development in its commit history.
5. **Skip:** Amazon (Android Appstore discontinued in 2025), Samsung Galaxy
   Store (Android apps apparently require a company seller with a D-U-N-S
   number, unverified), Huawei AppGallery, APKPure, Aptoide. Uptodown and
   Accrescent at most later.

## Decision table

| Channel | Cost | Maintainer tasks | Acceptance chance for an SMS app | Effort | Decision |
|---|---|---|---|---|---|
| **GitHub Releases** | none | Push a tag; the [release workflow](releasing.md) builds the draft | No review | about 0.5 h per release | **Go** |
| **Obtainium** | none | Nothing to submit; badge and link in the README | No review | about 0.5 h | **Go** |
| **F-Droid** (main repository) | none | GitLab account, merge request to `fdroiddata`, answer reviewer questions | **High.** SMS is no exclusion criterion; FOSS without trackers fits | 2 to 6 h, then weeks to months; realistic from about March 2027 because of the three-month rule | **Go** (prepare now, submit from about March 2027) |
| **Android developer verification** (not a store, affects all channels) | USD 25 (full distribution) or free (limited, max. 50 devices) | Android Developer Console account, ID document, register package and key | Identity check only | 1 to 2 h plus a few days of review | **Later**, before global enforcement in 2027 |
| **Google Play** | USD 25 once | Account, ID, device check, 12 testers for 14 days, declarations (SMS, foreground service, data safety, DSA trader status), demo videos | **Uncertain, low to medium** with `RECEIVE_SMS`; **medium to high** without SMS | 15 to 30 h plus at least 3 to 4 weeks | **Later**, preferably as a variant without SMS |
| **IzzyOnDroid** | none | Issue on Codeberg | **Low** because of the generative-AI rule; technically a fit | 1 to 2 h | **Skip** while the rule applies |
| **Accrescent** | none | Ask for access at contact@accrescent.app; split APKs from the AAB | Unclear; registration by allowlist | 3 to 6 h | **Later** |
| **Uptodown** | none | Uptodown Developers Console account, upload the APK | Probably, but undocumented | 1 to 2 h | **Later** (optional, little reach) |
| **Samsung Galaxy Store** | no fee | Samsung account, commercial seller status; probably a company with D-U-N-S for Android apps **(unverified)** | Unclear; no published SMS policy found; reviewers can hardly test without the companion | high | **Skip** |
| **Huawei AppGallery** | probably free **(unverified)** | Huawei ID, identity verification, review | Unclear; "apps with incomplete functions may be rejected" | medium to high | **Skip** |
| **Amazon Appstore** | n/a | n/a | Not possible: the Android Appstore closed on 2025-08-20; Fire devices have no SMS | n/a | **Skip** |
| **Aptoide (Aptoide Connect)** | possibly USD 69 per year for manual submission **(unverified)** | Account, form | Unclear | medium | **Skip** |
| **APKPure** | unknown | No official developer portal found | Unclear | unknown | **Skip** |

## Android developer verification

This program affects **every** channel, including GitHub and F-Droid.

**Timeline according to Google** [1][2][3]:

- **August 2026:** developer APIs, limited-distribution accounts and the
  "advanced flow" for power users launched.
- **2026-09-30:** enforcement only in **Brazil, Indonesia, Singapore and
  Thailand**, and only for installs from participating stores: Google Play,
  HONOR App Market, OPPO App Market, Samsung Galaxy Store, Transsion Palm
  Store, vivo V-Appstore, Xiaomi GetApps [2].
- **2027 and later:** expansion to **all apps on certified devices worldwide**
  (Android 8 and later). Google gives no date for Germany.
- Sideloading and stores outside that list (F-Droid, GitHub) are not affected
  yet, according to the FAQ of 2026-07-15 [3].

**What this means for users once enforcement is global:**

| Path | Consequence |
|---|---|
| Package and key registered (full distribution) | Installation as today |
| Limited distribution (free, no ID) | Up to 50 devices, by invitation only. Unsuitable for a public app |
| Not registered | Users set up the **advanced flow** once: developer mode, a "are you being pressured?" prompt, a restart, a **24-hour wait**, biometric confirmation, then "Install anyway". Updates of unregistered apps fail once the advanced flow is turned off again [3] |
| `adb install` | Always works without registration [3] |

**Checklist (maintainer only):**

- [ ] Decide: a Play developer account (registration then runs through the
      Play Console without a second fee [3]; Google says Play registers 99 % of
      Play apps automatically [1]) **or** an Android Developer Console account
      (USD 25, government ID, e-mail and phone verified by one-time code) [3][4].
- [ ] Register the package name `click.henrik.codeautofill` with the
      **SHA-256 fingerprint of the release key** [5].
- [ ] If F-Droid signs with **its own key**, register that fingerprint from
      the F-Droid APK too [5]. With **reproducible builds**, F-Droid ships the
      developer signature and one key is enough.
- [ ] **Keep the release key safe** with an offline backup. Google: a lost
      signing key means the packages cannot be registered [3].

F-Droid publicly opposes the program (open letter of 2026-02-24 [6]). Reports
about an "F-Droid 2.0" client come from secondary sources **(unverified)** [7].

## Channel notes

### GitHub Releases: go

- [x] Tag `v1.0.0` and a GitHub release with the **signed** APK
      `code-autofill-1.0.0.apk` (published 2026-12-03).
- [x] From 1.2.0 the [release workflow](releasing.md) builds
      `codehop-<version>.apk` and the extension ZIP (from 2.0.0 also
      `codehop-companion.exe` instead of a companion ZIP),
      `SHA256SUMS.txt` and build provenance attestations, and checks the
      signing certificate against the key pinned for F-Droid. Additional files
      in the release are fine as long as there is exactly **one** `.apk`;
      Obtainium and IzzyOnDroid rely on that.
- [ ] State the certificate fingerprint in the release notes.
- [x] Explain in the README that from Android 13 or 15, an app **installed
      through a browser** may get the SMS permission only after
      **"Allow restricted settings"** (app info, three-dot menu); see the note
      under *Phone only* in the README and [setup-android.md](../setup-android.md#restricted-setting-sideloaded-apps-on-android-13-and-15).
      Which install paths are affected varies by Android version and vendor
      **(unverified)** [8].

### Obtainium: go (nothing to submit)

Obtainium installs updates straight from GitHub releases.

- [ ] Copy the badge `assets/graphics/badge_obtainium.png` from the Obtainium
      repository **into this repository**; the wiki advises against hotlinking
      it from `raw.githubusercontent.com`. Display size about 161×48 [9].
- [ ] README link:
      `https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/Henner4746/code-autofill`.
      A bare `obtainium://` link does nothing when Obtainium is not installed;
      the redirect page offers the download instead [9]. The wiki shows the
      redirect with `obtainium://app/…`; test once on a phone that `add/` works.

### F-Droid: go

Full procedure: [`store/fdroid/SUBMIT.md`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/SUBMIT.md);
metadata draft: [`store/fdroid/click.henrik.codeautofill.yml`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/click.henrik.codeautofill.yml).

- Requirements: a FLOSS license (MIT), a build from source with a FOSS-only
  toolchain, no proprietary trackers or analytics, no downloaded binaries
  without consent [10]. The app uses `androidx.autofill`, `androidx.browser`
  and AppAuth (Apache-2.0).
- SMS access and cleartext HTTP are **not** exclusion criteria; anti-features
  are only warnings [10]. Since 1.2.0 the app reads Gmail and Microsoft Graph
  after an optional sign-in, so `NonFreeNet` is likely; the metadata draft
  already declares it (reviewer's discretion).
- **Generative AI:** F-Droid has no prohibition. A draft policy (issue #699)
  neither endorses nor forbids it and recommends disclosure. Whether the draft
  was adopted is **unclear** [11].
- **Build tools:** AGP 9.4.1 and Gradle 9.6.0 are recent but supported
  according to `gradlew-fdroid` and F-Droid's Gradle checksum log. A real build
  on the F-Droid build server is still pending.
- **Reproducible builds:** `Binaries:` points to `codehop-%v.apk` in the
  release `v%v`; the 1.0.0 build overrides it with its own `binary:` URL.
  F-Droid publishes a version only if its own build matches that APK.
- **Three-month rule:** the inclusion policy (quality, item 6) expects at
  least three months of public development. The repository has been public
  since 2026-12-03, so a merge request is realistic from about March 2027.
- Maintainer tasks: GitLab account, merge request to `fdroid/fdroiddata`,
  answering reviewer questions. Effort 2 to 6 h, then often weeks to months.

### Google Play: later, preferably without SMS

**Account and cost** [4][12]

- [ ] Personal developer account: **USD 25 once**, ID and personal data;
      review takes about three working days.
- [ ] Confirm access to an Android device through the Play Console app.
- [ ] **Closed test:** accounts created after 2023-11-13 need **at least
      12 testers opted in for 14 consecutive days**, and 12 testers still opted
      in when applying for production [12]. Reports say the counter can stall
      when testers leave **(unverified)**. Testers need a working setup to use
      the app meaningfully.
- [ ] **DSA trader status (EU):** the declaration is due by **2027-02-01**.
      Traders have their contact details shown publicly. Whether a free hobby
      app is a non-trader is the developer's own decision (not legal advice) [13].
- [ ] Privacy policy URL and the **data safety** section. SMS content may
      leave the device (to the user's own PC); how Google classifies
      self-hosted destinations needs checking **(unverified)**.
- [ ] Upload as **AAB**. Choose **Play App Signing with an existing key** so
      that Play, GitHub and F-Droid builds share one signature and updates work
      across channels.

**Target API** [14]

- Since **2026-08-31**, new apps and updates must target **API 36**; the app
  does. The extension period ended on 2026-11-01.
- **Conflict ahead:** the next level usually arrives each August, probably
  **API 37 in August 2027** (no official date yet). With targetSdk 37,
  Android 17 holds back OTP SMS, which is why the app targets 36 [15]. On Play
  this becomes a problem from about autumn 2027; F-Droid and GitHub are not
  affected.

**SMS permission (`RECEIVE_SMS`), the critical point** [16][17]

- Apps that are not the default SMS handler get SMS permissions **only through
  an exception**, requested with the **Permissions Declaration Form** and
  reviewed case by case.
- Fitting exceptions in the policy:
  - **"Cross-device synchronization or transfer of SMS or calls"**, for
    example phone to laptop. `RECEIVE_SMS` is explicitly allowed.
  - **"Connected device companion apps"**.
- **Explicitly not allowed:**
  - "Account or device authentication via broad access to SMS". Google points
    to SMS Retriever, SMS User Consent and the Digital Credentials API, which
    only cover an app's **own** codes, not codes of other services.
  - "SMS or phone notification enhancement" by apps that are not the default
    handler.
- **Assessment:** the app is presented as "2FA code autofill". A reviewer may
  classify that as OTP or authentication use, or as notification enhancement,
  both of which are rejected. Approval is plausible only if the **main
  function is genuinely and visibly** forwarding incoming SMS to the user's own
  PC, and the description, declaration and demo video say exactly that. It
  must be **true**; false statements can cost the account.
- Precedent: KDE Connect (a PC companion with SMS) was removed from Play in
  2019 and reinstated after the declarations [18]. That was a large, well-known
  project; it is no guarantee for a single developer.
- **Reviewer problem:** without a running companion on a PC, a reviewer cannot
  test the SMS path. A detailed guide and a video of the complete flow are
  needed, or the app risks rejection as "not reproducible".

**Foreground service `specialUse`** [19][20]

- Reviewed. Per type, the Play Console asks for a description, the impact of
  interruption, **a demo video link**, and a use case. Google allows
  `specialUse` only "in limited cases". The justification would be a
  long-poll connection to the user's own PC without Google push services:
  plausible, not certain.

**`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`**

- Play allows it only for certain core use cases **(unverified; no current
  list found)**. A Play variant should drop the permission and only link to
  the battery settings (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`, no
  permission needed).

**Suggested Play strategy (if at all):**

1. A **"play" variant without `RECEIVE_SMS`** and without the battery
   permission: mail codes, clipboard and autofill only. The SMS declaration
   disappears; only the foreground-service review remains.
2. The full version with SMS through F-Droid and GitHub.
3. Only then, if wanted, request the cross-device-sync SMS exception.

The build flavor this needs is not implemented. Effort: 15 to 30 h (forms,
videos, graphics, testers) plus at least 3 to 4 weeks. Cost: USD 25.

### IzzyOnDroid: skip while the AI rule applies

- Technically a fit: FOSS, APK from GitHub releases under about 30 MB, signed
  with the release key, fastlane metadata with icon and screenshots; a network
  security config is present [21].
- **However,** the inclusion policy rejects apps "created wholly or partly
  with generative AI tools" ("vibe-coded apps will be rejected"); only
  documentation may contain LLM text, and a lack of transparency can itself
  lead to rejection [21]. This project discloses AI assistance in its commit
  trailers. A submission would have to say so openly and should expect a
  rejection.
- Submission (if attempted): an issue at
  https://codeberg.org/IzzyOnDroid/repodata/issues [22].

### Accrescent: later

- Registration **for allowlisted developers only**; request access at
  contact@accrescent.app. Sign-in through GitHub only [23].
- No single APK: Accrescent accepts **split APKs** (from the AAB with
  bundletool 1.11.4 or later), signed by the developer [23][24].
- Accrescent keeps accepting apps without Google's developer verification
  (blog post of 2025-11-25) [24].
- Audience: mainly GrapheneOS users, small but well matched. Whether SMS apps
  are accepted is **unclear**.

### Uptodown: later (optional)

- Free through the Uptodown Developers Console, according to Uptodown [25].
  The submission process and permission review rules were **not** found.
- Little benefit: reach is mostly Spain and Latin America, and the store has
  no particular standing with privacy-minded users.

### Samsung Galaxy Store: skip

- No registration or annual fee [26].
- According to the Samsung forum, Android apps (other than themes) require
  **corporate commercial seller** status with a **D-U-N-S number**, without
  exceptions. The posts date from 2022 to 2024 and are not confirmed for 2026
  **(unverified)** [27].
- The guidelines require a privacy policy, no more permissions than needed,
  and test access for reviewers; trial and beta versions are prohibited. No
  SMS-specific rules were found [28].
- The Galaxy Store is a participating store in developer verification, so
  Google registration would be needed anyway [2].

### Huawei AppGallery: skip

- Individual developers with identity verification are possible; free
  according to a secondary source **(unverified)** [29].
- The review guidelines have no SMS rules but state that apps "with
  incomplete functions" may be rejected [30]; without the companion the app
  can look incomplete.
- Current Huawei devices with HarmonyOS NEXT no longer run Android APKs
  **(unverified)**. Reach in Germany is small.

### Amazon Appstore: skip

- Amazon discontinued the Appstore on Android devices on **2025-08-20**; new
  Android apps could no longer be submitted from February 2025. Only Fire
  tablets and Fire TV remain [31], and they have no SMS.

### Aptoide: skip

- Runs through **Aptoide Connect** (formerly Catappult). Apps not on Google
  Play can be submitted manually by form, reportedly for **USD 69 per year
  (unverified)** [32].
- Mixed reputation with privacy-minded users; little benefit.

### APKPure: skip

- No official, documented developer portal was found. APKPure mostly mirrors
  Play apps. If an unofficial mirror appears, the signing certificate is
  documented in the release (see GitHub Releases).

### Registered app stores

Google started a program for alternative **store operators** that costs
USD 10,000 per year and requires MASA certification [33]. It does not concern
app developers, but may explain why some stores will offer more convenient
installs (one-tap installs, background updates).

## Repository prerequisites for any submission

- [x] Icon (512×512), feature graphic (1024×500) and four screenshots
      (1080×1920) each for `de-DE` and `en-US` in
      `fastlane/metadata/android/*/images/`. The app is available in English
      and German since 1.0.0. The launcher icon and the store icon are based on
      `assets/logo.svg`. Open: the screenshots are rendered mockups, not real
      screen captures.
- [ ] Privacy policy at a stable URL, required by Play, Samsung and Huawei.
      The text is ready in [privacy.md](../privacy.md); it gets a stable URL
      once GitHub Pages is enabled for `docs/`.
- [ ] A short demo video of the complete flow (SMS arrives, the code appears
      on the PC and in the keyboard), required by the Play declarations for SMS
      and the foreground service.
- [ ] Release key backed up offline, SHA-256 fingerprint recorded.

## Open questions

- When developer verification applies **in Germany**: Google says only
  "2027 and beyond".
- Whether Google grants the cross-device-sync SMS exception to a single
  developer with an OTP focus: no recent approval report was found, only the
  KDE Connect case from 2019.
- Date of the Play requirement for API 37: not official, expected August 2027.
- Samsung: the D-U-N-S requirement is documented only in older forum posts.
- Aptoide pricing, the Uptodown process and an APKPure portal: not confirmed
  by official sources.
- F-Droid's AI policy is a draft; IzzyOnDroid's rule carries no date on the page.

## Sources

1. Android developer verification (overview, timeline): https://developer.android.com/developer-verification
2. Developer verification guides (participating stores, countries, limited distribution): https://developer.android.com/developer-verification/guides
3. Developer verification FAQ (fee, adb, advanced flow, 24 h; as of 2026-11-30): https://developer.android.com/developer-verification/guides/faq
4. Play Console Help, creating an account, identity verification, USD 25: https://support.google.com/googleplay/android-developer/answer/9198012?hl=en
5. Registering open-source apps (keys from repositories such as F-Droid): https://developer.android.com/developer-verification/guides/open-source-app-registration
6. F-Droid, Open Letter Opposing Android Developer Verification (2026-02-24): https://f-droid.org/2026/02/24/open-letter-opposing-developer-verification.html
7. Secondary source on F-Droid 2.0: https://pinggy.io/blog/f_droid_2_0_android_developer_verification/
8. Android 15 restricted settings (Android Authority): https://androidauthority.com/android-15-restricted-settings-sideloading-3481098
9. Obtainium wiki, deep links and badge: https://wiki.obtainium.imranr.dev/deep_links and https://github.com/ImranR98/Obtainium
10. F-Droid Inclusion Policy: https://f-droid.org/docs/Inclusion_Policy/
11. F-Droid interim policy on use of generative AI (draft): https://gitlab.com/fdroid/admin/-/issues/699
12. Play Console, testing requirements for new personal accounts: https://support.google.com/googleplay/android-developer/answer/14151465?hl=en
13. Play Console, trader status (DSA), deadline 2027-02-01: https://support.google.com/googleplay/android-developer/answer/17594752?hl=en
14. Google Play target API requirements: https://support.google.com/googleplay/android-developer/answer/11926878?hl=en and https://developer.android.com/google/play/requirements/target-sdk
15. KDE bug on Android 17 and READ_RESTRICTED_MESSAGES (context for held-back OTP SMS): https://bugs.kde.org/show_bug.cgi?id=523424
16. Play policy on SMS and Call Log permissions (exceptions, invalid uses): https://support.google.com/googleplay/android-developer/answer/9047303?hl=en
17. Play Console, use of SMS or Call Log permission groups: https://support.google.com/googleplay/android-developer/answer/10208820?hl=en
18. KDE Connect back on Google Play with SMS (2019): https://www.omgubuntu.co.uk/2019/03/hurrah-kde-connect-is-back-on-the-google-play-store
19. Play Console, declaring foreground service types: https://support.google.com/googleplay/android-developer/answer/13392821?hl=en
20. Play policy preview 2026 (including specialUse): https://support.google.com/googleplay/android-developer/answer/16965181?hl=en
21. IzzyOnDroid App Inclusion Policy (including the AI rule): https://izzyondroid.org/docs/general/AppInclusionPolicy/
22. IzzyOnDroid, new app inclusions: https://izzyondroid.org/contributing/NewAppInclusions/
23. Accrescent documentation (allowlist, split APKs): https://accrescent.app/docs/print.html
24. Accrescent blog on developer verification (2025-11-25): https://accrescent.app/blog/posts/android-developer-verification/
25. Uptodown CEO interview (free for developers): https://www.pocketgamer.biz/interview/81711/uptodown-ceo-luis-hernndez-on-the-rise-of-alternative-app-stores/
26. Samsung Galaxy Store, preparation and FAQ: https://developer.samsung.com/galaxy-store/prepare.html
27. Samsung forum, "Change to Seller Registration Requirements": https://forum.developer.samsung.com/t/change-to-seller-registration-requirements/22583?page=4
28. Samsung App Distribution Guide: https://developer.samsung.com/galaxy/distribute/distribution-guide
29. Huawei developer registration and verification: https://developer.huawei.com/consumer/en/doc/start/10104
30. Huawei AppGallery review guidelines: https://developer.huawei.com/consumer/en/doc/app/50104-03
31. Amazon Developer Blog, end of the Appstore on Android devices: https://developer.amazon.com/apps-and-games/blogs/2025/02/upcoming-changes-to-amazon-appstore-for-android-devices-and-coins-program
32. Aptoide Connect, app submission: https://docs.catappult.io/docs/app-submission-overview
33. Registered App Stores (for store operators): https://developer.android.com/registered-app-stores/enroll
