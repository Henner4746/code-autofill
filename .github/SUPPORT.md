# Support

Codehop (formerly Code Autofill) is maintained in spare time. Use the channel
that fits your request so it reaches the right place.

| Request | Where |
| --- | --- |
| Setup questions, usage, ideas | [GitHub Discussions](https://github.com/Henner4746/code-autofill/discussions) |
| Bugs and reproducible problems | [Issues](https://github.com/Henner4746/code-autofill/issues/new/choose), using the bug report template |
| A service whose codes are not matched | [Issues](https://github.com/Henner4746/code-autofill/issues/new?template=new_service.yml), using the new service template |
| Security vulnerabilities | [Private security advisory](https://github.com/Henner4746/code-autofill/security/advisories/new). Never in a public issue or discussion. See [SECURITY.md](../SECURITY.md). |

## Before you ask

- Check the setup guides in [`docs/`](../docs): [Android app](../docs/setup-android.md),
  [Chrome extension](../docs/setup-chrome.md), [Gmail](../docs/setup-gmail.md)
  and [Outlook](../docs/setup-outlook.md). Each has a troubleshooting section.
- If Google warns that the app is unverified, that is expected for now:
  Google's verification of the app is pending. See the note in the
  [README](../README.md#overview).
- Search existing issues and discussions.
- Note the versions involved: Android app, extension and companion version
  (`codehop-companion --version`), Android, Chrome, and for the companion
  Windows. Say whether you use direct sign-in or the companion.
- With the companion, run `codehop-companion doctor`. It checks the setup
  without changing anything and prints no tokens or passwords, so its output
  can be pasted into a question.
- On the phone, expand **Setup** and tap **Send test code** to see whether
  notifications and the keyboard strip work at all.

## What not to post

Do not include real one-time codes, tokens, app passwords, phone numbers or
email addresses. Replace them with placeholders such as `123456`,
`<token>` and `user@example.com`.
