//! The images bundled into the binary, each decoded once.

use crate::*;

/// The bundled marks, each with one handle: a decoded handle mints a fresh
/// id per call, so building one in `view` made every rebuild a cache miss and
/// a PNG decode.
macro_rules! bundled_icons {
    ($($(#[$doc:meta])* $name:ident => $file:literal),+ $(,)?) => {
        $(
            $(#[$doc])*
            pub(crate) fn $name() -> image::Handle {
                static HANDLE: OnceLock<image::Handle> = OnceLock::new();
                HANDLE
                    .get_or_init(|| {
                        art::decode_bundled(include_bytes!(concat!("../assets/", $file)))
                    })
                    .clone()
            }
        )+
    };
}

bundled_icons! {
    /// The cog on the split Play button; the font has no gear glyph.
    gear_icon => "settings.png",
    /// The arrow on the band's overflow button; U+2304 is missing from most fonts.
    chevron_icon => "chevron-down.png",
    /// Manage Addons. A box of parts, which is what an addon set is.
    package_icon => "package.png",
    /// Game Settings; the cog is Lightforge's.
    sliders_icon => "sliders-horizontal.png",
    /// Manage Subscription.
    card_icon => "credit-card.png",
    /// Lightforge's own wordmark, drawn art.
    wordmark_image => "wordmark.png",
    /// Add a game: drawn like the chevron beside it; a typed `+` reads as a letter.
    plus_icon => "plus.png",
    back_icon => "arrow-left.png",
    forward_icon => "arrow-right.png",
    outbound_icon => "arrow-up-right.png",
    updates_icon => "file-text.png",
    bug_icon => "bug.png",
    feedback_icon => "message-square-quote.png",
    exit_icon => "power.png",
    ellipsis_icon => "ellipsis.png",
    close_icon => "close.png",
    download_icon => "download.png",
    discord_icon => "discord.png",
    x_icon => "x.png",
    kofi_icon => "kofi.png",
    paypal_icon => "paypal.png",
}

/// The cog for the split Play button, in the colour [`theme::on`] gives its
/// label: dark on a light button, white otherwise.
pub(crate) fn gear_icon_on(background: iced::Color) -> image::Handle {
    static DARK: OnceLock<image::Handle> = OnceLock::new();
    let label = theme::on(background);
    if label == iced::Color::WHITE {
        return gear_icon();
    }
    DARK.get_or_init(|| art::decode_bundled_in(include_bytes!("../assets/settings.png"), label)).clone()
}

/// What Steam shows for Lightforge in its library, built by
/// `assets/steam/make.sh` from the icon and the wordmark.
pub(crate) const STEAM_ART: lightforge_core::steam_shortcut::Artwork<'static> = {
    use lightforge_core::steam_shortcut::{Artwork, Image};
    Artwork {
        capsule: Image { bytes: include_bytes!("../assets/steam/capsule.jpg"), ext: "jpg" },
        wide: Image { bytes: include_bytes!("../assets/steam/wide.jpg"), ext: "jpg" },
        hero: Image { bytes: include_bytes!("../assets/steam/hero.jpg"), ext: "jpg" },
        logo: Image { bytes: include_bytes!("../assets/steam/logo.png"), ext: "png" },
        icon: Image { bytes: include_bytes!("../assets/steam/icon.png"), ext: "png" },
    }
};
