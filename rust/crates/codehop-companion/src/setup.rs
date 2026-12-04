//! `codehop-companion setup [tokens|gmail|outlook|phone]` (port of companion/src/setup.js).

use std::io::{BufRead, Write};

use serde_json::{Map, Value};

use crate::config::{self, Config};
use crate::names::{APP_NAME, FIREWALL_RULE, LEGACY_FIREWALL_RULE, is_client_id};
use crate::sources::msauth::{self, AUTHORITY, DpapiCache};
use crate::sources::net;
use crate::t;

fn ask(q: &str) -> String {
    print!("{q}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

fn ask_hidden(q: &str) -> String {
    match rpassword::prompt_password(q) {
        Ok(s) => s.trim().to_string(),
        Err(_) => ask(q),
    }
}

fn yes(q: &str, default: bool) -> bool {
    let a = ask(&format!(
        "{q} {} ",
        t!(if default {
            "prompt.yesNoDefaultYes"
        } else {
            "prompt.yesNoDefaultNo"
        })
    ))
    .to_lowercase();
    if a.is_empty() {
        default
    } else {
        a.starts_with('j') || a.starts_with('y')
    }
}

fn tokens(cfg: &Config) {
    println!("\n{}", t!("setup.tokens.title"));
    println!("{}", t!("setup.tokens.extensionToken"));
    println!("  {}", cfg.extension_token());
    println!("{}", t!("setup.tokens.port", port = cfg.port_text()));
}

fn current(v: &str) -> String {
    if v.is_empty() {
        String::new()
    } else {
        format!(" [{v}]")
    }
}

async fn gmail(cfg: &mut Config) {
    println!("\n{}", t!("setup.gmail.title"));
    println!("{}", t!("setup.gmail.needAppPassword"));
    println!("{}", t!("setup.gmail.appPasswordLink"));
    let mut user = ask(&t!(
        "setup.gmail.address",
        current = current(&cfg.gmail_user())
    ));
    if user.is_empty() {
        user = cfg.gmail_user();
    }
    if user.is_empty() {
        return println!("{}", t!("common.skipped"));
    }
    let pw = ask_hidden(&t!("setup.gmail.password"));
    if pw.is_empty() {
        return println!("{}", t!("common.skipped"));
    }
    let pw: String = pw.split_whitespace().collect();
    let mut patch = Map::new();
    patch.insert("gmailAppPassword".into(), Value::String(pw.clone()));
    if let Err(e) = crate::secrets::write_secrets(patch) {
        return println!("{}", t!("setup.gmail.failed", message = e));
    }
    cfg.set_gmail(&user);
    if let Err(e) = config::save(cfg) {
        return println!("{}", t!("setup.gmail.failed", message = e));
    }

    // Test the connection
    let test = async {
        let stream = net::connect_tls("imap.gmail.com", 993).await?;
        let mut c = crate::imap::client::Client::connect(stream).await?;
        c.login(&user, &pw).await?;
        let boxes = c.list().await?;
        let find = |su: &str| {
            boxes
                .iter()
                .find(|b| b.special_use().is_some_and(|s| s.eq_ignore_ascii_case(su)))
                .map(|b| b.name.clone())
        };
        let (all, junk) = (find("\\All"), find("\\Junk"));
        c.logout().await;
        Ok::<_, crate::imap::client::ImapError>((all, junk))
    };
    match test.await {
        Ok((all, junk)) => {
            let missing = t!("common.missing");
            println!(
                "{}",
                t!(
                    "setup.gmail.ok",
                    all = all.clone().unwrap_or_else(|| missing.clone()),
                    spam = junk.clone().unwrap_or(missing)
                )
            );
            if all.is_none() || junk.is_none() {
                println!("{}", t!("setup.gmail.showInImap"));
            }
        }
        Err(e) => println!("{}", t!("setup.gmail.failed", message = e)),
    }
}

async fn outlook(cfg: &mut Config) {
    println!("\n{}", t!("setup.outlook.title"));
    for step in [
        "intro", "step1", "step1a", "step1b", "step2", "step2a", "step2b", "step3", "step4",
        "step5",
    ] {
        println!("{}", t!(&format!("setup.outlook.{step}")));
    }
    let mut id = ask(&t!(
        "setup.outlook.clientId",
        current = current(&cfg.outlook_client_id())
    ));
    if id.is_empty() {
        id = cfg.outlook_client_id();
    }
    if id.is_empty() {
        return println!("{}", t!("common.skipped"));
    }
    if !is_client_id(&id) {
        return println!("{}", t!("setup.outlook.badClientId"));
    }
    cfg.set_outlook(&id);
    if let Err(e) = config::save(cfg) {
        return println!("{}", t!("setup.outlook.failed", message = e));
    }
    println!("{}", t!("setup.outlook.signIn"));
    let open = |url: &str| {
        println!("\n{url}\n");
        msauth::open_browser(url);
    };
    match msauth::login_interactive(&id, AUTHORITY, &DpapiCache, &open).await {
        Ok(user) => println!("{}", t!("setup.outlook.ok", user = user)),
        Err(e) => {
            println!("{}", t!("setup.outlook.failed", message = e));
            if e.message.contains("AADSTS9002331") {
                println!("{}", t!("setup.outlook.hintPersonal"));
            }
            if e.message.contains("AADSTS7000218")
                || e.message.to_lowercase().contains("public client")
            {
                println!("{}", t!("setup.outlook.hintPublicClient"));
            }
        }
    }
}

/// IPv4 addresses of this PC that the phone can reach and the app accepts, best first.
pub fn candidate_addresses() -> Vec<codehop_core::pairing::Candidate> {
    let interfaces: Vec<codehop_core::pairing::Interface> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| codehop_core::pairing::Interface {
            ipv4: i.ip().is_ipv4(),
            internal: i.is_loopback(),
            address: i.ip().to_string(),
            name: i.name,
        })
        .collect();
    codehop_core::pairing::candidate_addresses(&interfaces)
}

fn adb_devices() -> Vec<String> {
    let Ok(out) = std::process::Command::new("adb").arg("devices").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .skip(1)
        .filter_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            (p.get(1) == Some(&"device")).then(|| p[0].to_string())
        })
        .collect()
}

fn phone(cfg: &mut Config) {
    println!("\n{}", t!("setup.phone.title"));
    // Only addresses the app's pairing allowlist accepts (private LAN, Tailscale 100.64/10)
    let ips = candidate_addresses();
    if ips.is_empty() {
        return println!("{}", t!("setup.phone.noAddress"));
    }
    for (i, x) in ips.iter().enumerate() {
        println!("  {}. {}  ({})", i + 1, x.ip, x.name);
    }
    let mut ip = ips[0].ip.clone();
    if ips.len() > 1 {
        let n: usize = ask(&t!("setup.phone.whichAddress")).parse().unwrap_or(1);
        if let Some(x) = n.checked_sub(1).and_then(|i| ips.get(i)) {
            ip = x.ip.clone();
        }
    }
    let port: i64 = cfg.port_text().parse().unwrap_or(-1);
    let Ok(pairing) = codehop_core::pairing::pairing_link(&ip, port, &cfg.phone_token()) else {
        return println!(
            "{}",
            t!(
                "setup.phone.badPairing",
                url = format!("http://{ip}:{}", cfg.port_text())
            )
        );
    };
    if cfg.host() == "127.0.0.1" {
        cfg.set_host("0.0.0.0");
        let _ = config::save(cfg);
    }
    println!("\n{}", t!("setup.phone.serverAddress", url = pairing.url));
    println!("{}", t!("setup.phone.token", token = cfg.phone_token()));

    let devs = adb_devices();
    if !devs.is_empty() && yes(&t!("setup.phone.usbFound", device = devs[0]), true) {
        let status = std::process::Command::new("adb")
            .args([
                "-s",
                &devs[0],
                "shell",
                "am",
                "start",
                "-a",
                "android.intent.action.VIEW",
                "-d",
            ])
            .arg(format!("'{}'", pairing.link))
            .status();
        match status {
            Ok(s) if s.success() => println!("{}", t!("setup.phone.paired")),
            Ok(s) => println!("{}", t!("setup.phone.adbFailed", message = s)),
            Err(e) => println!("{}", t!("setup.phone.adbFailed", message = e)),
        }
    } else {
        println!("{}", t!("setup.phone.manual"));
    }

    println!("\n{}", t!("setup.phone.firewall"));
    println!("{}", t!("setup.phone.adminShell"));
    println!(
        "  New-NetFirewallRule -DisplayName \"{FIREWALL_RULE}\" -Direction Inbound -Protocol TCP -LocalPort {} -Profile Private -Action Allow",
        cfg.port_text()
    );
    println!(
        "{}",
        t!("setup.phone.legacyRule", rule = LEGACY_FIREWALL_RULE)
    );
}

/// Runs the setup; `what`: None for everything in turn, or one of tokens, gmail, outlook, phone.
pub async fn main(what: Option<&str>) -> i32 {
    let mut cfg = match config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}: {e}", config::config_path().display());
            return 1;
        }
    };
    println!("{}", t!("setup.title", app = APP_NAME));
    println!(
        "{}",
        t!("setup.config", path = config::config_path().display())
    );
    if what.is_none() || what == Some("tokens") {
        tokens(&cfg);
    }
    if what == Some("gmail")
        || (what.is_none() && yes(&format!("\n{}", t!("setup.askGmail")), true))
    {
        gmail(&mut cfg).await;
    }
    if what == Some("outlook")
        || (what.is_none() && yes(&format!("\n{}", t!("setup.askOutlook")), true))
    {
        outlook(&mut cfg).await;
    }
    if what == Some("phone")
        || (what.is_none() && yes(&format!("\n{}", t!("setup.askPhone")), true))
    {
        phone(&mut cfg);
    }
    println!("\n{}", t!("setup.done"));
    println!("{}", t!("setup.autoUpdate"));
    0
}

#[cfg(test)]
mod tests {
    /// Port of "candidateAddresses copes with the real machine": every address offered for pairing on this PC is
    /// one the app accepts. Reads the network interfaces only.
    #[test]
    fn candidate_addresses_of_this_machine_are_pairing_hosts() {
        for c in super::candidate_addresses() {
            assert!(codehop_core::pairing::is_pairing_host(&c.ip), "{}", c.ip);
        }
    }
}
