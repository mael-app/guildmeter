//! Event payloads, with the fields Discord sends and Guildmeter's client requires.

use serde_json::{Value, json};

pub const TEXT: u8 = 0;
pub const VOICE: u8 = 2;
pub const CATEGORY: u8 = 4;
pub const THREAD: u8 = 11;

const TIME: &str = "2026-01-01T00:00:00.000000+00:00";

pub fn user(id: u64, bot: bool) -> Value {
    json!({
        "id": id.to_string(), "username": format!("member{id}"), "discriminator": "0",
        "global_name": format!("Member {id}"), "avatar": "8342729096ea3675442027381ff50dfe",
        "bot": bot, "public_flags": 0,
    })
}

pub fn member(id: u64, bot: bool) -> Value {
    json!({
        "user": user(id, bot), "nick": null, "avatar": null, "roles": ["900000000000000001"],
        "joined_at": TIME, "premium_since": null, "deaf": false, "mute": false, "flags": 0,
        "pending": false, "communication_disabled_until": null,
    })
}

pub fn channel(guild: u64, id: u64, kind: u8, name: &str, parent: Option<u64>) -> Value {
    json!({
        "id": id.to_string(), "guild_id": guild.to_string(), "type": kind, "name": name,
        "position": 0, "permission_overwrites": [], "nsfw": false, "flags": 0,
        "parent_id": parent.map(|id| id.to_string()),
    })
}

/// A server with nobody in voice. Fill `threads`, `voice_states` or `members` as needed.
pub fn guild(id: u64, name: &str, channels: Vec<Value>) -> Value {
    json!({
        "id": id.to_string(), "name": name, "icon": null, "splash": null,
        "discovery_splash": null, "owner_id": "1", "afk_channel_id": null, "afk_timeout": 300,
        "verification_level": 1, "default_message_notifications": 1,
        "explicit_content_filter": 2, "roles": [], "emojis": [], "features": [],
        "mfa_level": 0, "application_id": null, "system_channel_id": null,
        "system_channel_flags": 0, "rules_channel_id": null, "premium_tier": 0,
        "preferred_locale": "en-US", "public_updates_channel_id": null, "nsfw_level": 0,
        "stickers": [], "premium_progress_bar_enabled": false, "joined_at": TIME,
        "large": false, "unavailable": false, "member_count": 1000, "voice_states": [],
        "members": [], "channels": channels, "threads": [], "presences": [],
        "stage_instances": [], "guild_scheduled_events": [],
    })
}

pub fn message(guild: u64, channel: u64, id: u64, author: u64) -> Value {
    let mut member = member(author, false);
    member.as_object_mut().unwrap().remove("user");
    json!({
        "id": id.to_string(), "guild_id": guild.to_string(), "channel_id": channel.to_string(),
        "author": user(author, false), "member": member,
        // Empty, as Discord sends it without the message content intent.
        "content": "", "timestamp": TIME, "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "components": [], "pinned": false, "type": 0, "flags": 0,
        "nonce": id.to_string(), "channel_type": 0,
    })
}

pub fn reaction(guild: u64, channel: u64, message: u64, user: u64) -> Value {
    json!({
        "user_id": user.to_string(), "guild_id": guild.to_string(),
        "channel_id": channel.to_string(), "message_id": message.to_string(),
        "message_author_id": "1", "member": member(user, false),
        "emoji": {"id": null, "name": "🔥"}, "burst": false, "type": 0,
    })
}

/// `channel` is `None` when the member leaves voice.
pub fn voice(guild: u64, channel: Option<u64>, user: u64) -> Value {
    json!({
        "guild_id": guild.to_string(), "channel_id": channel.map(|id| id.to_string()),
        "user_id": user.to_string(), "member": member(user, false),
        "session_id": "90326bd25d71d39b9ef95b299e3872ff", "deaf": false, "mute": false,
        "self_deaf": false, "self_mute": false, "self_video": false, "suppress": false,
        "request_to_speak_timestamp": null,
    })
}
