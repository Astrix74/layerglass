//! Checks for legacy keys only where OpenClaw registers tool policies by sender.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/doctor/shared/legacy-tools-by-sender.ts#L16-L83>
use super::{Path, at, members};
use serde_json::Value;

/// Uses the official channel table to visit the same policy locations under channels and accounts.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/bundled-channel-config-metadata.generated.ts>
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    check_map(&data["tools"], &["tools"], found);
    check_map(
        &data["agents"]["defaults"]["tools"],
        &["agents", "defaults", "tools"],
        found,
    );
    for (id, agent) in members(data, "/agents/entries") {
        check_map(&agent["tools"], &["agents", "entries", id, "tools"], found);
    }
    for (channel, config) in members(data, "/channels") {
        let groups: &[&str] = match channel.as_str() {
            "discord" => &["guilds"],
            "msteams" => &["teams"],
            "slack" => &["channels"],
            "telegram" => &["groups", "direct"],
            "imessage" | "irc" | "qa-channel" | "signal" | "whatsapp" => &["groups"],
            _ => continue,
        };
        channel_maps(config, &["channels", channel], groups, found);
        for (id, account) in members(config, "/accounts") {
            channel_maps(
                account,
                &["channels", channel, "accounts", id],
                groups,
                found,
            );
        }
    }
}

/// Discord and Teams also allow policies on subchannels within groups.
fn channel_maps(config: &Value, path: &[&str], groups: &[&str], found: &mut Vec<Path>) {
    for &group in groups {
        for (id, entry) in members(&config[group], "") {
            let prefix = [path, &[group, id]].concat();
            check_map(entry, &prefix, found);
            if matches!(group, "guilds" | "teams") {
                for (name, subchannel) in members(entry, "/channels") {
                    check_map(
                        subchannel,
                        &[&prefix[..], &["channels", name]].concat(),
                        found,
                    );
                }
            }
        }
    }
}

/// Every sender key except the wildcard must start with a recognized type prefix.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/types.tools.ts#L71-L89>
fn check_map(parent: &Value, path: &[&str], found: &mut Vec<Path>) {
    for (key, _) in members(parent, "/toolsBySender") {
        let text = key.trim();
        let typed = text.split_once(':').is_some_and(|(kind, _)| {
            ["channel", "id", "e164", "username", "name"]
                .iter()
                .any(|prefix| kind.eq_ignore_ascii_case(prefix))
        });
        if text != "*" && !typed {
            found.push(at(&[path, &["toolsBySender", key]].concat()));
        }
    }
}
