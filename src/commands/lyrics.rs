//! Fetch and display song lyrics from LRCLIB.

use poise::CreateReply;

use crate::error::BotError;
use crate::lyrics::{self, LyricsOutcome, MAX_EMBEDS_PER_MESSAGE};
use crate::state::BotData;
use crate::ui::embeds;

/// Fetch lyrics for the current track or a custom query.
#[poise::command(slash_command, guild_only)]
pub async fn lyrics(
    ctx: poise::Context<'_, BotData, BotError>,
    #[description = "Song title or 'Artist - Title' (defaults to current track)"] query: Option<
        String,
    >,
) -> Result<(), BotError> {
    let guild_id = ctx
        .guild_id()
        .ok_or_else(|| BotError::Voice("this command must be used in a guild".to_owned()))?;

    ctx.defer().await?;

    let data = ctx.data();
    let (track_name, artist_name) = if let Some(user_query) = query {
        if user_query.trim().is_empty() {
            return Err(BotError::InvalidQuery("query cannot be empty".to_owned()));
        }
        lyrics::parse_query(&user_query)
    } else {
        // Default to current track.
        let Some(player_ctx) = data.lavalink.get_player_context(guild_id.get()) else {
            ctx.send(CreateReply::default().embed(embeds::info(
                "No track playing",
                "Provide a query, e.g. `/lyrics Bohemian Rhapsody Queen`",
            )))
            .await?;
            return Ok(());
        };
        let player = player_ctx
            .get_player()
            .await
            .map_err(|e| BotError::Lavalink(e.to_string()))?;
        let Some(track) = player.track else {
            ctx.send(CreateReply::default().embed(embeds::info(
                "No track playing",
                "Provide a query, e.g. `/lyrics Bohemian Rhapsody Queen`",
            )))
            .await?;
            return Ok(());
        };
        (track.info.title, track.info.author)
    };

    let outcome = data.lyrics.fetch(&track_name, &artist_name).await?;

    match outcome {
        LyricsOutcome::Found(record) => {
            if record.instrumental && record.plain_lyrics.is_empty() {
                ctx.send(CreateReply::default().embed(embeds::info(
                    "Instrumental track",
                    format!(
                        "**{}** by {} has no lyrics.",
                        record.track_name, record.artist_name
                    ),
                )))
                .await?;
                return Ok(());
            }

            let chunks =
                lyrics::chunk_lyrics(&record.plain_lyrics, lyrics::EMBED_DESCRIPTION_LIMIT);
            if chunks.is_empty() {
                ctx.send(CreateReply::default().embed(embeds::info(
                    "No lyrics found",
                    format!(
                        "**{}** by {} has no lyrics.",
                        record.track_name, record.artist_name
                    ),
                )))
                .await?;
                return Ok(());
            }

            let mut reply = CreateReply::default();
            let total = chunks.len();
            let display_total = total.min(MAX_EMBEDS_PER_MESSAGE);

            for (index, chunk) in chunks.into_iter().enumerate() {
                if index >= MAX_EMBEDS_PER_MESSAGE {
                    break;
                }
                let title = if index == 0 {
                    if record.artist_name.is_empty() {
                        format!("Lyrics — {}", record.track_name)
                    } else {
                        format!("Lyrics — {} • {}", record.track_name, record.artist_name)
                    }
                } else {
                    format!("Lyrics (part {} of {})", index + 1, display_total)
                };

                let mut embed = embeds::info(&title, chunk);
                if index == display_total - 1 && total > MAX_EMBEDS_PER_MESSAGE {
                    embed = embed.footer(serenity::all::CreateEmbedFooter::new(format!(
                        "Showing {} of {} parts • Source: LRCLIB",
                        display_total, total
                    )));
                } else if index == display_total - 1 {
                    embed = embed.footer(serenity::all::CreateEmbedFooter::new("Source: LRCLIB"));
                }
                reply = reply.embed(embed);
            }

            ctx.send(reply).await?;
        }
        LyricsOutcome::NotFound => {
            ctx.send(CreateReply::default().embed(embeds::error(
                "No lyrics found",
                format!(
                    "Could not find lyrics for **{}**{}",
                    track_name,
                    if artist_name.is_empty() {
                        String::new()
                    } else {
                        format!(" by {}", artist_name)
                    }
                ),
            )))
            .await?;
        }
        LyricsOutcome::RateLimited => {
            ctx.send(CreateReply::default().embed(embeds::error(
                "Lyrics service is busy",
                "Please try again in a few seconds.",
            )))
            .await?;
        }
    }

    Ok(())
}
