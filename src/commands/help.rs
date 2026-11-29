//! Display a categorized list of available commands.

use poise::CreateReply;

use crate::error::BotError;
use crate::state::BotData;

/// Command category for grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Playback,
    Queue,
    Voice,
    Settings,
    Utility,
}

impl Category {
    fn as_str(self) -> &'static str {
        match self {
            Self::Playback => "Playback",
            Self::Queue => "Queue",
            Self::Voice => "Voice",
            Self::Settings => "Settings",
            Self::Utility => "Utility",
        }
    }

    fn order(self) -> u8 {
        match self {
            Self::Playback => 0,
            Self::Queue => 1,
            Self::Voice => 2,
            Self::Settings => 3,
            Self::Utility => 4,
        }
    }
}

/// Commands grouped under a category, keyed by category order.
type CommandGroups = std::collections::BTreeMap<u8, (Category, Vec<(&'static str, &'static str)>)>;

fn classify(name: &str) -> Category {
    match name {
        "play" | "skip" | "stop" | "pause" | "resume" | "seek" | "nowplaying" | "loop"
        | "filter" | "autoplay" => Category::Playback,
        "queue" | "queueremove" | "queuejump" | "queuemove" | "queueclear" | "shuffleq"
        | "history" => Category::Queue,
        "join" | "leave" | "247" => Category::Voice,
        "volume" => Category::Settings,
        "ping" | "help" | "lyrics" => Category::Utility,
        _ => Category::Utility,
    }
}

/// Show all available commands grouped by category.
#[poise::command(slash_command, guild_only)]
pub async fn help(ctx: poise::Context<'_, BotData, BotError>) -> Result<(), BotError> {
    let framework = ctx.framework();
    let commands = &framework.options().commands;

    let mut groups = CommandGroups::new();

    for cmd in commands {
        let category = classify(&cmd.name);
        let description = cmd
            .description
            .as_deref()
            .unwrap_or("No description available");
        groups
            .entry(category.order())
            .or_insert_with(|| (category, Vec::new()))
            .1
            .push((&cmd.name, description));
    }

    let mut embed = serenity::all::CreateEmbed::new()
        .title("wavemelo commands")
        .color(0x0034_98DB);

    for (_order, (category, cmds)) in groups {
        let mut value = String::new();
        for (name, description) in cmds {
            let line = format!("`/{name}` — {description}\n");
            if value.len() + line.len() > 1024 {
                value.push_str("…and more\n");
                break;
            }
            value.push_str(&line);
        }
        embed = embed.field(category.as_str(), value, false);
    }

    embed = embed.footer(serenity::all::CreateEmbedFooter::new(
        "Use /play to start • /queue to view the playlist",
    ));

    ctx.send(CreateReply::default().embed(embed)).await?;
    Ok(())
}
